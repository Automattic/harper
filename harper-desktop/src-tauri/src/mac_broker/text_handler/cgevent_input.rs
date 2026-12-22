use core_graphics::{
    event::{CGEvent, CGEventFlags},
    event_source::{CGEventSource, CGEventSourceStateID},
};

pub const MAX_CGEVENT_UTF16_UNITS: usize = 20;

const KEYCODE_BACKSPACE: u16 = 51;
const KEYCODE_UNICODE: u16 = 0;

/// Minimal edit needed to transform one string into another after trimming shared prefix/suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimmedEdit {
    pub start_char_offset: usize,
    pub delete_chars: usize,
    pub insert_text: String,
}

#[cfg(test)]
impl TrimmedEdit {
    pub fn is_noop(&self) -> bool {
        self.delete_chars == 0 && self.insert_text.is_empty()
    }
}

/// Narrows a replacement from `old` to `new` by stripping common leading and trailing characters.
pub fn trim_edit(old: &str, new: &str) -> TrimmedEdit {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();

    let prefix_len = old_chars
        .iter()
        .zip(&new_chars)
        .take_while(|(a, b)| a == b)
        .count();

    let old_rem = &old_chars[prefix_len..];
    let new_rem = &new_chars[prefix_len..];

    let suffix_len = old_rem
        .iter()
        .rev()
        .zip(new_rem.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();

    let delete_chars = old_rem.len() - suffix_len;
    let insert_text = new_rem[..new_rem.len() - suffix_len].iter().collect();

    TrimmedEdit {
        start_char_offset: prefix_len,
        delete_chars,
        insert_text,
    }
}

/// Splits `text` into UTF-16 code-unit chunks of at most `max_units` without splitting surrogate
/// pairs.
///
/// Note: when `max_units == 1`, a non-BMP character (2 UTF-16 code units) is emitted as a single
/// 2-unit chunk rather than splitting its surrogate pair.
pub fn chunk_utf16(text: &str, max_units: usize) -> Vec<Vec<u16>> {
    if text.is_empty() || max_units == 0 {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut buf = [0u16; 2];

    for ch in text.chars() {
        let units = ch.encode_utf16(&mut buf);
        if !current.is_empty() && current.len() + units.len() > max_units {
            chunks.push(std::mem::take(&mut current));
        }
        current.extend_from_slice(units);
    }

    if !current.is_empty() {
        chunks.push(current);
    }

    chunks
}

/// Posts `count` Backspace key events directly to `pid` with modifier flags cleared.
pub fn post_backspaces(pid: i32, count: usize) -> Result<(), Box<dyn std::error::Error>> {
    if count == 0 {
        return Ok(());
    }

    let source =
        CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "keyboard unavailable")?;
    for _ in 0..count {
        let down = CGEvent::new_keyboard_event(source.clone(), KEYCODE_BACKSPACE, true)
            .map_err(|_| "keyboard event unavailable")?;
        let up = CGEvent::new_keyboard_event(source.clone(), KEYCODE_BACKSPACE, false)
            .map_err(|_| "keyboard event unavailable")?;
        down.set_flags(CGEventFlags::CGEventFlagNull);
        up.set_flags(CGEventFlags::CGEventFlagNull);
        down.post_to_pid(pid);
        up.post_to_pid(pid);
    }

    Ok(())
}

/// Posts `text` to `pid` using surrogate-safe chunked Unicode `CGEvent`s with modifier flags
/// cleared.
pub fn post_unicode_text(pid: i32, text: &str) -> Result<(), Box<dyn std::error::Error>> {
    let chunks = chunk_utf16(text, MAX_CGEVENT_UTF16_UNITS);
    if chunks.is_empty() {
        return Ok(());
    }

    let source =
        CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "keyboard unavailable")?;
    for chunk in chunks {
        let down = CGEvent::new_keyboard_event(source.clone(), KEYCODE_UNICODE, true)
            .map_err(|_| "keyboard event unavailable")?;
        let up = CGEvent::new_keyboard_event(source.clone(), KEYCODE_UNICODE, false)
            .map_err(|_| "keyboard event unavailable")?;
        down.set_flags(CGEventFlags::CGEventFlagNull);
        up.set_flags(CGEventFlags::CGEventFlagNull);
        down.set_string_from_utf16_unchecked(&chunk);
        up.set_string_from_utf16_unchecked(&chunk);
        down.post_to_pid(pid);
        up.post_to_pid(pid);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_edit_replaces_minimal_middle() {
        assert_eq!(
            trim_edit("recieve", "receive"),
            TrimmedEdit {
                start_char_offset: 3,
                delete_chars: 2,
                insert_text: "ei".to_string(),
            }
        );
    }

    #[test]
    fn trim_edit_handles_insert() {
        assert_eq!(
            trim_edit("cat", "cats"),
            TrimmedEdit {
                start_char_offset: 3,
                delete_chars: 0,
                insert_text: "s".to_string(),
            }
        );
    }

    #[test]
    fn trim_edit_handles_delete() {
        assert_eq!(
            trim_edit("cats", "cat"),
            TrimmedEdit {
                start_char_offset: 3,
                delete_chars: 1,
                insert_text: String::new(),
            }
        );
    }

    #[test]
    fn trim_edit_handles_identical() {
        let trimmed = trim_edit("hello", "hello");
        assert!(trimmed.is_noop());
        assert_eq!(
            trimmed,
            TrimmedEdit {
                start_char_offset: 5,
                delete_chars: 0,
                insert_text: String::new(),
            }
        );
    }

    #[test]
    fn trim_edit_handles_unicode_and_emoji() {
        assert_eq!(
            trim_edit("😀teh😀", "😀the😀"),
            TrimmedEdit {
                start_char_offset: 2,
                delete_chars: 2,
                insert_text: "he".to_string(),
            }
        );
    }

    #[test]
    fn chunk_utf16_respects_max_units() {
        let text = "abcdefghijklmnopqrstuvwxyz0123456789";
        let chunks = chunk_utf16(text, MAX_CGEVENT_UTF16_UNITS);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 20);
        assert_eq!(chunks[1].len(), 16);
        let round_trip: String = chunks
            .iter()
            .map(|chunk| String::from_utf16(chunk).expect("valid utf-16 chunk"))
            .collect();
        assert_eq!(round_trip, text);
    }

    #[test]
    fn chunk_utf16_never_splits_surrogate_pair_at_boundary() {
        let text = format!("{}😀z", "a".repeat(19));
        let chunks = chunk_utf16(&text, MAX_CGEVENT_UTF16_UNITS);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 19);
        assert_eq!(chunks[1].len(), 3);
        for chunk in &chunks {
            assert!(chunk.len() <= MAX_CGEVENT_UTF16_UNITS);
            assert!(String::from_utf16(chunk).is_ok());
        }
        let round_trip: String = chunks
            .iter()
            .map(|chunk| String::from_utf16(chunk).unwrap())
            .collect();
        assert_eq!(round_trip, text);
    }

    #[test]
    fn chunk_utf16_round_trips_empty_and_emoji_only() {
        assert_eq!(
            chunk_utf16("", MAX_CGEVENT_UTF16_UNITS),
            Vec::<Vec<u16>>::new()
        );

        let emojis = "😀".repeat(15);
        let chunks = chunk_utf16(&emojis, MAX_CGEVENT_UTF16_UNITS);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 20);
        assert_eq!(chunks[1].len(), 10);
        let round_trip: String = chunks
            .iter()
            .map(|chunk| String::from_utf16(chunk).unwrap())
            .collect();
        assert_eq!(round_trip, emojis);
    }
}
