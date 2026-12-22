use super::super::core_foundation_utilities::ax_element_attribute;
use super::super::focused_window_pid::focused_window_pid;
use super::cgevent_input::{post_backspaces, post_unicode_text, trim_edit};
use super::markers::{
    adjust_caret_offset, align_ax_span_to_marker, contains_embedded_object, copy_start_marker,
    read_marker_full_string, read_selected_marker_prefix_chars, set_collapsed_caret,
    strip_trailing_feff, text_marker_range_for_element, verify_marker_span_text,
    wait_for_caret_settle, walk_markers_up_to,
};
use super::rich_detect::{collect_static_text_values, span_overlaps_mention_nodes};
use super::{DefaultTextHandler, TextHandler, TextResult, TextTarget};
use accessibility::attribute::AXUIElementAttributes;
use accessibility::ui_element::AXUIElement;
use accessibility_sys::kAXFocusedUIElementAttribute;
use harper_core::{Span, linting::Suggestion};
use std::thread;
use std::time::{Duration, Instant};

const FOCUS_RESTORE_ATTEMPTS: usize = 15;
const FOCUS_RESTORE_POLL_INTERVAL: Duration = Duration::from_millis(10);
const CARET_SETTLE_TIMEOUT: Duration = Duration::from_millis(200);
const EDIT_SETTLE_TIMEOUT: Duration = Duration::from_millis(250);
const EDIT_SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Flash-free rich-editor text handler using AX text markers + collapsed caret + CGEvents.
///
/// Preserves inline formatting (bold, italic, code, links), embedded emoji (`U+FFFC`),
/// mentions (F9 guard), and native `1x Cmd+Z` undo without touching the clipboard or
/// flashing a visible text selection.
pub struct CaretKeysTextHandler;

impl TextHandler for CaretKeysTextHandler {
    fn read_text(&self, target: &TextTarget) -> TextResult<String> {
        DefaultTextHandler.read_text(target)
    }

