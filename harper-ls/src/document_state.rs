use crate::config::{CodeActionConfig, DiagnosticSeverity};
use crate::diagnostics::{
    hover_text, lint_to_code_actions, lints_to_diagnostics, rules_at_position,
};
use crate::pos_conv::range_to_span;
use harper_core::linting::{Lint, LintGroup, Linter};
use harper_core::spell::{MergedDictionary, MutableDictionary};
use harper_core::{Document, IgnoredLints, TokenKind, remove_overlaps_map};
use harper_core::{Lrc, Token};
use tower_lsp_server::lsp_types::{
    CodeActionOrCommand, Command, Diagnostic, Hover, HoverContents, MarkedString, MarkupContent,
    MarkupKind, NumberOrString, Position, Range, Uri,
};

pub struct DocumentState {
    pub document: Document,
    pub ident_dict: Lrc<MutableDictionary>,
    pub dict: Lrc<MergedDictionary>,
    pub linter: LintGroup,
    pub language_id: Option<String>,
    pub ignored_lints: IgnoredLints,
    pub uri: Uri,
    /// Range of each diagnostic last published for [`Self::document`] and the index of its rule
    /// in [`Self::published_rules`], read by hover. Cleared whenever the document changes.
    pub published: Vec<(Range, usize)>,
    /// Rule names of [`Self::published`], stored once per rule.
    pub published_rules: Vec<String>,
}

impl DocumentState {
    pub fn ignore_lint(&mut self, lint: &Lint) {
        self.ignored_lints.ignore_lint(lint, &self.document);
    }

    pub fn generate_diagnostics(&mut self, severity: DiagnosticSeverity) -> Vec<Diagnostic> {
        let temp = self.linter.config.clone();
        self.linter.config.fill_with_curated();

        let mut lints = self.linter.organized_lints(&self.document);

        self.linter.config = temp;

        for value in lints.values_mut() {
            self.ignored_lints.remove_ignored(value, &self.document);
        }

        remove_overlaps_map(&mut lints);

        let diagnostics = lints_to_diagnostics(
            self.document.get_full_content(),
            lints
                .iter()
                .map(|(origin_tag, lints)| (origin_tag.as_str(), lints.as_slice())),
            severity,
        );

        // Diagnostics arrive grouped by rule, so each rule name is copied once.
        self.clear_published();
        for diagnostic in &diagnostics {
            let Some(NumberOrString::String(rule)) = &diagnostic.code else {
                continue;
            };
            if self.published_rules.last() != Some(rule) {
                self.published_rules.push(rule.clone());
            }
            self.published
                .push((diagnostic.range, self.published_rules.len() - 1));
        }

        diagnostics
    }

    /// Forget the published diagnostics, because the document changed.
    pub fn clear_published(&mut self) {
        self.published.clear();
        self.published_rules.clear();
    }

    /// Hover describing the Harper rules under `position`, written as `kind`, or as a plain string
    /// when the client named no format.
    ///
    /// Reads the diagnostics last published for this document instead of linting again. Empty when
    /// no published Harper diagnostic covers `position`, so the editor can ask another server.
    pub fn generate_hover(&self, position: Position, kind: Option<MarkupKind>) -> Option<Hover> {
        let rules = rules_at_position(&self.published, &self.published_rules, position);

        let value = hover_text(
            rules
                .into_iter()
                .map(|rule| (rule, self.linter.rule_description(rule).unwrap_or(""))),
            kind.as_ref().unwrap_or(&MarkupKind::PlainText),
        )?;

        let contents = match kind {
            Some(kind) => HoverContents::Markup(MarkupContent { kind, value }),
            None => HoverContents::Scalar(MarkedString::String(value)),
        };

        Some(Hover {
            contents,
            range: None,
        })
    }

    /// Generate code actions results for a selected area.
    pub fn generate_code_actions(
        &mut self,
        range: Range,
        code_action_config: &CodeActionConfig,
    ) -> Vec<CodeActionOrCommand> {
        let temp = self.linter.config.clone();
        self.linter.config.fill_with_curated();

        let mut lints = self.linter.lint(&self.document);

        self.linter.config = temp;

        self.ignored_lints
            .remove_ignored(&mut lints, &self.document);

        lints.sort_by_key(|l| l.priority);

        let source_chars = self.document.get_full_content();

        // Find lints whole span overlaps with range
        let span = range_to_span(source_chars, range).with_len(1);

        let mut actions: Vec<CodeActionOrCommand> = lints
            .into_iter()
            .filter(|lint| lint.span.overlaps_with(span))
            .flat_map(|lint| {
                lint_to_code_actions(&lint, &self.uri, &self.document, code_action_config)
            })
            .collect();

        if let Some(Token {
            kind: TokenKind::Url,
            span,
            ..
        }) = self.document.get_token_at_char_index(span.start)
        {
            actions.push(CodeActionOrCommand::Command(Command::new(
                "Open URL".to_string(),
                "HarperOpen".to_string(),
                Some(vec![self.document.get_span_content_str(span).into()]),
            )))
        }

        actions
    }
}

