use std::collections::HashMap;

use harper_core::linting::{Lint, Suggestion};
use harper_core::{CharStringExt, Document};
use harper_stats::RecordKind;
use serde_json::Value;
use tower_lsp_server::lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, Command, Diagnostic, NumberOrString, TextEdit,
    Uri, WorkspaceEdit,
};

use crate::config::{CodeActionConfig, DiagnosticSeverity};
use crate::pos_conv::span_to_range;

pub fn lints_to_diagnostics<'a>(
    source: &[char],
    lints: impl IntoIterator<Item = (&'a str, &'a [Lint])>,
    severity: DiagnosticSeverity,
) -> Vec<Diagnostic> {
    lints
        .into_iter()
        .flat_map(|(origin_tag, lints)| {
            lints
                .iter()
                .map(|lint| lint_to_diagnostic(lint, source, origin_tag, severity))
        })
        .collect()
}

pub fn lint_to_code_actions<'a>(
    lint: &'a Lint,
    uri: &'a Uri,
    document: &Document,
    config: &CodeActionConfig,
) -> Vec<CodeActionOrCommand> {
    let mut results = Vec::new();
    let source = document.get_source();
    // One suggestion is unambiguous, so editors can apply it with auto-fix.
    // Several suggestions stay unpreferred so nothing is picked for the user.
    let is_preferred = (lint.suggestions.len() == 1).then_some(true);

    results.extend(
        lint.suggestions
            .iter()
            .flat_map(|suggestion| {
                let range = span_to_range(source, lint.span);

                let replace_string = match suggestion {
                    Suggestion::ReplaceWith(with) => with.iter().collect(),
                    Suggestion::Remove => "".to_string(),
                    Suggestion::InsertAfter(with) => {
                        format!("{}{}", lint.get_str(source), with.to_string())
                    }
                    Suggestion::RemovePrefix(n) => {
                        let orig = lint.get_str(source);
                        orig.chars().skip(*n).collect()
                    }
                    Suggestion::RemoveSuffix(n) => {
                        let orig = lint.get_str(source);
                        orig.chars().take(orig.chars().count() - *n).collect()
                    }
                };

                Some(CodeAction {
                    title: suggestion.to_string(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: None,
                    edit: Some(WorkspaceEdit {
                        changes: Some(HashMap::from([(
                            uri.clone(),
                            vec![TextEdit {
                                range,
                                new_text: replace_string,
                            }],
                        )])),
                        document_changes: None,
                        change_annotations: None,
                    }),
                    command: Some(Command {
                        title: "Record lint statistic".to_owned(),
                        command: "HarperRecordLint".to_owned(),
                        arguments: Some(vec![Value::String(
                            serde_json::to_string(&RecordKind::from_lint(lint, document)).unwrap(),
                        )]),
                    }),
                    is_preferred,
                    disabled: None,
                    data: None,
                })
            })
            .map(CodeActionOrCommand::CodeAction),
    );

    results.push(CodeActionOrCommand::Command(Command {
        title: "Ignore Harper error.".to_owned(),
        command: "HarperIgnoreLint".to_owned(),
        arguments: Some(vec![
            serde_json::Value::String(uri.to_string()),
            serde_json::to_value(lint).unwrap(),
        ]),
    }));

    if lint.lint_kind.is_spelling() {
        let orig = lint.get_str(source);
        let uri = uri.to_string();

        for (scope, command) in [
            ("user", "HarperAddToUserDict"),
            ("workspace", "HarperAddToWSDict"),
            ("file", "HarperAddToFileDict"),
        ] {
            let title = format!("Add \"{orig}\" to the {scope} dictionary.");
            results.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: title.clone(),
                kind: Some(CodeActionKind::QUICKFIX),
                command: Some(Command::new(
                    title,
                    command.to_string(),
                    Some(vec![orig.clone().into(), uri.clone().into()]),
                )),
                ..CodeAction::default()
            }));
        }
    }

    if config.force_stable {
        results.reverse();
    }

    results
}

