use crate::{
    CharStringExt, Lint, Token, TokenStringExt,
    expr::{Expr, SequenceExpr},
    irregular_nouns::IrregularNouns,
    linting::{
        ExprLinter, LintKind, Suggestion,
        expr_linter::{Chunk, followed_by_hyphen},
    },
    spell::Dictionary,
};

pub struct AnotherPlural<D: Dictionary + 'static> {
    expr: SequenceExpr,
    dict: D,
}

impl<D: Dictionary + 'static> AnotherPlural<D> {
    pub fn new(dict: D) -> Self {
        Self {
            expr: SequenceExpr::aco("another")
                .t_ws()
                .then(|t: &Token, s: &[char]| {
                    !t.get_ch(s).eq_any_ignore_ascii_case_str(&["things"])
                        && t.kind.is_plural_noun()
                        && !t.kind.is_singular_noun()
                }),
            dict,
        }
    }

    fn singular_form(&self, plural: &[char]) -> Option<Vec<char>> {
        if let Some(singular) = IrregularNouns::curated().get_singular_for_plural_chars(plural) {
            return Some(singular.chars().collect());
        }

        if plural.len() > 1 && plural.last().copied() == Some('s') {
            let candidate: Vec<char> = plural[..plural.len() - 1].to_vec();
            if self
                .dict
                .get_word_metadata(&candidate)
                .is_some_and(|m| m.is_singular_noun())
            {
                return Some(candidate);
            }
        }

        if plural.len() > 2 && plural.ends_with_ignore_ascii_case_chars(&['i', 'e', 's']) {
            let mut candidate: Vec<char> = plural[..plural.len() - 2].to_vec();
            candidate.push('y');
            if self
                .dict
                .get_word_metadata(&candidate)
                .is_some_and(|m| m.is_singular_noun())
            {
                return Some(candidate);
            }
        }

        None
    }
}

impl<D: Dictionary + 'static> ExprLinter for AnotherPlural<D> {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        if followed_by_hyphen(ctx) {
            return None;
        }

        let plural_tok = toks.iter().rev().find(|t| t.kind.is_word())?;
        let plural = plural_tok.get_ch(src);
        if plural.eq_any_ignore_ascii_case_str(&["things"]) {
            return None;
        }

        let span = toks.span()?;
        let mut other_phrase: Vec<char> = "other ".chars().collect();
        other_phrase.extend(plural);
        let mut suggestions = vec![Suggestion::replace_with_match_case(
            other_phrase,
            span.get_content(src),
        )];

        if let Some(singular) = self.singular_form(plural) {
            let mut another_singular: Vec<char> = "another ".chars().collect();
            another_singular.extend(&singular);
            suggestions.push(Suggestion::replace_with_match_case(
                another_singular,
                span.get_content(src),
            ));
        }

        Some(Lint {
            span,
            lint_kind: LintKind::Agreement,
            suggestions,
            message: "`another` is singular, but the following noun is plural.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Flags `another` used with a plural noun (for example, `another axes`)."
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        linting::tests::{assert_lint_count, assert_no_lints, assert_suggestion_result},
        spell::FstDictionary,
    };

    use super::AnotherPlural;

    fn linter() -> AnotherPlural<std::sync::Arc<FstDictionary>> {
        AnotherPlural::new(FstDictionary::curated())
    }

    #[test]
    fn flags_another_axes_issue_5038() {
        assert_suggestion_result(
            "We need another axes for the chart.",
            linter(),
            "We need other axes for the chart.",
        );
    }

    #[test]
    fn suggests_another_axis_for_another_axes() {
        assert_suggestion_result("Pick another axes.", linter(), "Pick another axis.");
    }

    #[test]
    fn flags_another_axes_mid_sentence() {
        assert_suggestion_result(
            "The presenter kept misusing another axes in the demo.",
            linter(),
            "The presenter kept misusing other axes in the demo.",
        );
    }

    #[test]
    fn leaves_another_things_to_weir_rule() {
        assert_lint_count("Another things to fix in the Mask editor", linter(), 0);
    }

    #[test]
    fn allows_another_axis() {
        assert_no_lints("We need another axis for the chart.", linter());
    }

    #[test]
    fn allows_other_axes() {
        assert_no_lints("We need other axes for the chart.", linter());
    }

    #[test]
    fn allows_another_person() {
        assert_no_lints("Invite another person to review.", linter());
    }

    #[test]
    fn flags_another_children() {
        assert_suggestion_result(
            "Another children joined the group.",
            linter(),
            "Other children joined the group.",
        );
    }

    #[test]
    fn flags_another_wolves() {
        assert_suggestion_result(
            "They saw another wolves nearby.",
            linter(),
            "They saw other wolves nearby.",
        );
    }

    #[test]
    fn allows_another_child() {
        assert_no_lints("Another child joined the group.", linter());
    }

    #[test]
    fn flags_another_databases() {
        assert_suggestion_result(
            "We migrated another databases last week.",
            linter(),
            "We migrated other databases last week.",
        );
    }

    #[test]
    fn flags_another_errors() {
        assert_suggestion_result(
            "There is another errors in the log.",
            linter(),
            "There is other errors in the log.",
        );
    }

    #[test]
    fn allows_hyphenated_plural_after_another() {
        assert_no_lints("Another state-of-the-art device arrived.", linter());
    }
}
