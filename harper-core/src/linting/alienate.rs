use crate::{
    Lint, Token, TokenStringExt,
    expr::Expr,
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
    patterns::WordSet,
};

pub struct Alienate {
    expr: WordSet,
}

impl Default for Alienate {
    fn default() -> Self {
        Self {
            expr: WordSet::new([
                "alienise",
                "alienised",
                "alienises",
                "alienising",
                "alienize",
                "alienized",
                "alienizes",
                "alienizing",
            ]),
        }
    }
}

impl ExprLinter for Alienate {
    type Unit = Chunk;

    fn match_to_lint(&self, toks: &[Token], src: &[char]) -> Option<Lint> {
        let corr = match toks.last()?.get_ch(src).last()? {
            'e' => "alienate",
            'd' => "alienated",
            's' => "alienates",
            'g' => "alienating",
            _ => return None,
        };

        let span = toks.span()?;

        Some(Lint {
            span,
            lint_kind: LintKind::WordChoice,
            suggestions: vec![Suggestion::replace_with_match_case_str(
                corr,
                span.get_content(src),
            )],
            message: "This word has a more standard, more common synonym.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Suggests changing `alienize`/`alienise` to the more standard `alienate`."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::assert_suggestion_result;

    use super::Alienate;

    #[test]
    fn alienized() {
        assert_suggestion_result(
            "That was pure insanity. No other operating/desktop manager alienized me THAT much.",
            Alienate::default(),
            "That was pure insanity. No other operating/desktop manager alienated me THAT much.",
        );
    }

    #[test]
    fn alienize() {
        assert_suggestion_result(
            "It's sad that you alienize your current userbase. Without notice, you guys broke many applications outside the US.",
            Alienate::default(),
            "It's sad that you alienate your current userbase. Without notice, you guys broke many applications outside the US.",
        );
    }

    #[test]
    fn alienizing() {
        assert_suggestion_result(
            "Deno is supposed to be a one-stop shop for all JavaScript needs this, alienizing people like this is not a good way to achieve that goal",
            Alienate::default(),
            "Deno is supposed to be a one-stop shop for all JavaScript needs this, alienating people like this is not a good way to achieve that goal",
        );
    }

    #[test]
    fn alienizes() {
        assert_suggestion_result(
            "... as if they are indicators of future psychotic behavior, it just alienizes us even more",
            Alienate::default(),
            "... as if they are indicators of future psychotic behavior, it just alienates us even more",
        );
    }

    #[test]
    fn alienise() {
        assert_suggestion_result(
            "I don't want to alienise half of the population because of some shitty prejudice",
            Alienate::default(),
            "I don't want to alienate half of the population because of some shitty prejudice",
        );
    }

    #[test]
    fn alienised() {
        assert_suggestion_result(
            "later was diagnosed with ADHD and was even more alienised because the teachers though I was goanna be a huge issue",
            Alienate::default(),
            "later was diagnosed with ADHD and was even more alienated because the teachers though I was goanna be a huge issue",
        );
    }

    #[test]
    fn alienising() {
        assert_suggestion_result(
            "In fact, she might actually be one of the most alienising, besides my family.",
            Alienate::default(),
            "In fact, she might actually be one of the most alienating, besides my family.",
        );
    }

    #[test]
    fn alienises() {
        assert_suggestion_result(
            "I think going Labour alienises the Tory sympathising voters.",
            Alienate::default(),
            "I think going Labour alienates the Tory sympathising voters.",
        );
    }
}
