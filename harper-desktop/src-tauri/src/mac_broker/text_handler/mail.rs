//! Mail's subject is a native text field; its body is a WebKit document with an
//! empty AXValue. Only inspect these two editors in a confirmed compose window.
//! Never traverse the application tree, recipient controls, or received messages.

mod pending_edit;
#[cfg(test)]
mod tests;

use super::super::{LintCallback, accessibility_text::cf_type_to_string};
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
use harper_core::{
    Span,
    linting::{Lint, Suggestion},
};
use send_wrapper::SendWrapper;
use std::{collections::BTreeMap, ops::Range, ptr, sync::Arc};

pub struct MailTextHandler;
type Lints = BTreeMap<String, Vec<Lint>>;
type LintRects = Arc<Vec<(String, Lint, Rect)>>;
type CachedGeometry = Option<SendWrapper<(Layout, LintRects)>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditorKind {
    Body,
    Subject,
}

/// One geometry entry per field. AX handles stay on the highlighter thread.
#[derive(Default)]
pub struct MailGeometryCache {
    entry: CachedGeometry,
    subject: CachedGeometry,
    identities: [Option<SendWrapper<(AXUIElement, u64)>>; 2],
}

#[derive(Clone, PartialEq)]
struct Layout {
    body: AXUIElement,
    kind: EditorKind,
    text: Arc<str>,
    frame: Rect,
    viewport: Rect,
    layout_count: Option<i64>,
    lints: Lints,
}

impl MailGeometryCache {
    fn editor_id(&mut self, element: &AXUIElement, kind: EditorKind) -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let entry = &mut self.identities[kind as usize];
        if let Some(cached) = entry
            && cached.0 == *element
        {
            return cached.1;
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        *entry = Some(SendWrapper::new((element.clone(), id)));
        id
    }

    /// Report whether a Mail target was discarded, so the broker can clear its
    /// overlay before waiting for accessibility in another application.
    pub fn clear(&mut self) -> bool {
        let active = self.identities.iter().any(Option::is_some);
        *self = Self::default();
        active
    }

    fn entry(&mut self, kind: EditorKind) -> &mut CachedGeometry {
        match kind {
            EditorKind::Body => &mut self.entry,
            EditorKind::Subject => &mut self.subject,
        }
    }

