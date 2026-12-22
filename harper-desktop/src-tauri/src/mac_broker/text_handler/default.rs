use super::super::accessibility_text::cf_type_to_string;
use super::{TextHandler, TextResult, TextTarget};
use accessibility::attribute::AXUIElementAttributes;
use core_foundation::{base::TCFType, string::CFString};
use harper_core::{Span, linting::Suggestion};

/// Reads and replaces AXValue for editors without a registered handler.
pub struct DefaultTextHandler;
impl TextHandler for DefaultTextHandler {
    fn read_text(&self, target: &TextTarget) -> TextResult<String> {
        cf_type_to_string(&target.element.value()?).ok_or_else(|| "editor value is not text".into())
    }
    fn write_text(
        &self,
        target: &TextTarget,
        snapshot: &str,
        span: Span<char>,
        suggestion: &Suggestion,
    ) -> TextResult<()> {
        let current = self.read_text(target)?;
        let updated = apply_checked_edit(&current, snapshot, span, suggestion)?;
        target
            .element
            .set_value(CFString::new(&updated).as_CFType())?;
        Ok(())
    }
}

/// Validates that the editor text still matches `snapshot` and `span` is in bounds before
/// applying `suggestion`.
fn apply_checked_edit(
    current: &str,
    snapshot: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> Result<String, &'static str> {
    if current != snapshot {
        return Err("editor text changed after linting");
    }

    let mut chars: Vec<char> = current.chars().collect();
    if span.start > span.end || span.end > chars.len() {
        return Err("lint span is outside editor text");
    }

    suggestion.apply(span, &mut chars);
    Ok(chars.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_edit_when_snapshot_matches_and_span_is_in_bounds() {
        let updated = apply_checked_edit(
            "teh cat",
            "teh cat",
            Span::new(0, 3),
            &Suggestion::ReplaceWith("the".chars().collect()),
        )
        .unwrap();
        assert_eq!(updated, "the cat");
    }

    #[test]
    fn rejects_stale_snapshot() {
        let err = apply_checked_edit(
            "teh dog",
            "teh cat",
            Span::new(0, 3),
            &Suggestion::ReplaceWith("the".chars().collect()),
        )
        .unwrap_err();
        assert_eq!(err, "editor text changed after linting");
    }

    #[test]
    fn rejects_out_of_bounds_span() {
        let err = apply_checked_edit("short", "short", Span::new(0, 10), &Suggestion::Remove)
            .unwrap_err();
        assert_eq!(err, "lint span is outside editor text");
    }

    #[test]
    fn rejects_inverted_span() {
        let mut inverted = Span::ZERO;
        inverted.start = 4;
        inverted.end = 2;
        let err = apply_checked_edit("short", "short", inverted, &Suggestion::Remove).unwrap_err();
        assert_eq!(err, "lint span is outside editor text");
    }
}
