use super::text_handler::markers::{
    MarkerBoundsCache, element_frame, is_degenerate_container_rect,
};
use super::text_handler::{TextHandler, TextTarget};
use accessibility::attribute::AXUIElementAttributes;
use accessibility::ui_element::AXUIElement;
use accessibility::{Error, TreeVisitor, TreeWalker, TreeWalkerFlow};
use accessibility_sys::{
    AXUIElementCopyParameterizedAttributeValue, AXValueCreate, AXValueGetType, AXValueGetValue,
    AXValueRef, kAXBoundsForRangeParameterizedAttribute, kAXErrorIllegalArgument, kAXErrorNoValue,
    kAXErrorParameterizedAttributeUnsupported, kAXErrorSuccess, kAXValueTypeCFRange,
    kAXValueTypeCGRect,
};
use core::{ffi::c_void, mem::MaybeUninit};
use core_foundation::base::{CFRange, CFType, TCFType};
use core_foundation::string::CFString;
use harper_core::Span;
use objc2_foundation::NSRect;
use std::sync::Arc;
use std::{
    cell::{Cell, RefCell},
    ptr,
};

use crate::rect::{ActionableLint, Rect};

use super::LintCallback;

/// Outcome of asking macOS for the bounds of a text range.
pub enum TextRangeBoundsProbe {
    Success(Rect),
    Unavailable,
    InvalidRangeValue,
    AxError(i32),
}

/// Converts a Unicode scalar (`char`) span into a UTF-16 `CFRange` for macOS Accessibility APIs.
pub fn char_span_to_utf16_range(text: &str, span: Span<char>) -> Option<CFRange> {
    if span.start > span.end {
        return None;
    }

    let mut char_idx = 0usize;
    let mut utf16_offset = 0usize;
    let mut location = None;
    let mut end_utf16 = None;

    for ch in text.chars() {
        if char_idx == span.start {
            location = Some(utf16_offset);
        }
        if char_idx == span.end {
            end_utf16 = Some(utf16_offset);
            break;
        }
        utf16_offset += ch.len_utf16();
        char_idx += 1;
    }

    if location.is_none() && char_idx == span.start {
        location = Some(utf16_offset);
    }
    if end_utf16.is_none() && char_idx == span.end {
        end_utf16 = Some(utf16_offset);
    }

    let location = location?;
    let end_utf16 = end_utf16?;

    Some(CFRange {
        location: isize::try_from(location).ok()?,
        length: isize::try_from(end_utf16 - location).ok()?,
    })
}

/// Converts a Core Foundation value to a Rust string when it is a `CFString`.
pub fn cf_type_to_string(value: &CFType) -> Option<String> {
    value
        .instance_of::<CFString>()
        .then(|| unsafe { CFString::wrap_under_get_rule(value.as_CFTypeRef() as _) }.to_string())
}

/// Probes `AXBoundsForRange` for a specific text range on an element.
pub fn probe_element_rect_for_text_range(
    element: &AXUIElement,
    start_index: isize,
    length: isize,
) -> TextRangeBoundsProbe {
    let range = CFRange {
        location: start_index,
        length,
    };

    let range_value_ref = unsafe {
        AXValueCreate(
            kAXValueTypeCFRange,
            &range as *const CFRange as *const c_void,
        )
    };

    if range_value_ref.is_null() {
        return TextRangeBoundsProbe::InvalidRangeValue;
    }

    let range_value = unsafe { CFType::wrap_under_create_rule(range_value_ref as _) };
    let attr = CFString::new(kAXBoundsForRangeParameterizedAttribute);
    let mut value = ptr::null();

    let error = unsafe {
        AXUIElementCopyParameterizedAttributeValue(
            element.as_concrete_TypeRef(),
            attr.as_concrete_TypeRef(),
            range_value.as_CFTypeRef(),
            &mut value,
        )
    };

    if error == kAXErrorNoValue || error == kAXErrorParameterizedAttributeUnsupported {
        return TextRangeBoundsProbe::Unavailable;
    }

    if error != kAXErrorSuccess {
        return TextRangeBoundsProbe::AxError(error);
    }

    if value.is_null() {
        return TextRangeBoundsProbe::Unavailable;
    }

    let value = unsafe { CFType::wrap_under_create_rule(value) };
    let ax_value = value.as_CFTypeRef() as AXValueRef;
    let value_type = unsafe { AXValueGetType(ax_value) };

    if value_type != kAXValueTypeCGRect {
        return TextRangeBoundsProbe::Unavailable;
    }

    let mut rect = MaybeUninit::<NSRect>::uninit();

    let ok = unsafe {
        AXValueGetValue(
            ax_value,
            kAXValueTypeCGRect,
            rect.as_mut_ptr() as *mut c_void,
        )
    };

    if !ok {
        return TextRangeBoundsProbe::Unavailable;
    }

    let rect = unsafe { rect.assume_init() };

    let rect = Rect {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    };

    if rect_has_usable_text_metrics(rect) {
        TextRangeBoundsProbe::Success(rect)
    } else {
        TextRangeBoundsProbe::Unavailable
    }
}