    fn write_text(
        &self,
        target: &TextTarget,
        snapshot: &str,
        span: Span<char>,
        suggestion: &Suggestion,
    ) -> TextResult<()> {
        apply_caret_keys_edit(target.pid, &target.element, snapshot, span, suggestion)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CaretKeysEditPlan {
    trimmed_start: usize,
    trimmed_end: usize,
    delete_chars: usize,
    insert_text: String,
    expected_span_text: String,
    char_delta: isize,
    expected_after_marker: String,
    noop: bool,
}

impl CaretKeysEditPlan {
    fn is_noop(&self) -> bool {
        self.noop
    }
}

/// Pure planning step: validates snapshot freshness, aligns `AXValue` coordinates to the
/// marker string, rejects `U+FFFC` overlap, and narrows the edit with `trim_edit`.
fn plan_caret_keys_edit(
    snapshot: &str,
    current_ax_value: &str,
    marker_str: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> TextResult<CaretKeysEditPlan> {
    if current_ax_value != snapshot {
        return Err("editor text changed after linting".into());
    }

    let marker_clean = strip_trailing_feff(marker_str);
    let marker_span = align_ax_span_to_marker(current_ax_value, marker_clean, span)?;
    let marker_chars: Vec<char> = marker_clean.chars().collect();

    let (base_start, old_slice, new_slice) = match suggestion {
        Suggestion::InsertAfter(text) => (
            marker_span.end,
            String::new(),
            text.iter().collect::<String>(),
        ),
        Suggestion::Remove => (
            marker_span.start,
            marker_chars[marker_span.start..marker_span.end]
                .iter()
                .collect::<String>(),
            String::new(),
        ),
        Suggestion::ReplaceWith(text) => (
            marker_span.start,
            marker_chars[marker_span.start..marker_span.end]
                .iter()
                .collect::<String>(),
            text.iter().collect::<String>(),
        ),
    };

    if contains_embedded_object(&old_slice) {
        return Err("edit span overlaps an embedded object (U+FFFC)".into());
    }

    let trimmed = trim_edit(&old_slice, &new_slice);
    let noop = trimmed.is_noop();
    let trimmed_start = base_start + trimmed.start_char_offset;
    let trimmed_end = trimmed_start + trimmed.delete_chars;
    let expected_span_text: String = marker_chars[trimmed_start..trimmed_end].iter().collect();

    let insert_len = isize::try_from(trimmed.insert_text.chars().count())
        .map_err(|_| "replacement text length overflow")?;
    let delete_len =
        isize::try_from(trimmed.delete_chars).map_err(|_| "deleted text length overflow")?;
    let char_delta = insert_len - delete_len;

    let mut after_chars = Vec::with_capacity(marker_chars.len().saturating_add_signed(char_delta));
    after_chars.extend_from_slice(&marker_chars[..trimmed_start]);
    after_chars.extend(trimmed.insert_text.chars());
    after_chars.extend_from_slice(&marker_chars[trimmed_end..]);
    let expected_after_marker: String = after_chars.into_iter().collect();

    Ok(CaretKeysEditPlan {
        trimmed_start,
        trimmed_end,
        delete_chars: trimmed.delete_chars,
        insert_text: trimmed.insert_text,
        expected_span_text,
        char_delta,
        expected_after_marker,
        noop,
    })
}

fn ensure_target_focused(pid: i32, element: &AXUIElement) -> TextResult<()> {
    let app = AXUIElement::application(pid);
    let front = focused_window_pid()?;
    let self_pid = i32::try_from(std::process::id()).map_err(|_| "process id overflow")?;
    if front == self_pid {
        app.set_frontmost(true)?;
        // Chromium/Electron restores AXFocusedUIElement asynchronously after activation.
        for _ in 0..FOCUS_RESTORE_ATTEMPTS {
            let front = focused_window_pid()?;
            if front != self_pid && front != pid {
                break;
            }
            if front == pid && ax_element_attribute(&app, kAXFocusedUIElementAttribute).is_ok() {
                break;
            }
            thread::sleep(FOCUS_RESTORE_POLL_INTERVAL);
        }
    }

    verify_target_focused(pid, element)
}

fn verify_target_focused(pid: i32, element: &AXUIElement) -> TextResult<()> {
    let app = AXUIElement::application(pid);
    if focused_window_pid()? != pid
        || ax_element_attribute(&app, kAXFocusedUIElementAttribute)? != *element
    {
        return Err("target is not focused".into());
    }
    Ok(())
}

fn apply_caret_keys_edit(
    pid: i32,
    element: &AXUIElement,
    snapshot: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> TextResult<()> {
    // Capture prior caret before focus/selection changes if markers are already readable.
    let initial_prior_caret = text_marker_range_for_element(element)
        .and_then(|full| copy_start_marker(&full))
        .and_then(|start| read_selected_marker_prefix_chars(element, &start))
        .ok();

    ensure_target_focused(pid, element)?;

    let current = super::super::accessibility_text::cf_type_to_string(&element.value()?)
        .ok_or("editor value is not text")?;
    if current != snapshot {
        return Err("editor text changed after linting".into());
    }

    // F9 mention guard: never rewrite text overlapping an `@`-prefixed mention node.
    let static_texts = collect_static_text_values(element);
    if span_overlaps_mention_nodes(&current, span, &static_texts) {
        return Err("refusing to edit inside a mention".into());
    }

    let full_range = text_marker_range_for_element(element)?;
    let doc_start = copy_start_marker(&full_range)?;
    let raw_marker = super::markers::string_for_marker_range(element, &full_range)?;
    let prior_caret =
        initial_prior_caret.or_else(|| read_selected_marker_prefix_chars(element, &doc_start).ok());

    let plan = plan_caret_keys_edit(snapshot, &current, &raw_marker, span, suggestion)?;
    if plan.is_noop() {
        return Ok(());
    }

    // Walk markers only up to trimmed_end (bounded walk).
    let markers = walk_markers_up_to(element, &doc_start, plan.trimmed_end)?;

    // Zero-flash verification of the target slice before moving the caret.
    if plan.delete_chars > 0 {
        verify_marker_span_text(
            element,
            &markers[plan.trimmed_start],
            &markers[plan.trimmed_end],
            &plan.expected_span_text,
        )?;
    }

    // Place a collapsed caret (length = 0) at trimmed_end and verify settle via marker prefix.
    set_collapsed_caret(element, &markers[plan.trimmed_end])?;
    wait_for_caret_settle(element, &doc_start, plan.trimmed_end, CARET_SETTLE_TIMEOUT)?;

    verify_target_focused(pid, element)?;

    post_backspaces(pid, plan.delete_chars)?;
    post_unicode_text(pid, &plan.insert_text)?;

    // Best-effort caret restoration after the edit settles in the marker string.
    if let Some(prior) = prior_caret {
        wait_for_marker_text(element, &plan.expected_after_marker, EDIT_SETTLE_TIMEOUT);
        let restored =
            adjust_caret_offset(prior, plan.trimmed_start, plan.trimmed_end, plan.char_delta);
        if let Ok(new_full) = text_marker_range_for_element(element)
            && let Ok(new_start) = copy_start_marker(&new_full)
            && let Ok(new_markers) = walk_markers_up_to(element, &new_start, restored)
            && let Some(marker) = new_markers.get(restored)
        {
            let _ = set_collapsed_caret(element, marker);
        }
    }

    Ok(())
}

fn wait_for_marker_text(element: &AXUIElement, expected: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(raw) = read_marker_full_string(element)
            && strip_trailing_feff(&raw) == expected
        {
            return;
        }
        thread::sleep(EDIT_SETTLE_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_trimmed_replacement_across_slack_newlines_and_emoji() {
        let ax = "Hello\n\n \nI recieve mail";
        let marker = "Hello\u{FFFC} I recieve mail\u{FEFF}";
        // "recieve" in ax is at 11..18; in marker it is at 9..16.
        let plan = plan_caret_keys_edit(
            ax,
            ax,
            marker,
            Span::new(11, 18),
            &Suggestion::ReplaceWith("receive".chars().collect()),
        )
        .unwrap();

        assert_eq!(plan.trimmed_start, 12);
        assert_eq!(plan.trimmed_end, 14);
        assert_eq!(plan.delete_chars, 2);
        assert_eq!(plan.insert_text, "ei");
        assert_eq!(plan.expected_span_text, "ie");
        assert_eq!(plan.char_delta, 0);
        assert_eq!(plan.expected_after_marker, "Hello\u{FFFC} I receive mail");
    }

    #[test]
    fn plans_insert_after_and_remove() {
        let ins = plan_caret_keys_edit(
            "Hello world",
            "Hello world",
            "Hello world",
            Span::new(0, 5),
            &Suggestion::InsertAfter(",".chars().collect()),
        )
        .unwrap();
        assert_eq!(ins.trimmed_start, 5);
        assert_eq!(ins.trimmed_end, 5);
        assert_eq!(ins.delete_chars, 0);
        assert_eq!(ins.insert_text, ",");
        assert_eq!(ins.char_delta, 1);
        assert_eq!(ins.expected_after_marker, "Hello, world");

        let rem = plan_caret_keys_edit(
            "the the cat",
            "the the cat",
            "the the cat",
            Span::new(0, 4),
            &Suggestion::Remove,
        )
        .unwrap();
        assert_eq!(rem.trimmed_start, 0);
        assert_eq!(rem.trimmed_end, 4);
        assert_eq!(rem.delete_chars, 4);
        assert_eq!(rem.insert_text, "");
        assert_eq!(rem.char_delta, -4);
        assert_eq!(rem.expected_after_marker, "the cat");
    }

    #[test]
    fn rejects_stale_snapshot_and_fffc_overlap() {
        assert!(
            plan_caret_keys_edit(
                "teh cat",
                "teh dog",
                "teh dog",
                Span::new(0, 3),
                &Suggestion::ReplaceWith("the".chars().collect()),
            )
            .is_err()
        );

        assert!(
            plan_caret_keys_edit(
                "hi \n\n teh",
                "hi \n\n teh",
                "hi \u{FFFC} teh",
                Span::new(3, 5),
                &Suggestion::Remove,
            )
            .is_err()
        );
    }
}