    fn rectangles(&mut self, layout: &Layout) -> LintRects {
        let entry = self.entry(layout.kind);
        if layout.layout_count.is_some()
            && let Some(cached) = entry
            && cached.0 == *layout
        {
            return cached.1.clone();
        }
        // One unavailable range must not hide every other lint. Incomplete results
        // are not cached: transient AX failures get another attempt on the next poll.
        let results = layout
            .lints
            .iter()
            .flat_map(|(rule, lints)| lints.iter().map(move |lint| (rule, lint)))
            .map(|(rule, lint)| {
                editor_bounds(
                    &layout.body,
                    layout.kind,
                    &layout.text,
                    lint.span,
                    layout.viewport,
                )
                .map(|rects| {
                    rects
                        .into_iter()
                        .map(|rect| (rule.clone(), lint.clone(), rect))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        let complete = results.iter().all(Result::is_ok);
        let rects: LintRects = Arc::new(
            results
                .into_iter()
                .filter_map(Result::ok)
                .flatten()
                .collect(),
        );
        *entry = complete.then(|| SendWrapper::new((layout.clone(), rects.clone())));
        rects
    }
}

impl MailTextHandler {
    pub const BUNDLE_ID: &str = "com.apple.mail";

    fn composition_window(focused: &AXUIElement) -> Option<AXUIElement> {
        let window = if focused.role().ok()? == "AXWindow" {
            focused.clone()
        } else {
            focused.window().ok()?
        };
        let identifiers = window
            .children()
            .ok()?
            .iter()
            .filter_map(|child| child.identifier().ok().map(|s| s.to_string()))
            .collect::<Vec<_>>();
        is_composition_window(&identifiers).then_some(window)
    }

    fn composition_body(focused: &AXUIElement) -> Option<AXUIElement> {
        let window = Self::composition_window(focused)?;
        let bodies = window
            .children()
            .ok()?
            .iter()
            .flat_map(|child| web_areas(&child, 0))
            .collect::<Vec<_>>();
        match bodies.as_slice() {
            [body] if body.parent().ok()?.role().ok()? == "AXScrollArea" => Some(body.clone()),
            _ => None,
        }
    }

    fn composition_subject(focused: &AXUIElement) -> Option<AXUIElement> {
        Self::composition_window(focused)?
            .children()
            .ok()?
            .iter()
            .find(|child| child.identifier().is_ok_and(|id| id == "Mail.subjectField"))
            .map(|child| child.clone())
    }

    /// Resolve each field independently. Missing focus or a non-compose window
    /// clears the cache, with no application-wide fallback.
    pub fn collect_lints(
        pid: i32,
        focused: Option<&AXUIElement>,
        cache: &mut MailGeometryCache,
        lint_text: &mut LintCallback,
    ) -> Vec<ActionableLint> {
        let Some(window) = focused.and_then(Self::composition_window) else {
            *cache = MailGeometryCache::default();
            return Vec::new();
        };
        [
            (EditorKind::Subject, Self::composition_subject(&window)),
            (EditorKind::Body, Self::composition_body(&window)),
        ]
        .into_iter()
        .flat_map(|(kind, element)| {
            element
                .and_then(|element| Self::editor_lints(pid, element, kind, cache, lint_text).ok())
                .unwrap_or_else(|| {
                    *cache.entry(kind) = None;
                    Vec::new()
                })
        })
        .collect()
    }

    fn editor_lints(
        pid: i32,
        element: AXUIElement,
        kind: EditorKind,
        cache: &mut MailGeometryCache,
        lint_text: &mut LintCallback,
    ) -> TextResult<Vec<ActionableLint>> {
        let target = TextTarget {
            pid,
            bundle_id: Self::BUNDLE_ID.into(),
            element,
        };
        let source: Arc<str> = Self.read_text(&target)?.into();
        let editor_id = cache.editor_id(&target.element, kind);
        let lints = lint_text(&source);
        // Linting may take longer than a keystroke. Re-read before geometry and
        // retain only unchanged spans, shifted through an unambiguous text diff.
        // Their callbacks keep the original source, so pending edits cannot apply
        // suggestions based on an obsolete grammatical context.
        for _ in 0..2 {
            let current: Arc<str> = read_editor(&target.element, kind)?.into();
            let layout = Layout {
                body: target.element.clone(),
                kind,
                lints: remap_lints(&source, &current, &lints),
                text: current.clone(),
                frame: frame(&target.element)?,
                viewport: editor_viewport(&target.element, kind)?,
                layout_count: if kind == EditorKind::Subject {
                    None
                } else {
                    layout_count(&target.element)
                },
            };
            let rects = cache.rectangles(&layout);
            let displayed = read_editor(&target.element, kind)?;
            let after = frame(&target.element)?;
            if !same_text_origin(layout.frame, after)
                || editor_viewport(&target.element, kind)? != layout.viewport
            {
                continue;
            }
            // Continuous typing can outlast a geometry read. Earlier complete
            // paragraphs keep their layout if neither text origin nor width
            // moved. Do not reuse the edited paragraph or anything after it.
            let unchanged = if current.as_ref() == displayed {
                usize::MAX
            } else {
                unchanged_paragraph_prefix(&current, &displayed)
            };
            let ready = source == current && current.as_ref() == displayed;
            let original_span = span_mapper(&current, &source);
            return Ok(rects.iter().filter_map(|(rule, lint, rect)| {
                if lint.span.end > unchanged { return None; }
                let span = original_span(lint.span)?;
                let target = target.clone();
                let source = source.clone();
                Some(ActionableLint::new(*rect, rule.clone(), lint.clone(), displayed.clone(), move |suggestion| {
                    if !ready {
                        pending_edit::report_error("Checks are updating. Select the suggestion again when typing stops.".into());
                        return;
                    }
                    if let Err(error) = Self.write_text(&target, &source, span, &suggestion) {
                        pending_edit::report_error(error.to_string());
                    }
                }).with_clip_rect(layout.viewport).with_editor_id(editor_id))
            }).collect());
        }
        Ok(Vec::new())
    }

    pub fn poll_edit() -> Option<Result<(), String>> {
        pending_edit::poll()
    }
    pub fn edit_pending() -> bool {
        pending_edit::is_pending()
    }
}

impl TextHandler for MailTextHandler {
    fn read_text(&self, target: &TextTarget) -> TextResult<String> {
        read_editor(&target.element, editor_kind(target)?)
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
}

fn editor_kind(target: &TextTarget) -> TextResult<EditorKind> {
    if target.bundle_id.as_ref() == MailTextHandler::BUNDLE_ID {
        if MailTextHandler::composition_subject(&target.element).as_ref() == Some(&target.element) {
            return Ok(EditorKind::Subject);
        }
        if MailTextHandler::composition_body(&target.element).as_ref() == Some(&target.element) {
            return Ok(EditorKind::Body);
        }
    }
    Err("not a Mail subject or composition body".into())
}

fn read_editor(element: &AXUIElement, kind: EditorKind) -> TextResult<String> {
    match kind {
        EditorKind::Body => read_body(element),
        EditorKind::Subject => {
            cf_type_to_string(&element.value()?).ok_or_else(|| "Mail subject is not text".into())
        }
    }
}

fn is_composition_window(identifiers: &[String]) -> bool {
    ["Mail.toField", "Mail.subjectField"]
        .iter()
        .all(|id| identifiers.iter().any(|candidate| candidate == id))
}

fn web_areas(element: &AXUIElement, depth: usize) -> Vec<AXUIElement> {
    if depth >= 12 {
        return Vec::new();
    }
    match element.role().ok().map(|s| s.to_string()).as_deref() {
        Some("AXWebArea") => vec![element.clone()],
        Some("AXGroup" | "AXScrollArea") => element
            .children()
            .map(|children| {
                children
                    .iter()
                    .flat_map(|child| web_areas(&child, depth + 1))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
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

fn layout_count(body: &AXUIElement) -> Option<i64> {
    attribute(body, "AXLayoutCount")
        .ok()?
        .downcast::<CFNumber>()?
        .to_i64()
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

fn same_text_origin(a: Rect, b: Rect) -> bool {
    // Appending a line changes document height without moving earlier text.
    a.x == b.x && a.y == b.y && a.width == b.width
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

fn unchanged_paragraph_prefix(before: &str, after: &str) -> usize {
    before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .enumerate()
        .filter_map(|(index, (ch, _))| (ch == '\n').then_some(index + 1))
        .last()
        .unwrap_or(0)
}

/// Keep only spans outside the changed region and its adjacent boundaries. This
/// never searches for a repeated word or guesses which occurrence moved.
fn span_mapper(before: &str, after: &str) -> impl Fn(Span<char>) -> Option<Span<char>> {
    let old_len = before.chars().count();
    let new_len = after.chars().count();
    let prefix = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before
        .chars()
        .rev()
        .zip(after.chars().rev())
        .take(old_len.min(new_len) - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    // A shared separator can belong to the common prefix rather than the suffix.
    let same_boundary =
        before.chars().take(old_len - suffix).last() == after.chars().take(new_len - suffix).last();
    move |span| {
        if span.start > span.end || span.end > old_len {
            return None;
        }
        if (prefix == old_len && old_len == new_len) || span.end < prefix {
            return Some(span);
        }
        if span.start > old_len - suffix || (span.start == old_len - suffix && same_boundary) {
            return Some(Span::new(
                new_len - (old_len - span.start),
                new_len - (old_len - span.end),
            ));
        }
        None
    }
}

fn remap_lints(before: &str, after: &str, lints: &Lints) -> Lints {
    if before == after {
        return lints.clone();
    }
    let remap = span_mapper(before, after);
    lints
        .iter()
        .map(|(rule, lints)| {
            (
                rule.clone(),
                lints
                    .iter()
                    .filter_map(|lint| {
                        remap(lint.span).map(|span| Lint {
                            span,
                            ..lint.clone()
                        })
                    })
                    .collect(),
            )
        })
        .collect()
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