/// Returns whether a text rectangle has enough geometry to render a highlight.
fn rect_has_usable_text_metrics(rect: Rect) -> bool {
    rect.width > 0.0 && rect.height > 0.0
}

/// Collects lint rectangles while walking supported text elements in an AX tree.
pub struct RectCollector<'a> {
    rects: RefCell<Vec<ActionableLint>>,
    pid: i32,
    bundle_id: Arc<str>,
    handler: Arc<dyn TextHandler>,
    expected_rect_count: Cell<usize>,
    read_failed: Cell<bool>,
    lint_text: RefCell<&'a mut LintCallback<'a>>,
}

impl TreeVisitor for RectCollector<'_> {
    fn enter_element(&self, element: &AXUIElement) -> TreeWalkerFlow {
        if !is_supported_text_element(element) {
            return TreeWalkerFlow::Continue;
        }

        let target = TextTarget {
            pid: self.pid,
            bundle_id: self.bundle_id.clone(),
            element: element.clone(),
        };
        let Ok(string) = self.handler.read_text(&target) else {
            self.read_failed.set(true);
            return TreeWalkerFlow::Continue;
        };

        let mut rects = self.rects.borrow_mut();
        let organized_lints = (self.lint_text.borrow_mut())(&string);
        let mut marker_bounds: Option<Option<MarkerBoundsCache>> = None;

        for (rule_name, lints) in organized_lints {
            for lint in lints {
                self.expected_rect_count
                    .set(self.expected_rect_count.get() + 1);

                let rect = element_rect_for_utf16_range_with_fallback(element, &string, lint.span)
                    .or_else(|| {
                        marker_bounds
                            .get_or_insert_with(|| MarkerBoundsCache::new(element))
                            .as_mut()
                            .and_then(|cache| cache.rect_for_ax_span(element, &string, lint.span))
                    });

                if let Some(rect) = rect {
                    let target = target.clone();
                    let source_text = string.clone();
                    let suggestion_source_text = string.clone();
                    let span = lint.span;
                    let handler = self.handler.clone();

                    rects.push(ActionableLint::new(
                        rect,
                        rule_name.clone(),
                        lint,
                        source_text,
                        move |suggestion| {
                            handler
                                .write_text(&target, &suggestion_source_text, span, &suggestion)
                                .map_err(|error| error.to_string())
                        },
                    ));
                }
            }
        }

        TreeWalkerFlow::Continue
    }
    fn exit_element(&self, _element: &AXUIElement) {}
}

impl<'a> RectCollector<'a> {
    pub fn new(
        lint_text: &'a mut LintCallback,
        pid: i32,
        bundle_id: Arc<str>,
        handler: Arc<dyn TextHandler>,
    ) -> Self {
        Self {
            pid,
            bundle_id,
            handler,
            rects: RefCell::new(Vec::new()),
            expected_rect_count: Cell::new(0),
            read_failed: Cell::new(false),
            lint_text: RefCell::new(lint_text),
        }
    }

    pub fn unwrap_rects(self) -> Option<Vec<ActionableLint>> {
        let rects = self.rects.into_inner();

        if rects.is_empty() && (self.expected_rect_count.get() > 0 || self.read_failed.get()) {
            None
        } else {
            Some(rects)
        }
    }
}

/// Returns whether an accessibility element has a text role Harper can lint.
pub fn is_supported_text_element(el: &AXUIElement) -> bool {
    if let Ok(role) = el.role() {
        return is_supported_text_role(&role.to_string());
    }

    false
}

/// Returns whether an AX role represents editable text supported by the highlighter.
fn is_supported_text_role(role: &str) -> bool {
    matches!(role, "AXTextArea" | "AXTextField")
}

