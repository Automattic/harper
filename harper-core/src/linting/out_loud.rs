use crate::{
    Lint, Token,
    expr::{Expr, SequenceExpr},
    linting::{
        ExprLinter, LintKind, Suggestion,
        debug::format_lint_match,
        expr_linter::{Chunk, followed_by_word},
    },
};

pub struct OutLoud {
    expr: SequenceExpr,
}

impl Default for OutLoud {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::default()
                .then_word_except(&[
                    // Can make legit phrasal verbs in combination with "out" that can precede "loud".
                    "balance", "bring", "carry", "evening", "lay", "pull", "put", "share", "spread",
                    "take",
                ])
                .t_ws()
                .then_word_seq(&["out", "load"]),
        }
    }
}

impl ExprLinter for OutLoud {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        eprintln!("🚨 {}", format_lint_match(toks, ctx, src));
        if followed_by_word(ctx, |t| t.kind.is_noun()) {
            return None;
        }

        let span = toks.last()?.span;

        Some(Lint {
            span,
            lint_kind: LintKind::Typo,
            suggestions: vec![Suggestion::replace_with_match_case_str(
                "loud",
                span.get_content(src),
            )],
            message: "Did you mean `out loud`?".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Corrects `out load` to `out loud`."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    use super::OutLoud;

    #[test]
    fn fix_declare_it() {
        assert_suggestion_result(
            "To be clear, that's not a problem. I just wanted to declare it out load.",
            OutLoud::default(),
            "To be clear, that's not a problem. I just wanted to declare it out loud.",
        );
    }

    #[test]
    fn fix_speaking_thoughts() {
        assert_suggestion_result(
            "we have been mocked for speaking our thoughts out load",
            OutLoud::default(),
            "we have been mocked for speaking our thoughts out loud",
        );
    }

    #[test]
    fn fix_speaking_it() {
        assert_suggestion_result(
            "But I'm talk about speaking it out load.",
            OutLoud::default(),
            "But I'm talk about speaking it out loud.",
        );
    }

    #[test]
    fn fix_is_read_out() {
        assert_suggestion_result(
            "Anything I've written is read out load, and it's astonishing how many unclear sentences",
            OutLoud::default(),
            "Anything I've written is read out loud, and it's astonishing how many unclear sentences",
        );
    }

    #[test]
    fn fix_to_read_out() {
        assert_suggestion_result(
            "try to make the sentences conversational, ie. easy to read out load",
            OutLoud::default(),
            "try to make the sentences conversational, ie. easy to read out loud",
        );
    }

    #[test]
    fn dont_flag_balance_out() {
        assert_no_lints(
            "we are \"adding more of the same\" to a resource to balance out load across multiple processors",
            OutLoud::default(),
        );
    }

    #[test]
    fn dont_flag_load_testing() {
        assert_no_lints(
            "hit the wakama clients to leshan server with out load testing tools in python language",
            OutLoud::default(),
        );
    }
}
