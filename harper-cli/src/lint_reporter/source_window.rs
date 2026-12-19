use std::ops::Range;

use harper_core::Span;

/// Ariadne prints a source line in full and does not wrap it, so lines longer than this are
/// rendered as a bounded window around the lint instead.
const MAX_LINE_LEN: usize = 150;

/// A bounded slice of a document's source that ariadne can render without wrapping.
pub struct LintWindow {
    /// Source identifier, unique within one report.
    ///
    /// This must not carry a location: ariadne appends `line:col` to whatever it is given,
    /// so embedding one here prints the location twice (`file.md:2:9:2:9`).
    pub id: String,
    /// The slice text, with `…` marking truncated edges and newlines making its line
    /// numbers absolute (see [`SourceLines::window_for_lint`]).
    pub text: String,
    /// The lint span, remapped into `text`.
    pub span: Range<usize>,
}

/// Physical (`\n`-delimited) line index over a document's source.
pub struct SourceLines {
    starts: Vec<usize>,
    len: usize,
}

impl SourceLines {
    pub fn new(source: &[char]) -> Self {
        let mut starts = vec![0];
        starts.extend(
            source
                .iter()
                .enumerate()
                .filter(|(_, c)| **c == '\n')
                .map(|(idx, _)| idx + 1),
        );
        Self {
            starts,
            len: source.len(),
        }
    }