/// Collects `AXStaticText` descendants with their string values.
///
/// Chromium-based apps (e.g. Slack) report degenerate `AXBoundsForRange`
/// rects on the editable `AXTextArea` wrapper but expose usable bounds on the
/// `AXStaticText` leaf nodes inside it.
struct StaticTextCollector {
    texts: RefCell<Vec<(AXUIElement, String)>>,
}

impl StaticTextCollector {
    fn new() -> Self {
        Self {
            texts: RefCell::new(Vec::new()),
        }
    }

    fn into_texts(self) -> Vec<(AXUIElement, String)> {
        self.texts.into_inner()
    }
}

impl TreeVisitor for StaticTextCollector {
    fn enter_element(&self, element: &AXUIElement) -> TreeWalkerFlow {
        if let Ok(role) = element.role()
            && role == "AXStaticText"
            && let Ok(value) = element.value()
            && let Some(string) = cf_type_to_string(&value)
            && !string.is_empty()
        {
            self.texts.borrow_mut().push((element.clone(), string));
        }

        TreeWalkerFlow::Continue
    }

    fn exit_element(&self, _element: &AXUIElement) {}
}

/// Finds `needle` within `haystack` starting at char offset `from`.
fn find_char_subslice(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }

    let end = haystack.len() - needle.len();
    (from..=end).find(|&i| haystack[i..i + needle.len()] == *needle)
}

/// Resolves text-range bounds, preferring UTF-16 `AXBoundsForRange` (and `AXStaticText`
/// descendants for Chromium-based apps) and lazily falling back to `AXBoundsForTextMarkerRange`.
pub fn element_rect_for_text_range_with_fallback(
    element: &AXUIElement,
    full_text: &str,
    span: Span<char>,
) -> Option<Rect> {
    if let Some(rect) = element_rect_for_utf16_range_with_fallback(element, full_text, span) {
        return Some(rect);
    }

    MarkerBoundsCache::new(element)
        .and_then(|mut cache| cache.rect_for_ax_span(element, full_text, span))
}

fn element_rect_for_utf16_range_with_fallback(
    element: &AXUIElement,
    full_text: &str,
    span: Span<char>,
) -> Option<Rect> {
    let parent_range = char_span_to_utf16_range(full_text, span)?;
    if let Ok(Some(rect)) =
        element_rect_for_text_range(element, parent_range.location, parent_range.length)
        && !element_frame(element).is_some_and(|frame| {
            is_degenerate_container_rect(rect, frame, span.len(), full_text.chars().count())
        })
    {
        return Some(rect);
    }

    let walker = TreeWalker::new();
    let collector = StaticTextCollector::new();
    walker.walk(element, &collector);

    let full_chars: Vec<char> = full_text.chars().collect();
    let mut cursor = 0usize;

    for (child, child_text) in collector.into_texts() {
        let child_chars: Vec<char> = child_text.chars().collect();
        // Locate this child's text within the parent value, starting at the
        // cursor, to absorb any separators the parent inserts between children.
        let Some(child_start) = find_char_subslice(&full_chars, &child_chars, cursor) else {
            continue;
        };
        let child_end = child_start + child_chars.len();

        if span.start >= child_start && span.end <= child_end {
            let child_span = Span::new(span.start - child_start, span.end - child_start);
            if let Some(child_range) = char_span_to_utf16_range(&child_text, child_span)
                && let Ok(Some(rect)) =
                    element_rect_for_text_range(&child, child_range.location, child_range.length)
            {
                return Some(rect);
            }
        }

        cursor = child_end;
    }

    None
}

