use crate::{
    CharStringExt, Lint, Token,
    expr::{Expr, SequenceExpr},
    linting::{
        ExprLinter, LintKind, Suggestion,
        expr_linter::{Chunk, preceded_by_word},
    },
};

pub struct OnlyJustAFew {
    expr: SequenceExpr,
}

impl Default for OnlyJustAFew {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::word_set(["only", "just"]).t_ws().t_aco("few"),
        }
    }
}

impl ExprLinter for OnlyJustAFew {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Corrects `only few` and `just few` to `only a few` and `just a few`."
    }

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        // `the only few`, `my only few` and `not only few` are grammatical.
        if preceded_by_word(ctx, |wt| {
            wt.span.get_content(src).eq_any_ignore_ascii_case_str(&[
                "the", "a", "an", "this", "that", "these", "those", "my", "your", "his", "her",
                "its", "our", "their", "not",
            ])
        }) {
            return None;
        }

        let few = toks.last()?.span;

        Some(Lint {
            span: few,
            lint_kind: LintKind::Grammar,
            suggestions: vec![Suggestion::replace_with_match_case_str(
                "a few",
                few.get_content(src),
            )],
            message: "After `only` or `just`, use `a few` to mean a small number.".to_owned(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::OnlyJustAFew;
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    #[test]
    fn fixes_only_few_at_sentence_start() {
        assert_suggestion_result(
            "Only few people know.",
            OnlyJustAFew::default(),
            "Only a few people know.",
        );
    }

    #[test]
    fn fixes_just_few_at_sentence_start() {
        assert_suggestion_result(
            "Just few days ago it worked.",
            OnlyJustAFew::default(),
            "Just a few days ago it worked.",
        );
    }

    #[test]
    fn fixes_issue_example() {
        assert_suggestion_result(
            "Tristan is suspicious of the timing, as only few others were trying this approach.",
            OnlyJustAFew::default(),
            "Tristan is suspicious of the timing, as only a few others were trying this approach.",
        );
    }

    #[test]
    fn fixes_just_few_minutes() {
        assert_suggestion_result(
            "She stayed just few minutes.",
            OnlyJustAFew::default(),
            "She stayed just a few minutes.",
        );
    }

    #[test]
    fn fixes_mid_sentence() {
        assert_suggestion_result(
            "It was only few people.",
            OnlyJustAFew::default(),
            "It was only a few people.",
        );
    }

    #[test]
    fn fixes_before_of() {
        assert_suggestion_result(
            "We have only few of these in stock.",
            OnlyJustAFew::default(),
            "We have only a few of these in stock.",
        );
    }

    #[test]
    fn keeps_all_caps() {
        assert_suggestion_result(
            "ONLY FEW of them survived.",
            OnlyJustAFew::default(),
            "ONLY A FEW of them survived.",
        );
    }

    #[test]
    fn fixes_after_comma() {
        assert_suggestion_result(
            "Yes, only few options remain.",
            OnlyJustAFew::default(),
            "Yes, only a few options remain.",
        );
    }

    #[test]
    fn allows_only_a_few() {
        assert_no_lints("Only a few people came.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_just_a_few() {
        assert_no_lints("She has just a few minutes.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_only_very_few() {
        assert_no_lints("Only very few people came.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_bare_few() {
        assert_no_lints("Few people came.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_the_only_few() {
        assert_no_lints("the only few people came.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_the_only_few_exceptions() {
        assert_no_lints(
            "These are the only few exceptions.",
            OnlyJustAFew::default(),
        );
    }

    #[test]
    fn allows_determiner_just_few() {
        assert_no_lints("a just few men", OnlyJustAFew::default());
    }

    #[test]
    fn allows_possessive_only_few() {
        assert_no_lints("My only few friends left.", OnlyJustAFew::default());
    }

    #[test]
    fn allows_not_only_few() {
        assert_no_lints(
            "They are not only few in number but strong.",
            OnlyJustAFew::default(),
        );
    }

    #[test]
    fn allows_only_fewer() {
        assert_no_lints("Only fewer people came.", OnlyJustAFew::default());
    }
}