    /// The 0-based line containing `index`.
    fn line_of(&self, index: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= index)
            .saturating_sub(1)
    }

    /// The char range of `line`, excluding its trailing newline.
    fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.starts[line];
        let end = self.starts.get(line + 1).map_or(self.len, |&next| next - 1);
        start..end
    }

    /// Clamp `span` to the first physical line it touches.
    ///
    /// Ariadne gives every multi-line label its own margin column, so a file with many
    /// multi-line lints (long sentences, unclosed quotes, ...) produces enormous indentation
    /// even when every source line is short. Rendering the first line only keeps the label
    /// inline; the lint message still describes the full range.
    pub fn clamp_to_line(&self, source: &[char], span: &Span<char>) -> Span<char> {
        let start = span.start.min(source.len());
        let end = span.end.min(source.len()).max(start);
        let line = self.line_of(start);
        let line_range = self.line_range(line);
        Span::new(start, end.min(line_range.end).max(start))
    }

    /// Returns `None` if every line touched by `span` is short enough for ariadne to print in
    /// full. Otherwise, returns a bounded window of the source around `span`, with the span
    /// remapped into it and truncated edges marked with `…`.
    ///
    /// The window is padded with `line` leading newlines so that ariadne prints the lint's
    /// real location: it derives the header's `line:col` and the body gutter alike from the
    /// snippet's own line index, ignoring `display_line_offset` for the gutter
    /// (`ariadne 0.6.0`, `write.rs:339`).
    pub fn window_for_lint(
        &self,
        source: &[char],
        span: &Span<char>,
        identifier: &str,
    ) -> Option<LintWindow> {
        let start = span.start.min(source.len());
        let end = span.end.min(source.len()).max(start);

        let first_line = self.line_of(start);
        let last_line = self.line_of(end.saturating_sub(1).max(start));
        let longest = (first_line..=last_line)
            .map(|line| self.line_range(line).len())
            .max()
            .unwrap_or(0);
        if longest <= MAX_LINE_LEN {
            return None;
        }

        // Centre the window on the lint, keeping the whole span visible when it fits.
        let budget = MAX_LINE_LEN.saturating_sub(end - start);
        let left = (budget / 2).min(start);
        let right = (budget - left).min(source.len() - end);
        let window_start = start - left;
        let window_end = (end + right).min(window_start + MAX_LINE_LEN);

        let prefix = window_start > 0 && source[window_start - 1] != '\n';
        let suffix = window_end < source.len() && source[window_end] != '\n';

        let line = self.line_of(window_start);
        let mut text = String::with_capacity(line + window_end - window_start + 2);
        text.extend(std::iter::repeat_n('\n', line));
        if prefix {
            text.push('…');
        }
        text.extend(&source[window_start..window_end]);
        if suffix {
            text.push('…');
        }

        let prefix_len = line + usize::from(prefix);
        let source_len = window_end - window_start;
        let remap = |index: usize| {
            (index.saturating_sub(window_start) + prefix_len).min(prefix_len + source_len)
        };

        Some(LintWindow {
            // Bare identifier: ariadne appends `line:col` itself, and the caller
            // disambiguates repeats with a `#n` suffix.
            id: identifier.to_owned(),
            text,
            span: remap(start)..remap(end),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn short_lines_are_not_windowed() {
        let source = chars("This is an test.\nSecond line.\n");
        let lines = SourceLines::new(&source);

        assert!(
            lines
                .window_for_lint(&source, &Span::new(8, 10), "input.md")
                .is_none()
        );
    }

    #[test]
    fn long_lines_elsewhere_do_not_window_short_lints() {
        let source = chars(&format!("This is an test.\n{}\n", "x".repeat(500)));
        let lines = SourceLines::new(&source);

        assert!(
            lines
                .window_for_lint(&source, &Span::new(8, 10), "input.md")
                .is_none()
        );
    }

    #[test]
    fn long_lines_are_windowed_around_the_lint() {
        let mut text = "a".repeat(400);
        text.push_str(" an test ");
        text.push_str(&"b".repeat(400));
        text.push('\n');
        let source = chars(&text);
        let lines = SourceLines::new(&source);

        let window = lines
            .window_for_lint(&source, &Span::new(401, 408), "input.md")
            .expect("a lint on a long line should be windowed");

        let window_chars: Vec<char> = window.text.chars().collect();
        assert!(window_chars.len() <= MAX_LINE_LEN + 2);
        assert_eq!(window_chars.first(), Some(&'…'));
        assert_eq!(window_chars.last(), Some(&'…'));
        assert_eq!(
            window_chars[window.span.clone()].iter().collect::<String>(),
            "an test"
        );
        assert_eq!(window.id, "input.md");
    }

    #[test]
    fn windows_on_later_lines_are_padded_to_keep_line_numbers_absolute() {
        let mut text = "first line\n".to_owned();
        text.push_str(&"a".repeat(400));
        text.push_str(" an test ");
        text.push_str(&"b".repeat(400));
        let source = chars(&text);
        let lines = SourceLines::new(&source);
        let lint_start = 401 + 11;
        let lint_end = lint_start + "an test".len();

        let window = lines
            .window_for_lint(&source, &Span::new(lint_start, lint_end), "input.md")
            .expect("a lint on a long line should be windowed");

        assert_eq!(window.text.chars().take(2).collect::<String>(), "\n…");
        let window_chars: Vec<char> = window.text.chars().collect();
        let rendered: String = window_chars[window.span.clone()].iter().collect();
        assert_eq!(rendered, "an test");
        assert_eq!(
            window_chars[..window.span.start]
                .iter()
                .filter(|&&c| c == '\n')
                .count(),
            1
        );
    }

    #[test]
    fn spans_touching_a_long_line_are_windowed() {
        let source = chars(&format!("short\n{}\n", "x".repeat(300)));
        let lines = SourceLines::new(&source);

        let window = lines
            .window_for_lint(&source, &Span::new(0, 305), "input.md")
            .expect("a span reaching a long line should be windowed");
        assert_eq!(window.span, 0..MAX_LINE_LEN);
    }

    #[test]
    fn out_of_bounds_spans_are_clamped() {
        let source = chars("This is an test.\n");
        let lines = SourceLines::new(&source);

        assert!(
            lines
                .window_for_lint(&source, &Span::new(0, 10_000), "input.md")
                .is_none()
        );
    }

    #[test]
    fn multiline_spans_clamp_to_the_first_line() {
        let source = chars("first line\nsecond line\n");
        let lines = SourceLines::new(&source);

        assert_eq!(
            lines.clamp_to_line(&source, &Span::new(3, 15)),
            Span::new(3, 10)
        );
    }

    #[test]
    fn single_line_spans_are_unchanged() {
        let source = chars("first line\nsecond line\n");
        let lines = SourceLines::new(&source);

        assert_eq!(
            lines.clamp_to_line(&source, &Span::new(12, 18)),
            Span::new(12, 18)
        );
    }

    #[test]
    fn clamping_handles_out_of_bounds_spans() {
        let source = chars("first line\n");
        let lines = SourceLines::new(&source);

        assert_eq!(
            lines.clamp_to_line(&source, &Span::new(3, 10_000)),
            Span::new(3, 10)
        );
        assert_eq!(
            lines.clamp_to_line(&source, &Span::new(10_000, 20_000)),
            Span::new(11, 11)
        );
    }
}