fn element_rect_for_text_range(
    element: &AXUIElement,
    start_index: isize,
    length: isize,
) -> Result<Option<Rect>, Error> {
    match probe_element_rect_for_text_range(element, start_index, length) {
        TextRangeBoundsProbe::Success(rect) => Ok(Some(rect)),
        TextRangeBoundsProbe::InvalidRangeValue => Err(Error::Ax(kAXErrorIllegalArgument)),
        TextRangeBoundsProbe::AxError(error) => Err(Error::Ax(error)),
        TextRangeBoundsProbe::Unavailable => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect::Rect;

    #[test]
    fn supported_text_roles_include_text_area_and_text_field() {
        assert!(is_supported_text_role("AXTextArea"));
        assert!(is_supported_text_role("AXTextField"));
    }

    #[test]
    fn supported_text_roles_reject_unrelated_roles() {
        assert!(!is_supported_text_role("AXButton"));
        assert!(!is_supported_text_role("AXStaticText"));
        assert!(!is_supported_text_role(""));
    }

    #[test]
    fn finds_char_subslice_respecting_offset() {
        let haystack: Vec<char> = "one\ntwo two".chars().collect();
        let needle: Vec<char> = "two".chars().collect();

        assert_eq!(find_char_subslice(&haystack, &needle, 0), Some(4));
        assert_eq!(find_char_subslice(&haystack, &needle, 5), Some(8));
        assert_eq!(find_char_subslice(&haystack, &needle, 9), None);
        assert_eq!(find_char_subslice(&haystack, &[], 0), None);
        assert_eq!(find_char_subslice(&[], &needle, 0), None);
    }

    #[test]
    fn text_range_bounds_probe_requires_non_zero_geometry() {
        let usable = TextRangeBoundsProbe::Success(Rect {
            x: 10.0,
            y: 20.0,
            width: 1.0,
            height: 12.0,
        });
        let unavailable = TextRangeBoundsProbe::Unavailable;

        assert!(matches!(usable, TextRangeBoundsProbe::Success(_)));
        assert!(matches!(unavailable, TextRangeBoundsProbe::Unavailable));
        assert!(rect_has_usable_text_metrics(Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        }));
        assert!(!rect_has_usable_text_metrics(Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 1.0,
        }));
    }

    #[test]
    fn char_span_to_utf16_range_handles_ascii() {
        let range = char_span_to_utf16_range("hello world", Span::new(6, 11)).unwrap();
        assert_eq!(
            range,
            CFRange {
                location: 6,
                length: 5
            }
        );
    }

    #[test]
    fn char_span_to_utf16_range_handles_bmp_unicode() {
        let range = char_span_to_utf16_range("café naïve", Span::new(5, 10)).unwrap();
        assert_eq!(
            range,
            CFRange {
                location: 5,
                length: 5
            }
        );
    }

    #[test]
    fn char_span_to_utf16_range_handles_emoji_surrogate_pairs() {
        let text = "hi 😀 teh";
        // char indices: h(0) i(1) ' '(2) 😀(3) ' '(4) t(5) e(6) h(7)
        // utf-16 offsets: h(0) i(1) ' '(2) 😀(3..5) ' '(5) t(6) e(7) h(8)
        assert_eq!(
            char_span_to_utf16_range(text, Span::new(3, 4)),
            Some(CFRange {
                location: 3,
                length: 2
            })
        );
        assert_eq!(
            char_span_to_utf16_range(text, Span::new(5, 8)),
            Some(CFRange {
                location: 6,
                length: 3
            })
        );
    }

    #[test]
    fn char_span_to_utf16_range_handles_zwj_sequences() {
        let text = "👨‍👩‍👧‍👦 teh";
        // 4 non-BMP emoji (2 UTF-16 each) + 3 ZWJ (1 UTF-16 each) = 7 chars, 11 UTF-16 units.
        // ' ' is char 7 (UTF-16 11); "teh" is chars 8..11 (UTF-16 12..15).
        assert_eq!(
            char_span_to_utf16_range(text, Span::new(0, 7)),
            Some(CFRange {
                location: 0,
                length: 11
            })
        );
        assert_eq!(
            char_span_to_utf16_range(text, Span::new(8, 11)),
            Some(CFRange {
                location: 12,
                length: 3
            })
        );
    }

    #[test]
    fn char_span_to_utf16_range_handles_empty_and_out_of_bounds() {
        assert_eq!(
            char_span_to_utf16_range("", Span::new(0, 0)),
            Some(CFRange {
                location: 0,
                length: 0
            })
        );
        assert_eq!(
            char_span_to_utf16_range("abc", Span::new(3, 3)),
            Some(CFRange {
                location: 3,
                length: 0
            })
        );
        assert_eq!(char_span_to_utf16_range("abc", Span::new(0, 4)), None);
        assert_eq!(char_span_to_utf16_range("abc", Span::new(4, 4)), None);
        let mut inverted = Span::ZERO;
        inverted.start = 2;
        inverted.end = 1;
        assert_eq!(char_span_to_utf16_range("abc", inverted), None);
    }
}
