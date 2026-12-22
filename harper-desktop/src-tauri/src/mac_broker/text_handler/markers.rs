use super::super::accessibility_text::cf_type_to_string;
use super::TextResult;
use crate::rect::Rect;
use accessibility::attribute::AXAttribute;
use accessibility::ui_element::AXUIElement;
use accessibility_sys::{
    AXUIElementCopyParameterizedAttributeValue, AXUIElementIsAttributeSettable,
    AXUIElementSetAttributeValue, AXValueGetType, AXValueGetTypeID, AXValueGetValue, AXValueRef,
    error_string, kAXErrorSuccess, kAXValueTypeCGRect,
};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core_foundation::base::{CFAllocatorRef, CFGetTypeID, CFType, CFTypeRef, TCFType};
use core_foundation::string::CFString;
use harper_core::Span;
use objc2_foundation::NSRect;
use std::fmt;
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

pub const OBJECT_REPLACEMENT_CHAR: char = '\u{FFFC}';
pub const ZERO_WIDTH_NO_BREAK_SPACE: char = '\u{FEFF}';

const AX_TEXT_MARKER_RANGE_FOR_UI_ELEMENT: &str = "AXTextMarkerRangeForUIElement";
const AX_NEXT_TEXT_MARKER_FOR_TEXT_MARKER: &str = "AXNextTextMarkerForTextMarker";
const AX_STRING_FOR_TEXT_MARKER_RANGE: &str = "AXStringForTextMarkerRange";
const AX_SELECTED_TEXT_MARKER_RANGE: &str = "AXSelectedTextMarkerRange";
const AX_BOUNDS_FOR_TEXT_MARKER_RANGE: &str = "AXBoundsForTextMarkerRange";

// SAFETY: `AXTextMarkerRangeCreate` and `AXTextMarkerRangeCopyStartMarker` are public HIServices
// C APIs exported by `ApplicationServices.framework` (already linked by `accessibility-sys`).
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXTextMarkerRangeCreate(
        allocator: CFAllocatorRef,
        start_marker: CFTypeRef,
        end_marker: CFTypeRef,
    ) -> CFTypeRef;
    fn AXTextMarkerRangeCopyStartMarker(text_marker_range: CFTypeRef) -> CFTypeRef;
}

/// Errors produced when aligning an `AXValue` character span onto marker-string coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlignmentError {
    OutOfBounds,
    UnalignedText,
    EmbeddedObjectOverlap,
    SpanTextMismatch,
}

impl fmt::Display for AlignmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds => write!(f, "span is outside AXValue text"),
            Self::UnalignedText => write!(f, "AXValue and marker string could not be aligned"),
            Self::EmbeddedObjectOverlap => {
                write!(f, "edit span overlaps an embedded object (U+FFFC)")
            }
            Self::SpanTextMismatch => {
                write!(f, "aligned marker span does not match AXValue slice")
            }
        }
    }
}

impl std::error::Error for AlignmentError {}

/// Returns true when `text` contains an embedded object placeholder (`U+FFFC`).
pub fn contains_embedded_object(text: &str) -> bool {
    text.contains(OBJECT_REPLACEMENT_CHAR)
}

/// Strips trailing `U+FEFF` zero-width no-break space characters that Chromium/Quill
/// sometimes append to marker strings.
pub fn strip_trailing_feff(text: &str) -> &str {
    text.trim_end_matches(ZERO_WIDTH_NO_BREAK_SPACE)
}

/// Computes the restored caret offset after applying a replacement over `[edit_start, edit_end)`
/// with net character length delta `char_delta`.
pub fn adjust_caret_offset(
    prior_caret: usize,
    edit_start: usize,
    edit_end: usize,
    char_delta: isize,
) -> usize {
    if prior_caret <= edit_start {
        prior_caret
    } else if prior_caret >= edit_end {
        prior_caret.saturating_add_signed(char_delta)
    } else {
        edit_end.saturating_add_signed(char_delta)
    }
}

