use std::collections::BTreeMap;

use ariadne::{Cache, Color, Fmt, Label, Report, ReportKind, Source};
use hashbrown::HashMap;

use harper_core::linting::Lint;

use crate::{lint::rgb_for_lint_kind, lint_reporter::source_window::SourceLines};

/// Ariadne source cache for one input: the full source plus one bounded window per long-line
/// lint, keyed by the identifier printed in the snippet header.
struct ReportSources(HashMap<String, Source<String>>);

impl ReportSources {
    fn new() -> Self {
        Self(HashMap::new())
    }

    /// Registers `source` under `id`, which ariadne will print as `id:line:col`.
    fn insert(&mut self, id: String, text: String) {
        self.0.insert(id, Source::from(text));
    }

    /// Registers `source` under `id`, disambiguating if that identifier was already taken,
    /// and returns the identifier to use in the label.
    ///
    /// The suffix goes on the bare identifier, before ariadne appends the location, so a
    /// duplicate reads `file.md#2:12:1` rather than `file.md:12:1#2`.
    fn insert_unique(&mut self, id: String, text: String) -> String {
        let mut unique = id.clone();
        let mut n = 1;
        while self.0.contains_key(&unique) {
            n += 1;
            unique = format!("{id}#{n}");
        }
        self.insert(unique.clone(), text);
        unique
    }
}

impl Cache<String> for ReportSources {
    type Storage = String;

    fn fetch(&mut self, id: &String) -> Result<&Source<Self::Storage>, impl std::fmt::Debug> {
        self.0
            .get(id)
            .ok_or_else(|| format!("No source registered for '{id}'"))
    }

    fn display<'id>(&self, id: &'id String) -> Option<impl std::fmt::Display + 'id> {
        Some(id)
    }
}

pub fn print_ariadne_report(
    identifier: &str,
    source: &str,
    source_chars: &[char],
    named_lints: &BTreeMap<String, Vec<Lint>>,
) {
    let primary_color = Color::Magenta;
    let input_identifier = identifier.to_owned();
    let source_lines = SourceLines::new(source_chars);

    let mut report_builder = Report::build(ReportKind::Advice, (input_identifier.clone(), 0..0));
    let mut sources = ReportSources::new();
    sources.insert(input_identifier.clone(), source.to_owned());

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

            let span = source_lines.clamp_to_line(source_chars, &lint.span);
            let label = match source_lines.window_for_lint(source_chars, &span, &input_identifier) {
                Some(window) => {
                    let id = sources.insert_unique(window.id, window.text);
                    // Keep windowed snippets after the ones rendered from the full source.
                    Label::new((id, window.span))
                        .with_message(message)
                        .with_color(primary_color)
                        .with_order(1)
                }
                None => Label::new((input_identifier.clone(), span.start..span.end))
                    .with_message(message)
                    .with_color(primary_color),
            };
            report_builder = report_builder.with_label(label);
        }
    }

    let report = report_builder.finish();
    report.print(sources).ok();
}
