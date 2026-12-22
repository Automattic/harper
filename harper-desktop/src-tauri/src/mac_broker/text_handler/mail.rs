//! Mail exposes the subject through AXValue. Its WebKit body has an empty
//! AXValue, so read the body and locate its text with accessibility markers.

mod pending_edit;
#[cfg(test)]
mod tests;

use super::super::accessibility_text::cf_type_to_string;
use super::{TextHandler, TextResult, TextTarget};
use crate::rect::{ActionableLint, Rect};
use accessibility::{
    attribute::{AXAttribute, AXUIElementAttributes},
    ui_element::AXUIElement,
};
use accessibility_sys::{
    AXUIElementCopyParameterizedAttributeValue, AXValueCreate, AXValueGetType, AXValueGetTypeID,
    AXValueGetValue, kAXErrorSuccess, kAXValueTypeCFRange, kAXValueTypeCGPoint, kAXValueTypeCGRect,
    kAXValueTypeCGSize,
};
use core_foundation::{
    array::CFArray,
    base::{CFRange, CFType, TCFType},
    number::CFNumber,
    string::CFString,
};
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use harper_core::{Span, linting::Suggestion};
use std::{ops::Range, ptr};

pub struct MailTextHandler;

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditorKind {
    Body,
    Subject,
}

impl MailTextHandler {
    pub const BUNDLE_ID: &str = "com.apple.mail";
}

impl TextHandler for MailTextHandler {
    fn read_text(&self, target: &TextTarget) -> TextResult<String> {
        read_editor(&target.element, editor_kind(&target.element)?)
    }

    fn write_text(
        &self,
        target: &TextTarget,
        snapshot: &str,
        span: Span<char>,
        suggestion: &Suggestion,
    ) -> TextResult<()> {
        pending_edit::queue(target, snapshot, span, suggestion)
    }

    fn collect_lints(
        &self,
        pid: i32,
        bundle_id: &str,
        focused: &AXUIElement,
        lint_text: &mut super::super::LintCallback<'_>,
    ) -> Option<Vec<ActionableLint>> {
        // Finish or fail the previous suggestion before reading new geometry.
        if let Some(Err(error)) = pending_edit::poll() {
            eprintln!("Unable to apply Mail suggestion: {error}");
        }
        if pending_edit::is_pending() {
            return None;
        }

        let Some((element, kind)) = focused_editor(focused) else {
            return Some(Vec::new());
        };
        let target = TextTarget {
            pid,
            bundle_id: bundle_id.into(),
            element,
        };
        let source = read_editor(&target.element, kind).ok()?;
        let lints = lint_text(&source);
        let viewport = match editor_viewport(&target.element, kind) {
            Ok(viewport) => viewport,
            Err(_) => return Some(Vec::new()),
        };
        Some(
            lints
                .into_iter()
                .flat_map(|(rule, lints)| lints.into_iter().map(move |lint| (rule.clone(), lint)))
                .filter_map(|(rule, lint)| {
                    let rects =
                        editor_bounds(&target.element, kind, &source, lint.span, viewport).ok()?;
                    let span = lint.span;
                    let target = &target;
                    let source_text = &source;
                    Some(rects.into_iter().map(move |rect| {
                        let target = target.clone();
                        let source_text = source_text.clone();
                        ActionableLint::new(
                            rect,
                            rule.clone(),
                            lint.clone(),
                            source_text.clone(),
                            move |suggestion| {
                                if let Err(error) = MailTextHandler.write_text(
                                    &target,
                                    &source_text,
                                    span,
                                    &suggestion,
                                ) {
                                    eprintln!("Unable to apply Mail suggestion: {error}");
                                }
                            },
                        )
                        .with_clip_rect(viewport)
                    }))
                })
                .flatten()
                .collect(),
        )
    }
}

/// WebKit can focus a descendant of the web area rather than the area itself.
fn focused_editor(focused: &AXUIElement) -> Option<(AXUIElement, EditorKind)> {
    std::iter::successors(Some(focused.clone()), |element| element.parent().ok())
        .take(16)
        .find_map(|element| editor_kind(&element).ok().map(|kind| (element, kind)))
}

fn editor_kind(element: &AXUIElement) -> TextResult<EditorKind> {
    if element
        .identifier()
        .is_ok_and(|id| id == "Mail.subjectField")
    {
        return Ok(EditorKind::Subject);
    }
    if element.role().is_ok_and(|role| role == "AXWebArea") {
        return Ok(EditorKind::Body);
    }
    Err("not a Mail subject or web area".into())
}

fn read_editor(element: &AXUIElement, kind: EditorKind) -> TextResult<String> {
    match kind {
        EditorKind::Body => read_body(element),
        EditorKind::Subject => {
            cf_type_to_string(&element.value()?).ok_or_else(|| "Mail subject is not text".into())
        }
    }
}

fn attribute(element: &AXUIElement, name: &str) -> TextResult<CFType> {
    Ok(element.attribute(&AXAttribute::new(&CFString::new(name)))?)
}