/// Aligns a `Span<char>` computed on `AXValue` to character offsets in `marker_str`.
///
/// Chromium/Quill editors expose layout newlines in `AXValue` that are omitted from
/// `AXStringForTextMarkerRange`, and represent inline emoji/objects as `\n\n` in `AXValue`
/// versus `U+FFFC` in the marker string. Trailing `U+FEFF` is ignored.
pub fn align_ax_span_to_marker(
    ax_value: &str,
    marker_str: &str,
    span: Span<char>,
) -> Result<Span<char>, AlignmentError> {
    let ax_chars: Vec<char> = ax_value.chars().collect();
    if span.start > span.end || span.end > ax_chars.len() {
        return Err(AlignmentError::OutOfBounds);
    }

    let marker_clean = strip_trailing_feff(marker_str);
    let marker_chars: Vec<char> = marker_clean.chars().collect();

    let ax_len = ax_chars.len();
    let m_len = marker_chars.len();

    let mut start_map = vec![0usize; ax_len + 1];
    let mut end_map = vec![0usize; ax_len + 1];

    let mut i = 0usize;
    let mut j = 0usize;

    while i < ax_len || j < m_len {
        if i < ax_len && j < m_len && ax_chars[i] == marker_chars[j] {
            start_map[i] = j;
            end_map[i + 1] = j + 1;
            i += 1;
            j += 1;
        } else if j < m_len && marker_chars[j] == OBJECT_REPLACEMENT_CHAR {
            if i + 1 < ax_len && ax_chars[i] == '\n' && ax_chars[i + 1] == '\n' {
                start_map[i] = j;
                start_map[i + 1] = j;
                end_map[i + 1] = j + 1;
                end_map[i + 2] = j + 1;
                i += 2;
                j += 1;
            } else if i + 1 < ax_len
                && j + 1 < m_len
                && ax_chars[i] == '\n'
                && ax_chars[i + 1] == marker_chars[j + 1]
            {
                start_map[i] = j;
                end_map[i + 1] = j + 1;
                i += 1;
                j += 1;
            } else {
                // Embedded object present in marker string with zero characters in AXValue.
                j += 1;
            }
        } else if j < m_len && marker_chars[j] == ZERO_WIDTH_NO_BREAK_SPACE {
            j += 1;
        } else if i < ax_len && matches!(ax_chars[i], '\n' | '\r' | '\u{2028}') {
            start_map[i] = j;
            end_map[i + 1] = j;
            i += 1;
        } else {
            return Err(AlignmentError::UnalignedText);
        }
    }

    start_map[ax_len] = m_len;

    if span.start == span.end {
        let pos = if span.start == 0 {
            0
        } else {
            end_map[span.start]
        };
        return Ok(Span::new(pos, pos));
    }

    let m_start = start_map[span.start];
    let m_end = end_map[span.end];
    if m_start > m_end || m_end > m_len {
        return Err(AlignmentError::UnalignedText);
    }

    let marker_slice = &marker_chars[m_start..m_end];
    if marker_slice.contains(&OBJECT_REPLACEMENT_CHAR) {
        return Err(AlignmentError::EmbeddedObjectOverlap);
    }

    let ax_slice = &ax_chars[span.start..span.end];
    if marker_slice != ax_slice {
        return Err(AlignmentError::SpanTextMismatch);
    }

    Ok(Span::new(m_start, m_end))
}

/// Returns true when `element` supports `AXTextMarkerRangeForUIElement` and allows setting
/// `AXSelectedTextMarkerRange`.
pub fn supports_text_markers(element: &AXUIElement) -> bool {
    text_marker_range_for_element(element).is_ok()
        && is_attribute_settable(element, AX_SELECTED_TEXT_MARKER_RANGE)
}

