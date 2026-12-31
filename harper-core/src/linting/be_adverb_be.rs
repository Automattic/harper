use crate::{
    Lint, Token, TokenStringExt,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
};

pub struct BeAdverbBe {
    expr: SequenceExpr,
}

impl Default for BeAdverbBe {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::aco("be")
                .t_ws()
                .then_adverb()
                .t_ws()
                .t_aco("be"),
        }
    }
}

impl ExprLinter for BeAdverbBe {
    type Unit = Chunk;

    fn match_to_lint(&self, matched_tokens: &[Token], _source: &[char]) -> Option<Lint> {
        Some(Lint {
            span: matched_tokens.get(0..=1)?.span()?,
            lint_kind: LintKind::Redundancy,
            suggestions: vec![Suggestion::Remove],
            message: "These `be` words are redundant. Remove one.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Detects redundant `be` on both sides of an adverb."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::assert_suggestion_result;

    use super::BeAdverbBe;

    #[test]
    fn be_actually_be() {
        assert_suggestion_result(
            "Several LLM-generated proofs already turned out to be actually be exploits of Lean and not real proofs.",
            BeAdverbBe::default(),
            "Several LLM-generated proofs already turned out to actually be exploits of Lean and not real proofs.",
        );
    }

    #[test]
    fn be_there_be() {
        assert_suggestion_result(
            "Here in this code shouldn't be there be two times harishshima printed?",
            BeAdverbBe::default(),
            "Here in this code shouldn't there be two times harishshima printed?",
        );
    }

    #[test]
    fn be_not_be() {
        assert_suggestion_result(
            "I would say that's a good thing for youngsters to be not be exposed to such \"seniors\".",
            BeAdverbBe::default(),
            "I would say that's a good thing for youngsters to not be exposed to such \"seniors\".",
        );
    }

    #[test]
    fn be_always_be() {
        assert_suggestion_result(
            "Section 6.1.1.x \"Configure systemd-journald service\" should be always be applied",
            BeAdverbBe::default(),
            "Section 6.1.1.x \"Configure systemd-journald service\" should always be applied",
        );
    }
}