fn parameter(element: &AXUIElement, name: &str, input: &CFType) -> TextResult<CFType> {
    let mut value = ptr::null();
    let status = unsafe {
        AXUIElementCopyParameterizedAttributeValue(
            element.as_concrete_TypeRef(),
            CFString::new(name).as_concrete_TypeRef(),
            input.as_CFTypeRef(),
            &mut value,
        )
    };
    if status != kAXErrorSuccess || value.is_null() {
        return Err(format!("Mail {name} unavailable ({status})").into());
    }
    Ok(unsafe { CFType::wrap_under_create_rule(value) })
}

fn marker(element: &AXUIElement, index: usize) -> TextResult<CFType> {
    parameter(
        element,
        "AXTextMarkerForIndex",
        &CFNumber::from(i64::try_from(index)?).as_CFType(),
    )
}

fn marker_index(element: &AXUIElement, marker: &CFType) -> TextResult<usize> {
    parameter(element, "AXIndexForTextMarker", marker)?
        .downcast::<CFNumber>()
        .and_then(|n| n.to_i64())
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| "invalid Mail marker index".into())
}

fn marker_range(element: &AXUIElement, start: CFType, end: CFType) -> TextResult<CFType> {
    parameter(
        element,
        "AXTextMarkerRangeForUnorderedTextMarkers",
        &CFArray::from_CFTypes(&[start, end]).as_CFType(),
    )
}

fn range_text(element: &AXUIElement, range: &CFType) -> TextResult<String> {
    cf_type_to_string(&parameter(element, "AXStringForTextMarkerRange", range)?)
        .ok_or_else(|| "Mail range is not text".into())
}

fn cf_range(range: Range<usize>) -> TextResult<CFType> {
    let range = CFRange {
        location: range.start.try_into()?,
        length: range
            .end
            .checked_sub(range.start)
            .ok_or("invalid Mail range")?
            .try_into()?,
    };
    let raw = unsafe { AXValueCreate(kAXValueTypeCFRange, (&range as *const CFRange).cast()) };
    if raw.is_null() {
        return Err("invalid Mail range value".into());
    }
    Ok(unsafe { CFType::wrap_under_create_rule(raw.cast()) })
}

fn read_body(body: &AXUIElement) -> TextResult<String> {
    range_text(
        body,
        &marker_range(
            body,
            attribute(body, "AXStartTextMarker")?,
            attribute(body, "AXEndTextMarker")?,
        )?,
    )
}

fn frame(element: &AXUIElement) -> TextResult<Rect> {
    let position = attribute(element, "AXPosition")?;
    let size = attribute(element, "AXSize")?;
    let mut point = CGPoint::new(0.0, 0.0);
    let mut dimensions = CGSize::new(0.0, 0.0);
    if !is_ax_value(&position, kAXValueTypeCGPoint)
        || !is_ax_value(&size, kAXValueTypeCGSize)
        || !unsafe {
            AXValueGetValue(
                position.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCGPoint,
                (&mut point as *mut CGPoint).cast(),
            )
        }
        || !unsafe {
            AXValueGetValue(
                size.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCGSize,
                (&mut dimensions as *mut CGSize).cast(),
            )
        }
    {
        return Err("invalid Mail frame".into());
    }
    Ok(Rect::new(
        point.x,
        point.y,
        dimensions.width,
        dimensions.height,
    ))
}

fn is_ax_value(value: &CFType, kind: u32) -> bool {
    value.type_of() == unsafe { AXValueGetTypeID() }
        && unsafe { AXValueGetType(value.as_CFTypeRef().cast_mut().cast()) } == kind
}

fn viewport(body: &AXUIElement) -> TextResult<Rect> {
    let parent = body.parent()?;
    if parent.role()? != "AXScrollArea" {
        return Err("Mail body has no scroll area".into());
    }
    intersect(frame(body)?, frame(&parent)?).ok_or_else(|| "Mail body is not visible".into())
}

fn editor_viewport(element: &AXUIElement, kind: EditorKind) -> TextResult<Rect> {
    match kind {
        EditorKind::Body => viewport(element),
        EditorKind::Subject => intersect(frame(element)?, frame(&element.window()?)?)
            .ok_or_else(|| "Mail subject is not visible".into()),
    }
}

fn rect_value(value: &CFType) -> TextResult<Rect> {
    let mut rect = CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(0.0, 0.0));
    if !is_ax_value(value, kAXValueTypeCGRect)
        || !unsafe {
            AXValueGetValue(
                value.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCGRect,
                (&mut rect as *mut CGRect).cast(),
            )
        }
    {
        return Err("invalid Mail text bounds".into());
    }
    Ok(Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ))
}

fn bounds(body: &AXUIElement, range: &CFType) -> TextResult<Rect> {
    rect_value(&parameter(body, "AXBoundsForTextMarkerRange", range)?)
}

