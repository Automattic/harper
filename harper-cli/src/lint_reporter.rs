use std::{borrow::Cow, collections::BTreeMap, ops::Range};

use ariadne::{Cache, Color, Fmt, Label, Report, ReportKind, Source};
use hashbrown::HashMap;

use harper_core::{
    Span,
    linting::{Lint, LintKind},
};

use crate::{
    input::InputTrait,
    lint::{FullInputInfo, ReportStyle, print_formatted_items, rgb_for_lint_kind},
};

pub fn single_input_report(
    // Properties of the current input
    input_info: &FullInputInfo,
    // Linting results of this input
    named_lints: &BTreeMap<String, Vec<Lint>>,
    lint_count: (usize, usize),
    lint_kinds: &HashMap<LintKind, usize>,
    lint_rules: &HashMap<String, usize>,
    // Reporting parameters
    report_info: (&ReportStyle, bool),
) {
    let (report_mode, quiet) = report_info;

    // JSON mode: all output is handled by the caller after collecting results
    if matches!(report_mode, ReportStyle::Json) {
        return;
    }

    // Inputs may be linted in parallel, so hold the stdout lock while this input's report is
    // printed to keep it from interleaving with reports from other threads.
    // The lock is reentrant, so the `println!`s below can still take it.
    let _stdout_lock = std::io::stdout().lock();

    let FullInputInfo { input, doc, source } = input_info;
    let (lint_count_before, lint_count_after) = lint_count;

    // Compact mode: one line per lint, GCC/grep-style
    if matches!(report_mode, ReportStyle::Compact) {
        let source_chars = doc.get_source();
        for (rule_name, lints) in named_lints {
            for lint in lints {
                let (line, col) = char_index_to_line_col(source_chars, lint.span.start);
                println!(
                    "{}:{}:{}: {}::{}: {}",
                    input.plain_path(),
                    line,
                    col,
                    lint.lint_kind,
                    rule_name,
                    lint.message
                );
            }
        }
        return;
    }

    // Report the number of lints no matter what report mode we are in
    if lint_count_before == 0 {
        if !quiet {
            println!("{}: No lints found", input.format_path());
        }
    } else {
        println!(
            "{}: {}",
            input.format_path(),
            match (lint_count_before, lint_count_after) {
                (before, after) if before != after =>
                    format!("{before} lints before overlap removal, {after} after"),
                (before, _) => format!("{before} lints"),
            }
        );
    }

    // If we are in Ariadne mode, print the report
    if matches!(report_mode, ReportStyle::FullAriadne) && lint_count_after != 0 {
        let primary_color = Color::Magenta;

        let input_identifier = input.input.get_identifier().to_string();
        let source_chars = doc.get_source();
        let source_lines = SourceLines::new(source_chars);

        let mut report_builder =
            Report::build(ReportKind::Advice, (input_identifier.clone(), 0..0));
        let mut sources = ReportSources::new();
        sources.insert(
            input_identifier.clone(),
            Source::from(Cow::Borrowed(source.as_ref())),
        );

        for (rule_name, lints) in named_lints {
            for lint in lints {
                let (r, g, b) = rgb_for_lint_kind(Some(&lint.lint_kind));
                let message = format!(
                    "{} {}: {}",
                    format_args!("[{}::{}]", lint.lint_kind, rule_name)
                        .fg(ariadne::Color::Rgb(r, g, b)),
                    format_args!("(pri {})", lint.priority).fg(ariadne::Color::Rgb(
                        (r as f32 * 0.66) as u8,
                        (g as f32 * 0.66) as u8,
                        (b as f32 * 0.66) as u8
                    )),
                    lint.message
                );

                let label =
                    match source_lines.window_for_lint(source_chars, &lint.span, &input_identifier)
                    {
                        Some(window) => {
                            let id = sources
                                .insert_unique(window.id, Source::from(Cow::Owned(window.text)));
                            // Keep windowed snippets after the ones rendered from the full source.
                            Label::new((id, window.span))
                                .with_message(message)
                                .with_color(primary_color)
                                .with_order(1)
                        }
                        None => {
                            Label::new((input_identifier.clone(), lint.span.start..lint.span.end))
                                .with_message(message)
                                .with_color(primary_color)
                        }
                    };
                report_builder = report_builder.with_label(label);
            }
        }

        let report = report_builder.finish();
        report.print(sources).ok();
    }

    // Print the more detailed counts for the lint kinds and then for the rules
    if !lint_kinds.is_empty() {
        let mut lint_kinds_vec: Vec<_> = lint_kinds.iter().collect();
        lint_kinds_vec.sort_by_key(|(lk, count)| (std::cmp::Reverse(**count), lk.to_string()));

        let lk_vec: Vec<(Option<String>, String)> = lint_kinds_vec
            .into_iter()
            .map(|(lk, c)| {
                let (r, g, b) = rgb_for_lint_kind(Some(lk));
                (
                    Some(format!("\x1b[38;2;{r};{g};{b}m")),
                    format!("[{lk}: {c}]"),
                )
            })
            .collect();

        println!("lint kinds:");
        print_formatted_items(lk_vec, input.color);
    }

    if !lint_rules.is_empty() {
        let mut rules_vec: Vec<_> = lint_rules.iter().collect();
        rules_vec.sort_by_key(|(rn, count)| (std::cmp::Reverse(**count), rn.to_string()));

        let r_vec: Vec<(Option<String>, String)> = rules_vec
            .into_iter()
            .map(|(rn, c)| (None, format!("<{rn}: {c}>")))
            .collect();

        println!("rules:");
        print_formatted_items(r_vec, input.color);
    }
}