/// Queries `AXTextMarkerRangeForUIElement` for the full marker range of `element`.
pub fn text_marker_range_for_element(element: &AXUIElement) -> TextResult<CFType> {
    copy_param_cf(
        element,
        AX_TEXT_MARKER_RANGE_FOR_UI_ELEMENT,
        element.as_CFTypeRef(),
    )
}

/// Creates an `AXTextMarkerRange` spanning `[start, end]`.
pub fn create_marker_range(start: &CFType, end: &CFType) -> TextResult<CFType> {
    // SAFETY: `start` and `end` are retained `AXTextMarker` CF objects; `ptr::null()` selects the
    // default `CFAllocator`.
    let raw =
        unsafe { AXTextMarkerRangeCreate(ptr::null(), start.as_CFTypeRef(), end.as_CFTypeRef()) };
    if raw.is_null() {
        return Err("AXTextMarkerRangeCreate returned null".into());
    }
    // SAFETY: `raw` is non-null and follows the Core Foundation Create Rule.
    Ok(unsafe { CFType::wrap_under_create_rule(raw) })
}

/// Copies the start `AXTextMarker` from an `AXTextMarkerRange`.
pub fn copy_start_marker(range: &CFType) -> TextResult<CFType> {
    // SAFETY: `range` is a valid retained `AXTextMarkerRange` CF object.
    let raw = unsafe { AXTextMarkerRangeCopyStartMarker(range.as_CFTypeRef()) };
    if raw.is_null() {
        return Err("AXTextMarkerRangeCopyStartMarker returned null".into());
    }
    // SAFETY: `raw` is non-null and follows the Core Foundation Create Rule.
    Ok(unsafe { CFType::wrap_under_create_rule(raw) })
}

/// Reads the substring represented by `range` via `AXStringForTextMarkerRange`.
pub fn string_for_marker_range(element: &AXUIElement, range: &CFType) -> TextResult<String> {
    let val = copy_param_cf(
        element,
        AX_STRING_FOR_TEXT_MARKER_RANGE,
        range.as_CFTypeRef(),
    )?;
    cf_type_to_string(&val)
        .ok_or_else(|| "AXStringForTextMarkerRange did not return CFString".into())
}

/// Reads the full marker string for `element`.
pub fn read_marker_full_string(element: &AXUIElement) -> TextResult<String> {
    let full_range = text_marker_range_for_element(element)?;
    string_for_marker_range(element, &full_range)
}

/// Walks `AXNextTextMarkerForTextMarker` starting at `start_marker` up to `target_offset`,
/// returning `target_offset + 1` markers.
pub fn walk_markers_up_to(
    element: &AXUIElement,
    start_marker: &CFType,
    target_offset: usize,
) -> TextResult<Vec<CFType>> {
    let mut markers = Vec::with_capacity(target_offset + 1);
    markers.push(start_marker.clone());
    extend_markers_to(element, &mut markers, target_offset)?;
    Ok(markers)
}

fn extend_markers_to(
    element: &AXUIElement,
    markers: &mut Vec<CFType>,
    target_offset: usize,
) -> TextResult<()> {
    while markers.len() <= target_offset {
        let current = markers
            .last()
            .ok_or("marker walk started without an initial marker")?;
        let next = copy_param_cf(
            element,
            AX_NEXT_TEXT_MARKER_FOR_TEXT_MARKER,
            current.as_CFTypeRef(),
        )?;
        markers.push(next);
    }
    Ok(())
}

/// Verifies that the marker span `[start_marker, end_marker]` matches `expected` without
/// changing selection (zero selection flash).
pub fn verify_marker_span_text(
    element: &AXUIElement,
    start_marker: &CFType,
    end_marker: &CFType,
    expected: &str,
) -> TextResult<()> {
    let range = create_marker_range(start_marker, end_marker)?;
    let actual = string_for_marker_range(element, &range)?;
    if strip_trailing_feff(&actual) != expected {
        return Err(
            format!("marker span text mismatch: expected {expected:?}, got {actual:?}").into(),
        );
    }
    Ok(())
}

