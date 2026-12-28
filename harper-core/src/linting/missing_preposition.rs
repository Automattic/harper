use harper_brill::UPOS;

use crate::expr::AnchorStart;
use crate::expr::Expr;
use crate::expr::OwnedExprExt;
use crate::expr::SequenceExpr;
use crate::patterns::AnyPattern;
use crate::patterns::UPOSSet;
use crate::{CharStringExt, Token, TokenStringExt};

use super::{ExprLinter, Lint, LintKind};
use crate::linting::expr_linter::{Chunk, find_the_only_token_matching};

pub struct MissingPreposition {
    expr: SequenceExpr,
}

impl Default for MissingPreposition {
    fn default() -> Self {
        let expr = SequenceExpr::with(
            AnchorStart.or_longest(
                SequenceExpr::default()
                    .then_non_quantifier_determiner()
                    .t_ws(),
            ),
        )
        .then(UPOSSet::new(&[UPOS::NOUN, UPOS::PRON, UPOS::PROPN]))
        .t_ws()
        .then(UPOSSet::new(&[UPOS::AUX]))
        .t_ws()
        .then(UPOSSet::new(&[UPOS::ADJ]))
        .t_ws()
        .then(UPOSSet::new(&[UPOS::NOUN, UPOS::PRON, UPOS::PROPN]))
        .then_optional(AnyPattern)
        .then_optional(AnyPattern);

        Self { expr }
    }
}

impl ExprLinter for MissingPreposition {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn match_to_lint(&self, matched_tokens: &[Token], source: &[char]) -> Option<Lint> {
        if matched_tokens.last()?.kind.is_upos(UPOS::ADP) {
            return None;
        }

        // A form of "have" before an adjective and a noun is usually the main
        // verb of possession ("it has new formats"), which needs no preposition.
        let aux =
            find_the_only_token_matching(matched_tokens, source, |t, _| t.kind.is_upos(UPOS::AUX))?;
        if aux
            .get_ch(source)
            .eq_any_ignore_ascii_case_str(&["has", "have", "had", "having"])
        {
            return None;
        }

        // Negated auxiliary "do" is followed by a bare verb, not an adjective, so a
        // word like "own" in "Heaven doesn't own me" is a mistagged verb. Only the
        // negated forms skip: in "We do good others" the "do" is the main verb and
        // "good others" still needs a preposition.
        if aux
            .get_ch(source)
            .normalized()
            .eq_any_ignore_ascii_case_str(&[
                "don't", "doesn't", "didn't", "dont", "doesnt", "didnt",
            ])
        {
            return None;
        }

        Some({
            Lint {
                span: matched_tokens[2..4].span()?,
                lint_kind: LintKind::Miscellaneous,
                suggestions: vec![],
                message: "You may be missing a preposition here.".to_owned(),
                priority: 31,
            }
        })
    }

    fn description(&self) -> &'static str {
        "Locates potentially missing prepositions."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_lint_count, assert_no_lints};

    use super::MissingPreposition;

    #[test]
    fn fixes_issue_1513() {
        assert_lint_count(
            "The city is famous its beaches.",
            MissingPreposition::default(),
            1,
        );
        assert_lint_count(
            "The students are interested learning.",
            MissingPreposition::default(),
            1,
        );
    }

    #[test]
    fn allows_corrected_issue_1513() {
        assert_no_lints(
            "The city is famous for its beaches.",
            MissingPreposition::default(),
        );
        assert_no_lints(
            "The students are interested in learning.",
            MissingPreposition::default(),
        );
    }

    #[test]
    fn no_lint_without_adj_noun_sequence() {
        assert_lint_count("She is happy.", MissingPreposition::default(), 0);
    }

    #[test]
    fn no_lint_with_preposition_present() {
        assert_lint_count("They are fond of music.", MissingPreposition::default(), 0);
        assert_lint_count(
            "Students are interested in history.",
            MissingPreposition::default(),
            0,
        );
    }

    #[test]
    fn flag_adj_pron_pair() {
        assert_lint_count("He was angry him.", MissingPreposition::default(), 1);
    }

    #[test]
    fn no_lint_empty() {
        assert_lint_count("", MissingPreposition::default(), 0);
    }

    #[test]
    fn allows_tired_herself() {
        assert_no_lints(
            "She had tired herself out with trying.",
            MissingPreposition::default(),
        );
    }

    #[test]
    fn allows_terrible_stuff() {
        assert_no_lints(
            "Either it was terrible stuff or the whiskey distorted things.",
            MissingPreposition::default(),
        );
    }

    #[test]
    fn allows_issue_1585() {
        assert_no_lints(
            "Each agent has specific tools and tasks orchestrated through a crew workflow.",
            MissingPreposition::default(),
        );
    }

    #[test]
    fn allows_has_as_main_verb_issue_4581() {
        assert_no_lints(
            "The A18 Pro user space is very different from the M1/M2; it has new descriptor formats, a new layout.",
            MissingPreposition::default(),
        );
    }

    #[test]
    fn allows_other_forms_of_have_as_main_verb() {
        assert_no_lints(
            "The old house had large windows.",
            MissingPreposition::default(),
        );
        assert_no_lints("Our cats have green eyes.", MissingPreposition::default());
    }

    #[test]
    fn allows_negated_do_with_main_verb_issue_5122() {
        assert_no_lints(
            "\u{201c}I slapped him and walked out. Heaven doesn\u{2019}t own me.\u{201d}",
            MissingPreposition::default(),
        );
        assert_no_lints("Heaven doesn't own me.", MissingPreposition::default());
        assert_no_lints("Heaven does not own me.", MissingPreposition::default());
        assert_no_lints("The bank didn't own it.", MissingPreposition::default());
    }

    #[test]
    fn flags_do_as_main_verb_before_adjective_noun() {
        assert_lint_count("We do good others.", MissingPreposition::default(), 1);
    }
}