fn text_range(text: &str, range: Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    if range.start > range.end {
        return None;
    }
    let boundary = |n| {
        text.char_indices()
            .map(|(byte, _)| byte)
            .chain(std::iter::once(text.len()))
            .nth(n)
    };
    let bytes = boundary(range.start)?..boundary(range.end)?;
    let start = text[..bytes.start].encode_utf16().count();
    let end = start + text[bytes.clone()].encode_utf16().count();
    Some((bytes, start..end))
}

fn editor_bounds(
    element: &AXUIElement,
    kind: EditorKind,
    snapshot: &str,
    span: Span<char>,
    viewport: Rect,
) -> TextResult<Vec<Rect>> {
    if kind == EditorKind::Body {
        return text_bounds(element, snapshot, span, viewport);
    }
    let (bytes, units) =
        text_range(snapshot, span.start..span.end).ok_or("invalid Mail subject span")?;
    let range = cf_range(units)?;
    if cf_type_to_string(&parameter(element, "AXStringForRange", &range)?).as_deref()
        != Some(&snapshot[bytes])
    {
        return Err("unmapped Mail subject range".into());
    }
    let rect = rect_value(&parameter(element, "AXBoundsForRange", &range)?)?;
    Ok(intersect(rect, viewport)
        .map(|_| rect)
        .into_iter()
        .collect())
}

fn text_bounds(
    body: &AXUIElement,
    snapshot: &str,
    span: Span<char>,
    viewport: Rect,
) -> TextResult<Vec<Rect>> {
    let (bytes, units) =
        text_range(snapshot, span.start..span.end).ok_or("invalid Mail lint range")?;
    fragments(body, units.start, &snapshot[bytes], viewport)
}

fn fragments(
    body: &AXUIElement,
    start: usize,
    text: &str,
    viewport: Rect,
) -> TextResult<Vec<Rect>> {
    let trimmed = text.trim_start_matches(['\n', '\r']);
    let start = start + text[..text.len() - trimmed.len()].encode_utf16().count();
    let text = trimmed.trim_end_matches(['\n', '\r']);
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let end = start + text.encode_utf16().count();
    let first = marker(body, start)?;
    let range = marker_range(body, first.clone(), marker(body, end)?)?;
    if range_text(body, &range)? != text {
        return Err("unmapped Mail lint range".into());
    }
    let rect = bounds(body, &range)?;
    if intersect(rect, viewport).is_none() {
        return Ok(Vec::new());
    }
    let line_end = parameter(body, "AXNextLineEndTextMarkerForTextMarker", &first)?;
    let index = marker_index(body, &line_end)?;
    if index >= end {
        return Ok(vec![rect]);
    }
    let split = utf16_boundary(
        text,
        index
            .checked_sub(start)
            .filter(|n| *n > 0)
            .ok_or("Mail line did not advance")?,
    )
    .ok_or("invalid Mail line boundary")?;
    let (left, right) = text.split_at(split);
    let mut rects = fragments(body, start, left, viewport)?;
    rects.extend(fragments(body, index, right, viewport)?);
    Ok(rects)
}

fn utf16_boundary(text: &str, units: usize) -> Option<usize> {
    text.char_indices()
        .chain(std::iter::once((text.len(), '\0')))
        .scan(0, |offset, (byte, ch)| {
            let current = *offset;
            *offset += ch.len_utf16();
            Some((current, byte))
        })
        .find_map(|(offset, byte)| (offset == units).then_some(byte))
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    if [a.x, a.y, a.width, a.height, b.x, b.y, b.width, b.height]
        .iter()
        .any(|n| !n.is_finite())
        || a.width <= 0.0
        || a.height <= 0.0
        || b.width <= 0.0
        || b.height <= 0.0
    {
        return None;
    }
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let width = (a.x + a.width).min(b.x + b.width) - x;
    let height = (a.y + a.height).min(b.y + b.height) - y;
    (width > 0.0 && height > 0.0).then(|| Rect::new(x, y, width, height))
}

fn edit(
    snapshot: &str,
    current: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> Option<(Range<usize>, String, String)> {
    if snapshot != current {
        return None;
    }
    text_range(snapshot, span.start..span.end)?;
    let (range, replacement) = match suggestion {
        Suggestion::InsertAfter(text) => (span.end..span.end, text.iter().collect()),
        Suggestion::ReplaceWith(text) => (span.start..span.end, text.iter().collect()),
        Suggestion::Remove => (span.start..span.end, String::new()),
    };
    let mut chars = snapshot.chars().collect();
    suggestion.apply(span, &mut chars);
    Some((range, replacement, chars.into_iter().collect()))
}

fn editor_is_focused(app: &AXUIElement, editor: &AXUIElement) -> TextResult<bool> {
    let focused = super::super::ax_element_attribute(app, "AXFocusedUIElement")?;
    Ok(
        std::iter::successors(Some(focused), |element| element.parent().ok())
            .take(16)
            .any(|element| element == *editor),
    )
}