impl Default for DocumentState {
    fn default() -> Self {
        Self {
            document: Default::default(),
            ident_dict: Default::default(),
            dict: Default::default(),
            linter: Default::default(),
            language_id: Default::default(),
            ignored_lints: Default::default(),
            uri: "https://example.net".parse().unwrap(),
            published: Vec::new(),
            published_rules: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use harper_core::linting::{Lint, LintGroup, Linter};
    use harper_core::{Document, Span};
    use tower_lsp_server::lsp_types::{HoverContents, MarkedString, MarkupKind, Position};

    use super::DocumentState;
    use crate::config::DiagnosticSeverity;

    struct FlagFirstThree;

    impl Linter for FlagFirstThree {
        fn lint(&mut self, _document: &Document) -> Vec<Lint> {
            vec![Lint {
                span: Span::new(0, 3),
                message: "flagged".to_owned(),
                ..Lint::default()
            }]
        }

        fn description(&self) -> &str {
            "Flags the first three characters."
        }
    }

    struct FlagSecondToFourth;

    impl Linter for FlagSecondToFourth {
        fn lint(&mut self, _document: &Document) -> Vec<Lint> {
            vec![Lint {
                span: Span::new(1, 4),
                message: "flagged".to_owned(),
                ..Lint::default()
            }]
        }

        fn description(&self) -> &str {
            "Flags the second to fourth characters."
        }
    }

    fn state_with_flag() -> DocumentState {
        let mut state = DocumentState {
            document: Document::new_plain_english_curated("bad word"),
            ..Default::default()
        };
        state.linter.add("FlagWord", FlagFirstThree);
        state.linter.config.set_rule_enabled("FlagWord", true);
        state
    }

    #[test]
    fn hover_includes_rule_name_and_description() {
        let mut state = state_with_flag();
        state.generate_diagnostics(DiagnosticSeverity::Hint);

        let hover = state
            .generate_hover(Position::new(0, 1), Some(MarkupKind::PlainText))
            .expect("lint under the cursor");

        let HoverContents::Markup(contents) = hover.contents else {
            panic!("hover should be markup");
        };

        assert_eq!(contents.kind, MarkupKind::PlainText);
        assert_eq!(
            contents.value,
            "FlagWord: Flags the first three characters."
        );
    }

    #[test]
    fn hover_is_a_plain_string_without_a_client_format() {
        let mut state = state_with_flag();
        state.generate_diagnostics(DiagnosticSeverity::Hint);

        let hover = state
            .generate_hover(Position::new(0, 1), None)
            .expect("lint under the cursor");

        assert_eq!(
            hover.contents,
            HoverContents::Scalar(MarkedString::String(
                "FlagWord: Flags the first three characters.".to_owned()
            ))
        );
    }

    #[test]
    fn hover_is_none_off_the_lint() {
        let mut state = state_with_flag();
        state.generate_diagnostics(DiagnosticSeverity::Hint);

        assert!(
            state
                .generate_hover(Position::new(0, 4), Some(MarkupKind::PlainText))
                .is_none()
        );
    }

    #[test]
    fn hover_uses_utf16_columns() {
        // U+1F600 is two UTF-16 code units, so the flagged "bad" spans columns 2 to 5.
        let mut state = state_with_flag();
        state.document = Document::new_plain_english_curated("\u{1F600}bad word");
        state.linter = LintGroup::empty();
        state.linter.add("FlagWord", FlagSecondToFourth);
        state.linter.config.set_rule_enabled("FlagWord", true);
        state.generate_diagnostics(DiagnosticSeverity::Hint);

        assert!(
            state
                .generate_hover(Position::new(0, 1), Some(MarkupKind::PlainText))
                .is_none()
        );
        assert!(
            state
                .generate_hover(Position::new(0, 2), Some(MarkupKind::PlainText))
                .is_some()
        );
        assert!(
            state
                .generate_hover(Position::new(0, 5), Some(MarkupKind::PlainText))
                .is_none()
        );
    }
}