fn lint_to_diagnostic(
    lint: &Lint,
    source: &[char],
    origin_tag: &str,
    severity: DiagnosticSeverity,
) -> Diagnostic {
    let range = span_to_range(source, lint.span);

    Diagnostic {
        range,
        severity: Some(severity.to_lsp()),
        code_description: None,
        source: Some("Harper".to_owned()),
        code: Some(NumberOrString::String(origin_tag.to_string())),
        message: lint.message.clone(),
        related_information: None,
        tags: None,
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use harper_core::linting::{Lint, LintKind, Suggestion};
    use harper_core::{Document, Span};
    use tower_lsp_server::lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Uri};

    use super::lint_to_code_actions;
    use crate::config::CodeActionConfig;

    fn replace(with: &str) -> Suggestion {
        Suggestion::ReplaceWith(with.chars().collect())
    }

    fn code_actions(
        suggestions: Vec<Suggestion>,
        lint_kind: LintKind,
        force_stable: bool,
    ) -> Vec<CodeActionOrCommand> {
        let source = "teh";
        let document = Document::new_plain_english_curated(source);
        let lint = Lint {
            span: Span::new(0, source.len()),
            lint_kind,
            suggestions,
            message: "Example.".to_owned(),
            ..Lint::default()
        };
        let uri = "file:///example.txt".parse().unwrap();

        lint_to_code_actions(&lint, &uri, &document, &CodeActionConfig { force_stable })
    }

    fn quick_fixes(actions: &[CodeActionOrCommand]) -> Vec<&CodeAction> {
        actions
            .iter()
            .filter_map(|action| match action {
                CodeActionOrCommand::CodeAction(action) => Some(action),
                CodeActionOrCommand::Command(_) => None,
            })
            .collect()
    }

    /// `None` for commands, which have no preferred flag.
    fn preferred_marks(actions: &[CodeActionOrCommand]) -> Vec<Option<bool>> {
        actions
            .iter()
            .map(|action| match action {
                CodeActionOrCommand::CodeAction(action) => action.is_preferred,
                CodeActionOrCommand::Command(_) => None,
            })
            .collect()
    }

    #[test]
    fn one_suggestion_lint_is_preferred() {
        let actions = code_actions(vec![replace("the")], LintKind::Grammar, false);
        let fixes = quick_fixes(&actions);

        assert_eq!(fixes.len(), 1);
        let fix = serde_json::to_value(fixes[0]).unwrap();
        assert_eq!(fix["isPreferred"], true);
        assert_eq!(fixes[0].kind, Some(CodeActionKind::QUICKFIX));
        assert!(fixes[0].edit.is_some());
    }

    #[test]
    fn two_suggestion_lint_has_no_preferred_fix() {
        let actions = code_actions(
            vec![replace("the"), replace("tea")],
            LintKind::Grammar,
            false,
        );
        let fixes = quick_fixes(&actions);

        assert_eq!(fixes.len(), 2);
        assert!(fixes.iter().all(|action| action.is_preferred.is_none()));
    }

    #[test]
    fn ignore_and_dictionary_commands_are_not_preferred() {
        let actions = code_actions(vec![replace("the")], LintKind::Spelling, false);

        let ignore = actions.iter().find(|action| {
            matches!(
                action,
                CodeActionOrCommand::Command(command)
                    if command.title == "Ignore Harper error."
                        && command.command == "HarperIgnoreLint"
            )
        });
        assert!(ignore.is_some());

        let dictionary_actions: Vec<&CodeAction> = quick_fixes(&actions)
            .into_iter()
            .filter(|action| {
                action
                    .command
                    .as_ref()
                    .is_some_and(|command| command.command.starts_with("HarperAddTo"))
            })
            .collect();
        assert_eq!(dictionary_actions.len(), 3);
        assert!(
            dictionary_actions
                .iter()
                .all(|action| action.is_preferred.is_none())
        );

        // The only preferred entry is the suggestion's quick fix.
        let preferred = quick_fixes(&actions)
            .into_iter()
            .filter(|action| action.is_preferred == Some(true))
            .count();
        assert_eq!(preferred, 1);
    }

    #[test]
    fn spelling_lint_without_suggestions_omits_preference_in_lsp_response() {
        let actions = code_actions(vec![], LintKind::Spelling, false);
        let response = serde_json::to_value(actions).unwrap();
        let actions = response.as_array().unwrap();

        assert_eq!(actions.len(), 4);
        assert!(
            actions
                .iter()
                .all(|action| action.get("isPreferred").is_none())
        );
    }

    #[test]
    fn preferred_flag_survives_force_stable() {
        let suggestions = vec![replace("the")];
        let normal = code_actions(suggestions.clone(), LintKind::Grammar, false);
        let stable = code_actions(suggestions, LintKind::Grammar, true);

        assert_eq!(preferred_marks(&normal), vec![Some(true), None]);
        // `force_stable` reverses action order. The preferred flag moves with the fix.
        assert_eq!(preferred_marks(&stable), vec![None, Some(true)]);
    }

    #[test]
    fn spelling_lint_offers_all_dictionary_quick_fixes() {
        let word = "mispelt";
        let document = Document::new_markdown_default_curated(word);
        let uri: Uri = "file:///example.md".parse().unwrap();
        let lint = Lint {
            span: Span::new(0, word.len()),
            lint_kind: LintKind::Spelling,
            ..Lint::default()
        };

        let actions = lint_to_code_actions(&lint, &uri, &document, &CodeActionConfig::default());
        let quick_fixes: Vec<_> = actions
            .into_iter()
            .filter_map(|action| match action {
                CodeActionOrCommand::CodeAction(action)
                    if action.kind == Some(CodeActionKind::QUICKFIX) =>
                {
                    action.command.map(|command| command.command)
                }
                _ => None,
            })
            .collect();

        assert_eq!(
            quick_fixes,
            [
                "HarperAddToUserDict",
                "HarperAddToWSDict",
                "HarperAddToFileDict"
            ]
        );
    }
}
