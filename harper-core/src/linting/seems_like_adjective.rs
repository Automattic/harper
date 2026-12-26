use crate::{
    Lint, Token, TokenKind, TokenStringExt,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
};

pub struct SeemsLikeAdjective {
    expr: SequenceExpr,
}

impl Default for SeemsLikeAdjective {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::word_set([
                "appear", "appears", "feel", "feels", "look", "looks", "seem", "seems", "smell",
                "smells", "sound", "sounds", "taste", "tastes",
            ])
            .t_ws()
            .t_aco("like")
            .t_ws()
            .then_kind_is_but_is_not(TokenKind::is_adjective, TokenKind::is_noun),
        }
    }
}

impl ExprLinter for SeemsLikeAdjective {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        _src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        // In "smells like fresh bread", the adjective starts a noun phrase, so `like` is needed.
        if starts_noun_phrase(ctx) {
            return None;
        }

        let span = toks[1..=2].span()?;

        Some(Lint {
            span,
            lint_kind: LintKind::Redundancy,
            suggestions: vec![Suggestion::Remove],
            message: "Verbs of perception should not be followed by 'like'.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Detects verbs of perception redundantly followed by `like` when used with an adjective."
    }
}

/// Whether the words after the matched adjective reach a noun, skipping any further adjectives.
///
/// Words must be separated by whitespace, or joined by a hyphen or slash as in "expensive-looking" or
/// "outdated/incorrect". Any other token, such as a comma, full stop, dash or ellipsis, ends the phrase.
fn starts_noun_phrase(ctx: Option<(&[Token], &[Token])>) -> bool {
    let Some((_, mut after)) = ctx else {
        return false;
    };

    while let [sep, word, rest @ ..] = after {
        let hyphenated = sep.kind.is_hyphen();
        if !(sep.kind.is_whitespace() || hyphenated || sep.kind.is_slash()) || !word.kind.is_word()
        {
            return false;
        }
        if word.kind.is_noun() {
            return true;
        }
        // The second half of a hyphenated modifier ("expensive-looking") need not be an adjective.
        if !hyphenated && !word.kind.is_adjective() {
            return false;
        }
        after = rest;
    }

    false
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    use super::SeemsLikeAdjective;

    #[test]
    fn appears() {
        assert_suggestion_result(
            "appears like awesome",
            SeemsLikeAdjective::default(),
            "appears awesome",
        );
    }

    #[test]
    fn feels() {
        assert_suggestion_result(
            "feels like lumpy",
            SeemsLikeAdjective::default(),
            "feels lumpy",
        );
    }

    #[test]
    fn looks() {
        assert_suggestion_result(
            "looks like handsome",
            SeemsLikeAdjective::default(),
            "looks handsome",
        );
    }

    #[test]
    fn seems() {
        assert_suggestion_result(
            "seems like shabby",
            SeemsLikeAdjective::default(),
            "seems shabby",
        );
    }

    #[test]
    fn sounds() {
        assert_suggestion_result(
            "sounds like loud",
            SeemsLikeAdjective::default(),
            "sounds loud",
        );
    }

    #[test]
    fn smells() {
        assert_suggestion_result(
            "smells like unpleasant",
            SeemsLikeAdjective::default(),
            "smells unpleasant",
        );
    }

    #[test]
    fn tastes() {
        assert_suggestion_result(
            "tastes like yucky",
            SeemsLikeAdjective::default(),
            "tastes yucky",
        );
    }

    #[test]
    fn dont_flag_adjective_before_noun_issue_5146() {
        assert_no_lints(
            "You look like immaculate death cosplaying as a CEO",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn dont_flag_adjective_before_noun() {
        assert_no_lints(
            "It looks like expensive leather.",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn dont_flag_adjectives_before_noun() {
        assert_no_lints(
            "It looks like expensive homemade furniture.",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn flags_adjective_before_non_noun() {
        assert_suggestion_result(
            "It sounds like loud to me.",
            SeemsLikeAdjective::default(),
            "It sounds loud to me.",
        );
    }

    #[test]
    fn dont_flag_hyphenated_modifier_before_noun() {
        assert_no_lints(
            "It looks like expensive-looking furniture.",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn dont_flag_slashed_adjectives_before_noun() {
        assert_no_lints(
            "It looks like outdated/incorrect information.",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn dont_flag_before_noun_that_is_also_a_verb() {
        assert_no_lints("It sounds like loud talk.", SeemsLikeAdjective::default());
    }

    #[test]
    fn dont_flag_adjective_that_is_also_a_verb_before_noun() {
        assert_no_lints(
            "It smells like clean laundry.",
            SeemsLikeAdjective::default(),
        );
    }

    #[test]
    fn flags_adjective_before_em_dash() {
        assert_suggestion_result(
            "It sounds like loud — really loud.",
            SeemsLikeAdjective::default(),
            "It sounds loud — really loud.",
        );
    }

    #[test]
    fn flags_adjective_before_ellipsis() {
        assert_suggestion_result(
            "It sounds like loud... maybe.",
            SeemsLikeAdjective::default(),
            "It sounds loud... maybe.",
        );
    }

    #[test]
    fn flags_adjective_before_semicolon() {
        assert_suggestion_result(
            "It sounds like loud; I can't tell.",
            SeemsLikeAdjective::default(),
            "It sounds loud; I can't tell.",
        );
    }

    #[test]
    fn flags_adjective_at_end_of_sentence_before_noun() {
        assert_suggestion_result(
            "It sounds like loud. Music plays.",
            SeemsLikeAdjective::default(),
            "It sounds loud. Music plays.",
        );
    }

    #[test]
    fn flags_adjective_before_spaced_hyphen() {
        assert_suggestion_result(
            "It sounds like loud - furniture moving, maybe.",
            SeemsLikeAdjective::default(),
            "It sounds loud - furniture moving, maybe.",
        );
    }

    #[test]
    fn flags_adjective_before_parenthesis() {
        assert_suggestion_result(
            "It sounds like loud (to me).",
            SeemsLikeAdjective::default(),
            "It sounds loud (to me).",
        );
    }
}