/// Convert a character index into a 1-based (line, column) pair.
pub fn char_index_to_line_col(source: &[char], index: usize) -> (usize, usize) {
    let before = &source[..index.min(source.len())];
    let line = before.iter().filter(|&&c| c == '\n').count() + 1;
    let col = before.iter().rev().take_while(|&&c| c != '\n').count() + 1;
    (line, col)
}

/// Ariadne prints a source line in full and does not wrap it, so lines longer than this are
/// rendered as a bounded window around the lint instead.
const MAX_LINE_LEN: usize = 150;

/// A bounded slice of a document's source that ariadne can render without wrapping.
struct LintWindow {
    /// Source identifier, carrying the lint's real `file:line:col` location.
    id: String,
    /// The slice text, with `…` marking truncated edges.
    text: String,
    /// The lint span, remapped into `text`.
    span: Range<usize>,
}

/// Ariadne source cache for one input: the full source plus one bounded window per long-line
/// lint, keyed by the identifier printed in the snippet header.
struct ReportSources<'a>(HashMap<String, Source<Cow<'a, str>>>);

impl<'a> ReportSources<'a> {
    fn new() -> Self {
        Self(HashMap::new())
    }

    fn insert(&mut self, id: String, source: Source<Cow<'a, str>>) {
        self.0.insert(id, source);
    }

    /// Registers `source` under `id`, disambiguating if that identifier was already taken,
    /// and returns the identifier to use in the label.
    fn insert_unique(&mut self, id: String, source: Source<Cow<'a, str>>) -> String {
        let mut unique = id.clone();
        let mut n = 1;
        while self.0.contains_key(&unique) {
            n += 1;
            unique = format!("{id}#{n}");
        }
        self.0.insert(unique.clone(), source);
        unique
    }
}

impl<'src> Cache<String> for ReportSources<'src> {
    type Storage = Cow<'src, str>;

    fn fetch(&mut self, id: &String) -> Result<&Source<Self::Storage>, impl std::fmt::Debug> {
        self.0
            .get(id)
            .ok_or_else(|| format!("No source registered for '{id}'"))
    }

    fn display<'id>(&self, id: &'id String) -> Option<impl std::fmt::Display + 'id> {
        Some(id)
    }
}

/// Physical (`\n`-delimited) line index over a document's source.
struct SourceLines {
    starts: Vec<usize>,
    len: usize,
}

impl SourceLines {
    fn new(source: &[char]) -> Self {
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

    /// Returns `None` if every line touched by `span` is short enough for ariadne to print in
    /// full. Otherwise, returns a bounded window of the source around `span`, with the span
    /// remapped into it and truncated edges marked with `…`.
    fn window_for_lint(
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

        let mut text = String::with_capacity(window_end - window_start + 2);
        if prefix {
            text.push('…');
        }
        text.extend(&source[window_start..window_end]);
        if suffix {
            text.push('…');
        }

        let prefix_len = usize::from(prefix);
        let source_len = window_end - window_start;
        let remap = |index: usize| {
            (index.saturating_sub(window_start) + prefix_len).min(prefix_len + source_len)
        };

        let line = self.line_of(start);
        let col = start - self.line_range(line).start;
        Some(LintWindow {
            id: format!("{identifier}:{}:{}", line + 1, col + 1),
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
        assert_eq!(window.id, "input.md:1:402");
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
}
