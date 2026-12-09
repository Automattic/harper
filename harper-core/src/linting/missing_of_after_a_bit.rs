use crate::{
    Lint, Token, TokenKind, TokenStringExt,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
    patterns::Word,
};

pub struct MissingOfAfterABit {
    expr: SequenceExpr,
}

impl Default for MissingOfAfterABit {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::default()
                .then_any_of([
                    Box::new(SequenceExpr::default().then_verb()) as Box<dyn Expr>,
                    Box::new(Word::new("quite")),
                ])
                .t_ws()
                .then_word_seq(&["a", "bit"])
                .t_ws()
                .then_kind_is_but_is_not_except(
                    TokenKind::is_noun,
                    TokenKind::is_adjective,
                    &[
                        // words that are marginal nouns as well as some other POS
                        "where", // compound nouns follow:
                        "array", "bucket", "depth", "error", "field", "flag", "flip", "map",
                        "mask", "order", "pattern", "plane", "rate", "shift", "slice", "stream",
                        "string", "value", "vector", "width", "arrays", "buckets", "depths",
                        "errors", "fields", "flags", "flips", "maps", "masks", "orders",
                        "patterns", "planes", "rates", "shifts", "slices", "streams", "strings",
                        "values", "vectors", "widths",
                    ],
                ),
        }
    }
}

impl ExprLinter for MissingOfAfterABit {
    type Unit = Chunk;

    fn match_to_lint(&self, toks: &[Token], src: &[char]) -> Option<Lint> {
        let span = toks[2..=4].span()?;

        Some(Lint {
            span,
            lint_kind: LintKind::Miscellaneous,
            suggestions: vec![Suggestion::replace_with_match_case_str(
                "a bit of",
                span.get_content(src),
            )],
            message: "Are you missing an `of` here?".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Detects missing `of` after `a bit`."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    use super::MissingOfAfterABit;

    #[test]
    fn a_bit_performance() {
        assert_suggestion_result(
            "but this incurs quite a bit performance penalty since it allocates new buffers for every directory we read",
            MissingOfAfterABit::default(),
            "but this incurs quite a bit of performance penalty since it allocates new buffers for every directory we read",
        );
    }

    #[test]
    fn a_bit_randomness() {
        assert_suggestion_result(
            "MASH color node how just to add a bit randomness to texture?",
            MissingOfAfterABit::default(),
            "MASH color node how just to add a bit of randomness to texture?",
        );
    }

    #[test]
    fn dont_flag_where() {
        assert_no_lints(
            "They should have had a bit where they go too far into the future and everything's on fire",
            MissingOfAfterABit::default(),
        )
    }

    #[test]
    fn dont_flag_bit_error() {
        assert_no_lints(
            "What is the probability of a bit error occuring when reading/writing from/to the latest memory technologies",
            MissingOfAfterABit::default(),
        );
    }

    #[test]
    fn dont_flag_bit_depth() {
        assert_no_lints(
            "Audio CDs generally have a bit depth of 16-bit.",
            MissingOfAfterABit::default(),
        );
    }
}
