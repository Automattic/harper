use super::super::accessibility_text::cf_type_to_string;
use super::cgevent_input::{post_backspaces, post_unicode_text, trim_edit};
use super::{DefaultTextHandler, TextHandler, TextResult, TextTarget};
use accessibility::{attribute::AXUIElementAttributes, ui_element::AXUIElement};
use accessibility_sys::{
    AXUIElementCopyParameterizedAttributeValue, AXValueCreate, AXValueGetValue, AXValueRef,
    kAXErrorSuccess, kAXValueTypeCFRange,
};
use core_foundation::{
    base::{CFRange, CFType, TCFType},
    string::CFString,
};
use harper_core::{Span, linting::Suggestion};
use std::ptr;
/// Reads Discord's AX text but commits edits through native input to update its draft model.
pub struct DiscordTextHandler;
impl TextHandler for DiscordTextHandler {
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
        apply_discord_edit(
            target.pid,
            &target.element,
            snapshot,
            span.start..span.end,
            suggestion,
        )
    }
}
#[derive(Debug, PartialEq, Eq)]
struct DiscordEdit {
    char_start: usize,
    char_end: usize,
    utf16_len: isize,
    insert_text: String,
}

/// Maps Harper's character span to the minimal trimmed character range, UTF-16 selection length,
/// and replacement text a native editor needs. Rejects stale snapshots rather than editing
/// whatever now occupies the same offsets.
fn discord_edit(
    snapshot: &str,
    current: &str,
    span: std::ops::Range<usize>,
    suggestion: &Suggestion,
) -> Option<DiscordEdit> {
    if snapshot != current || span.start > span.end {
        return None;
    }
    let chars: Vec<char> = snapshot.chars().collect();
    if span.end > chars.len() {
        return None;
    }
    let (base_start, old_slice, new_slice) = match suggestion {
        Suggestion::InsertAfter(text) => (span.end, String::new(), text.iter().collect::<String>()),
        Suggestion::Remove => (
            span.start,
            chars[span.start..span.end].iter().collect::<String>(),
            String::new(),
        ),
        Suggestion::ReplaceWith(text) => (
            span.start,
            chars[span.start..span.end].iter().collect::<String>(),
            text.iter().collect::<String>(),
        ),
    };
    let trimmed = trim_edit(&old_slice, &new_slice);
    let char_start = base_start + trimmed.start_char_offset;
    let char_end = char_start + trimmed.delete_chars;
    let utf16_len = isize::try_from(
        chars[char_start..char_end]
            .iter()
            .map(|ch| ch.len_utf16())
            .sum::<usize>(),
    )
    .ok()?;
    Some(DiscordEdit {
        char_start,
        char_end,
        utf16_len,
        insert_text: trimmed.insert_text,
    })
}

/// Discord may expose layout newlines around inline emoji in AXValue but omit them
/// from selectable text. Confirm the entire prefix against AXStringForRange before
/// using either coordinate system; do not guess when neither representation matches.
fn discord_prefix_offset(element: &AXUIElement, prefix: &str) -> Option<isize> {
    for candidate in [prefix.to_owned(), prefix.replace('\n', "")] {
        let length = isize::try_from(candidate.encode_utf16().count()).ok()?;
        if length == 0 {
            return Some(0);
        }
        let range = CFRange {
            location: 0,
            length,
        };
        let raw = unsafe { AXValueCreate(kAXValueTypeCFRange, (&range as *const CFRange).cast()) };
        if raw.is_null() {
            return None;
        }
        let parameter = unsafe { CFType::wrap_under_create_rule(raw.cast()) };
        let mut result = ptr::null();
        let status = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                element.as_concrete_TypeRef(),
                CFString::new(accessibility_sys::kAXStringForRangeParameterizedAttribute)
                    .as_concrete_TypeRef(),
                parameter.as_CFTypeRef(),
                &mut result,
            )
        };
        if status == kAXErrorSuccess && !result.is_null() {
            let text = unsafe { CFType::wrap_under_create_rule(result) };
            if cf_type_to_string(&text).as_deref() == Some(&candidate) {
                return Some(length);
            }
        }
        if !prefix.contains('\n') {
            break;
        }
    }
    None
}