/// Places a collapsed caret (`length = 0`) at `marker` via `AXSelectedTextMarkerRange`.
pub fn set_collapsed_caret(element: &AXUIElement, marker: &CFType) -> TextResult<()> {
    let collapsed = create_marker_range(marker, marker)?;
    set_ax_attr(element, AX_SELECTED_TEXT_MARKER_RANGE, &collapsed)
}

/// Reads the current caret offset in marker-string characters by measuring
/// `AXStringForTextMarkerRange(doc_start..selection_start)`.
///
/// Avoids `AXSelectedTextRange`, which drifts by 1 after rich content in Chromium/Quill.
pub fn read_selected_marker_prefix_chars(
    element: &AXUIElement,
    doc_start: &CFType,
) -> TextResult<usize> {
    let sel_attr = AXAttribute::new(&CFString::new(AX_SELECTED_TEXT_MARKER_RANGE));
    let sel = element.attribute(&sel_attr)?;
    let sel_start = copy_start_marker(&sel)?;
    let prefix_range = create_marker_range(doc_start, &sel_start)?;
    let prefix = string_for_marker_range(element, &prefix_range)?;
    Ok(strip_trailing_feff(&prefix).chars().count())
}

/// Polls `read_selected_marker_prefix_chars` until the caret settles at `expected_offset`.
pub fn wait_for_caret_settle(
    element: &AXUIElement,
    doc_start: &CFType,
    expected_offset: usize,
    timeout: Duration,
) -> TextResult<()> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(actual) = read_selected_marker_prefix_chars(element, doc_start)
            && actual == expected_offset
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let actual = read_selected_marker_prefix_chars(element, doc_start).ok();
            return Err(format!(
                "collapsed caret did not settle to {expected_offset} (got {actual:?})"
            )
            .into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Converts an `AXValue` holding a `CGRect` into a usable non-zero `Rect`.
fn ax_value_to_rect(val: &CFType) -> Option<Rect> {
    let raw = val.as_CFTypeRef();
    // SAFETY: `val` is a valid retained `CFType`, so querying its type ID is safe, and we only
    // cast to `AXValueRef` after confirming `CFGetTypeID(raw) == AXValueGetTypeID()`.
    if unsafe { CFGetTypeID(raw) != AXValueGetTypeID() } {
        return None;
    }

    let ax_value = raw as AXValueRef;
    // SAFETY: `ax_value` was verified above to be an `AXValueRef`.
    if unsafe { AXValueGetType(ax_value) } != kAXValueTypeCGRect {
        return None;
    }

    let mut rect = MaybeUninit::<NSRect>::uninit();
    // SAFETY: `ax_value` holds a `CGRect` and `NSRect` has the same layout as `CGRect` on macOS.
    let ok = unsafe {
        AXValueGetValue(
            ax_value,
            kAXValueTypeCGRect,
            rect.as_mut_ptr().cast::<c_void>(),
        )
    };
    if !ok {
        return None;
    }

    // SAFETY: `AXValueGetValue` returned true, so `rect` was fully initialized.
    let rect = unsafe { rect.assume_init() };
    let rect = Rect {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    };
    (rect.width > 0.0 && rect.height > 0.0).then_some(rect)
}

/// Reads the `AXFrame` attribute of `element` as a usable non-zero `Rect`.
pub fn element_frame(element: &AXUIElement) -> Option<Rect> {
    let attr = AXAttribute::new(&CFString::new("AXFrame"));
    let val = element.attribute(&attr).ok()?;
    ax_value_to_rect(&val)
}

/// Returns true when `rect` appears to be a degenerate container-sized bounding box
/// rather than the bounds of the requested text span.
pub fn is_degenerate_container_rect(
    rect: Rect,
    container_frame: Rect,
    span_len: usize,
    total_len: usize,
) -> bool {
    if container_frame.width <= 0.0 || container_frame.height <= 0.0 {
        return false;
    }

    let covers_container =
        rect.width >= container_frame.width - 4.0 && rect.height >= container_frame.height - 4.0;
    if !covers_container {
        return false;
    }

    let span_chars = f64::from(u32::try_from(span_len.max(1)).unwrap_or(u32::MAX));
    (span_len < total_len && rect.height > 28.0) || rect.width > span_chars * 25.0
}

/// Queries `AXBoundsForTextMarkerRange` for `range` and returns a usable non-zero `Rect`.
pub fn bounds_for_marker_range(element: &AXUIElement, range: &CFType) -> Option<Rect> {
    let val = copy_param_cf(
        element,
        AX_BOUNDS_FOR_TEXT_MARKER_RANGE,
        range.as_CFTypeRef(),
    )
    .ok()?;
    ax_value_to_rect(&val)
}

/// Lazily caches walked text markers for a single element during a lint pass so multiple
/// lints in the same editor reuse prefix marker walks when querying bounds.
pub struct MarkerBoundsCache {
    marker_clean: String,
    markers: Vec<CFType>,
    element_frame: Option<Rect>,
}

impl MarkerBoundsCache {
    pub fn new(element: &AXUIElement) -> Option<Self> {
        let full_range = text_marker_range_for_element(element).ok()?;
        let doc_start = copy_start_marker(&full_range).ok()?;
        let raw = string_for_marker_range(element, &full_range).ok()?;
        let marker_clean = strip_trailing_feff(&raw).to_string();
        let element_frame = element_frame(element);
        Some(Self {
            marker_clean,
            markers: vec![doc_start],
            element_frame,
        })
    }

    pub fn rect_for_ax_span(
        &mut self,
        element: &AXUIElement,
        ax_text: &str,
        span: Span<char>,
    ) -> Option<Rect> {
        let marker_span = align_ax_span_to_marker(ax_text, &self.marker_clean, span).ok()?;
        extend_markers_to(element, &mut self.markers, marker_span.end).ok()?;
        let range = create_marker_range(
            &self.markers[marker_span.start],
            &self.markers[marker_span.end],
        )
        .ok()?;
        let rect = bounds_for_marker_range(element, &range)?;
        if self.element_frame.is_some_and(|frame| {
            is_degenerate_container_rect(rect, frame, span.len(), ax_text.chars().count())
        }) {
            return None;
        }
        Some(rect)
    }
}

fn copy_param_cf(element: &AXUIElement, name: &str, param: CFTypeRef) -> TextResult<CFType> {
    let attr = CFString::new(name);
    let mut out = ptr::null();
    // SAFETY: `element` and `attr` are valid retained CF objects, `param` is a valid CF object
    // reference for the duration of the call, and `out` is a writable out-pointer.
    let err = unsafe {
        AXUIElementCopyParameterizedAttributeValue(
            element.as_concrete_TypeRef(),
            attr.as_concrete_TypeRef(),
            param,
            &raw mut out,
        )
    };
    if err != kAXErrorSuccess || out.is_null() {
        return Err(format!("{name} failed: {}", error_string(err)).into());
    }
    // SAFETY: Call succeeded and returned a non-null retained object (Create Rule).
    Ok(unsafe { CFType::wrap_under_create_rule(out) })
}

fn set_ax_attr(element: &AXUIElement, name: &str, value: &CFType) -> TextResult<()> {
    let attr = CFString::new(name);
    // SAFETY: `element`, `attr`, and `value` are valid retained CF objects for this call.
    let err = unsafe {
        AXUIElementSetAttributeValue(
            element.as_concrete_TypeRef(),
            attr.as_concrete_TypeRef(),
            value.as_CFTypeRef(),
        )
    };
    if err != kAXErrorSuccess {
        return Err(format!("set {name} failed: {}", error_string(err)).into());
    }
    Ok(())
}

fn is_attribute_settable(element: &AXUIElement, name: &str) -> bool {
    let attr = CFString::new(name);
    let mut settable: u8 = 0;
    // SAFETY: `element` and `attr` are valid retained CF objects, and `settable` is a writable
    // `Boolean` (`u8`) out-pointer.
    let err = unsafe {
        AXUIElementIsAttributeSettable(
            element.as_concrete_TypeRef(),
            attr.as_concrete_TypeRef(),
            &raw mut settable,
        )
    };
    err == kAXErrorSuccess && settable != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_exact_plain_text() {
        let span =
            align_ax_span_to_marker("hello teh world", "hello teh world", Span::new(6, 9)).unwrap();
        assert_eq!(span, Span::new(6, 9));
    }

    #[test]
    fn align_omitted_paragraph_newlines() {
        // AXValue includes '\n' between paragraphs; Slack marker string omits them.
        let ax = "first line\nsecond teh line\nthird";
        let marker = "first linesecond teh linethird";
        // "teh" in ax is at 18..21; in marker it is at 17..20.
        let span = align_ax_span_to_marker(ax, marker, Span::new(18, 21)).unwrap();
        assert_eq!(span, Span::new(17, 20));
        let slice: String = marker.chars().skip(span.start).take(span.len()).collect();
        assert_eq!(slice, "teh");
    }

    #[test]
    fn align_emoji_double_newline_to_fffc() {
        // Slack represents emoji as "\n\n" in AXValue and U+FFFC in marker string.
        let ax = "hi \n\n teh";
        let marker = "hi \u{FFFC} teh";
        let span = align_ax_span_to_marker(ax, marker, Span::new(6, 9)).unwrap();
        assert_eq!(span, Span::new(5, 8));
        let slice: String = marker.chars().skip(span.start).take(span.len()).collect();
        assert_eq!(slice, "teh");
    }

    #[test]
    fn align_tolerates_trailing_feff() {
        let ax = "hello teh";
        let marker = "hello teh\u{FEFF}\u{FEFF}";
        let span = align_ax_span_to_marker(ax, marker, Span::new(6, 9)).unwrap();
        assert_eq!(span, Span::new(6, 9));
    }

    #[test]
    fn align_handles_zero_width_fffc_adjacent_to_span() {
        let ax = "teh world";
        let marker = "teh\u{FFFC} world";
        assert_eq!(
            align_ax_span_to_marker(ax, marker, Span::new(0, 3)).unwrap(),
            Span::new(0, 3)
        );
        assert_eq!(
            align_ax_span_to_marker(ax, marker, Span::new(4, 9)).unwrap(),
            Span::new(5, 10)
        );
    }

    #[test]
    fn align_rejects_fffc_overlap_direct_and_emoji_newlines() {
        // Direct U+FFFC overlap in both strings.
        assert_eq!(
            align_ax_span_to_marker("hi \u{FFFC} there", "hi \u{FFFC} there", Span::new(2, 5)),
            Err(AlignmentError::EmbeddedObjectOverlap)
        );

        // Slack emoji encoded as "\n\n" in AXValue and U+FFFC in marker string.
        assert_eq!(
            align_ax_span_to_marker("hi \n\n teh", "hi \u{FFFC} teh", Span::new(3, 5)),
            Err(AlignmentError::EmbeddedObjectOverlap)
        );
        assert_eq!(
            align_ax_span_to_marker("hi \n\n teh", "hi \u{FFFC} teh", Span::new(2, 6)),
            Err(AlignmentError::EmbeddedObjectOverlap)
        );
        assert_eq!(
            align_ax_span_to_marker("teh world", "teh\u{FFFC} world", Span::new(2, 5)),
            Err(AlignmentError::EmbeddedObjectOverlap)
        );
    }

    #[test]
    fn align_rejects_span_crossing_omitted_newline() {
        let ax = "hello\nworld";
        let marker = "helloworld";
        assert_eq!(
            align_ax_span_to_marker(ax, marker, Span::new(4, 7)),
            Err(AlignmentError::SpanTextMismatch)
        );
    }

    #[test]
    fn align_rejects_unaligned_and_out_of_bounds() {
        assert_eq!(
            align_ax_span_to_marker("abc", "xyz", Span::new(0, 3)),
            Err(AlignmentError::UnalignedText)
        );
        assert_eq!(
            align_ax_span_to_marker("abc", "abc", Span::new(0, 4)),
            Err(AlignmentError::OutOfBounds)
        );
    }

    #[test]
    fn align_handles_empty_insert_after_span_after_newline_and_emoji() {
        let ax = "doc?\n\n\nThanks";
        let marker = "doc?\u{FFFC}Thanks";
        // InsertAfter at end of "Thanks" (char 13 in ax -> char 11 in marker).
        assert_eq!(
            align_ax_span_to_marker(ax, marker, Span::new(13, 13)).unwrap(),
            Span::new(11, 11)
        );
        assert_eq!(
            align_ax_span_to_marker(ax, marker, Span::new(0, 0)).unwrap(),
            Span::new(0, 0)
        );
    }

    #[test]
    fn embedded_object_and_feff_helpers() {
        assert!(contains_embedded_object("a\u{FFFC}b"));
        assert!(!contains_embedded_object("a🚀b"));
        assert_eq!(strip_trailing_feff("hello\u{FEFF}\u{FEFF}"), "hello");
        assert_eq!(strip_trailing_feff("hello"), "hello");
    }

    #[test]
    fn caret_delta_restoration_before_inside_and_after() {
        // Before edit: unchanged.
        assert_eq!(adjust_caret_offset(2, 5, 8, 2), 2);
        assert_eq!(adjust_caret_offset(5, 5, 8, -2), 5);
        // After edit: shifted by delta.
        assert_eq!(adjust_caret_offset(10, 5, 8, 2), 12);
        assert_eq!(adjust_caret_offset(10, 5, 8, -2), 8);
        assert_eq!(adjust_caret_offset(8, 5, 8, -3), 5);
        // Inside edit: moved to end of replacement.
        assert_eq!(adjust_caret_offset(6, 5, 8, 1), 9);
        assert_eq!(adjust_caret_offset(6, 5, 8, -2), 6);
        // Saturates at 0 instead of underflowing.
        assert_eq!(adjust_caret_offset(2, 0, 2, -10), 0);
    }

    #[test]
    fn degenerate_container_rect_rejects_full_composer_bounds() {
        let container_40 = Rect::new(100.0, 200.0, 600.0, 40.0);
        let container_22 = Rect::new(100.0, 200.0, 600.0, 22.0);
        let container_multiline = Rect::new(100.0, 200.0, 400.0, 66.0);

        // 3-char typo spanning entire 600×40 or 600×22 composer.
        assert!(is_degenerate_container_rect(
            container_40,
            container_40,
            3,
            40
        ));
        assert!(is_degenerate_container_rect(
            container_22,
            container_22,
            3,
            40
        ));

        // 20-char lint in 80-char 400×66 multi-line composer.
        assert!(is_degenerate_container_rect(
            container_multiline,
            container_multiline,
            20,
            80
        ));

        // Normal 25×18 word rect inside 600×40 composer.
        assert!(!is_degenerate_container_rect(
            Rect::new(120.0, 210.0, 25.0, 18.0),
            container_40,
            3,
            40
        ));

        // Full-sentence 50-char lint filling 400×22 single-line field.
        let field_400_22 = Rect::new(100.0, 200.0, 400.0, 22.0);
        assert!(!is_degenerate_container_rect(
            field_400_22,
            field_400_22,
            50,
            50
        ));

        // 45-char clause (360×18) inside 400×22 single-line field.
        assert!(!is_degenerate_container_rect(
            Rect::new(100.0, 200.0, 360.0, 18.0),
            field_400_22,
            45,
            50
        ));
    }
}
