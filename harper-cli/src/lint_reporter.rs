use std::collections::BTreeMap;

use hashbrown::HashMap;

use harper_core::linting::{Lint, LintKind};

use crate::{
    input::InputTrait,
    lint::{FullInputInfo, ReportStyle, print_formatted_items, rgb_for_lint_kind},
};

mod ariadne_report;
mod source_window;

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
        let input_identifier = input.input.get_identifier();
        ariadne_report::print_ariadne_report(
            input_identifier.as_ref(),
            source,
            doc.get_source(),
            named_lints,
        );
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