/// Returns focus from Harper's popup, verifies the original editor and its selection,
/// then delivers native keyboard input. Never fall back to writing AXValue: it changes
/// Discord's rendered text without committing the corresponding draft edit.
fn apply_discord_edit(
    pid: i32,
    element: &AXUIElement,
    snapshot: &str,
    span: std::ops::Range<usize>,
    suggestion: &Suggestion,
) -> Result<(), Box<dyn std::error::Error>> {
    use super::super::{ax_element_attribute, focused_window_pid::focused_window_pid};
    use accessibility::attribute::AXAttribute;
    use accessibility_sys::{kAXFocusedUIElementAttribute, kAXSelectedTextRangeAttribute};
    let app = AXUIElement::application(pid);
    let front = focused_window_pid()?;
    if front == std::process::id() as i32 {
        app.set_frontmost(true)?;
        // Chromium restores AXFocusedUIElement asynchronously after activation.
        for _ in 0..15 {
            let front = focused_window_pid()?;
            if front != std::process::id() as i32 && front != pid {
                break;
            }
            if front == pid && ax_element_attribute(&app, kAXFocusedUIElementAttribute).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if focused_window_pid()? != pid
        || ax_element_attribute(&app, kAXFocusedUIElementAttribute)? != *element
    {
        return Err("target is not focused".into());
    }
    let current = cf_type_to_string(&element.value()?).ok_or("not text")?;
    let edit = discord_edit(snapshot, &current, span, suggestion).ok_or("stale suggestion")?;
    if edit.utf16_len == 0 && edit.insert_text.is_empty() {
        return Ok(());
    }
    let prefix = |n| current.chars().take(n).collect::<String>();
    let location = discord_prefix_offset(element, &prefix(edit.char_start))
        .ok_or("unmapped selection start")?;
    let end =
        discord_prefix_offset(element, &prefix(edit.char_end)).ok_or("unmapped selection end")?;
    if end - location != edit.utf16_len {
        return Err("non-text content inside edit".into());
    }
    let range = CFRange {
        location,
        length: edit.utf16_len,
    };
    let raw = unsafe { AXValueCreate(kAXValueTypeCFRange, (&range as *const CFRange).cast()) };
    if raw.is_null() {
        return Err("invalid selection".into());
    }
    let value = unsafe { CFType::wrap_under_create_rule(raw.cast()) };
    let selection = AXAttribute::new(&CFString::new(kAXSelectedTextRangeAttribute));
    element.set_attribute(&selection, value)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
    loop {
        let selected = element.attribute(&selection)?;
        let mut actual = CFRange {
            location: 0,
            length: 0,
        };
        if !unsafe {
            AXValueGetValue(
                selected.as_CFTypeRef() as AXValueRef,
                kAXValueTypeCFRange,
                (&mut actual as *mut CFRange).cast(),
            )
        } {
            return Err("invalid selection readback".into());
        }
        if actual == range {
            break;
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!("selection {actual:?} did not settle to {range:?}").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if focused_window_pid()? != pid
        || ax_element_attribute(&app, kAXFocusedUIElementAttribute)? != *element
    {
        return Err("editor focus changed".into());
    }
    if edit.insert_text.is_empty() {
        post_backspaces(pid, 1)?;
    } else {
        post_unicode_text(pid, &edit.insert_text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_edit_trims_shared_prefix_and_suffix() {
        let edit = discord_edit(
            "I recieve mail",
            "I recieve mail",
            2..9,
            &Suggestion::ReplaceWith("receive".chars().collect()),
        )
        .unwrap();
        assert_eq!(
            edit,
            DiscordEdit {
                char_start: 5,
                char_end: 7,
                utf16_len: 2,
                insert_text: "ei".to_string(),
            }
        );
    }

    #[test]
    fn discord_edit_rejects_stale_snapshot() {
        assert_eq!(
            discord_edit("hello", "world", 0..5, &Suggestion::Remove),
            None
        );
    }
}
