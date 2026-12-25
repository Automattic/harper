use crate::{
    CharStringExt, Lint, Token, TokenKind, TokenStringExt,
    expr::{Expr, SequenceExpr, SpelledNumberExpr},
    linting::{
        ExprLinter, LintKind, Suggestion,
        expr_linter::{Chunk, find_the_only_token_index_matching},
    },
};

/// Head nouns that form a fixed compound with `straight`, such as a "straight flush" in poker.
/// In these, `straight` isn't about a streak, so `in a row` isn't redundant.
const COMPOUNDS: &[&str] = &[
    "arrow", "arrows", "cut", "cuts", "edge", "edges", "flush", "flushes", "jacket", "jackets",
    "line", "lines", "razor", "razors", "ticket", "tickets", "track", "tracks",
];

/// Words that can't be part of the noun phrase between `straight` and `in a row`.
/// `in` would run into `in a row` itself and the conjunctions join two separate requirements.
const NOT_IN_NOUN_PHRASE: &[&str] = &["in", "and", "or", "nor", "but", "vs"];

/// Token kinds that can be part of the noun phrase being counted.
const NP_WORD_KINDS: &[fn(&TokenKind) -> bool] = &[
    TokenKind::is_np_member,
    TokenKind::is_noun,
    TokenKind::is_adjective,
    TokenKind::is_oov,
];

pub struct StraightInARow {
    expr: SequenceExpr,
}

impl Default for StraightInARow {
    fn default() -> Self {
        let ordinal_words = SequenceExpr::word_set([
            "first",
            "second",
            "third",
            "fourth",
            "fifth",
            "sixth",
            "seventh",
            "eighth",
            "ninth",
            "tenth",
            "eleventh",
            "twelfth",
            "thirteenth",
            "fourteenth",
            "fifteenth",
            "sixteenth",
            "seventeenth",
            "eighteenth",
            "nineteenth",
            "twentieth",
            "thirtieth",
            "fortieth",
            "fiftieth",
            "sixtieth",
            "seventieth",
            "eightieth",
            "ninetieth",
            "hundredth",
            "thousandth",
            "millionth",
            "billionth",
            "nth",
            "umpteenth",
        ]);

        // Streak counts: "12", "3rd", "twenty-one", "fifth", "several", "a few"...
        let count = SequenceExpr::longest_of([
            Box::new(SequenceExpr::default().then_number()) as Box<dyn Expr>,
            Box::new(SpelledNumberExpr),
            Box::new(ordinal_words),
            Box::new(SequenceExpr::word_set([
                "few", "many", "multiple", "several",
            ])),
        ]);

        // A word that can be part of the noun phrase being counted: "wins", "3s",
        // "conference shutout", "big wins"...
        let np_word =
            || SequenceExpr::default().then_kind_any_except(NP_WORD_KINDS, NOT_IN_NOUN_PHRASE);

        // The noun phrase is optional: "lost 16 straight in a row".
        let noun_phrase =
            np_word().then_zero_or_more(SequenceExpr::default().t_ws().then(np_word()));

        Self {
            expr: SequenceExpr::with(count)
                .t_ws()
                .t_aco("straight")
                .then_optional(SequenceExpr::whitespace().then(noun_phrase))
                .t_ws()
                .then_word_seq(&["in", "a", "row"]),
        }
    }
}

impl ExprLinter for StraightInARow {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn match_to_lint(&self, toks: &[Token], src: &[char]) -> Option<Lint> {
        // The count can be more than one token ("twenty one"), so find `straight` by its text.
        let straight_idx =
            find_the_only_token_index_matching(toks, src, |t, s| t.get_ch(s).eq_str("straight"))?;

        // Every match ends with the five tokens of `in a row`: in, ws, a, ws, row.
        let in_a_row_idx = toks.len() - 5;

        // Without a noun phrase the match is `straight`, ws, `in a row`, so the first word
        // of the noun phrase, if there is one, sits two tokens after `straight`.
        let noun_phrase_start = straight_idx + 2;
        if noun_phrase_start < in_a_row_idx
            && toks[noun_phrase_start]
                .get_ch(src)
                .eq_any_ignore_ascii_case_str(COMPOUNDS)
        {
            return None;
        }

        let span = toks[straight_idx..].span()?;

        // Drop `straight` and the whitespace after it.
        let without_straight = toks[straight_idx + 2..].span()?.get_content(src).to_vec();
        // Drop the whitespace before `in a row` and `in a row` itself.
        let without_in_a_row = toks[straight_idx..in_a_row_idx - 1]
            .span()?
            .get_content(src)
            .to_vec();

        Some(Lint {
            span,
            lint_kind: LintKind::Redundancy,
            suggestions: vec![
                Suggestion::ReplaceWith(without_straight),
                Suggestion::ReplaceWith(without_in_a_row),
            ],
            message: "`Straight` and `in a row` both mean consecutive. Use only one of them."
                .to_owned(),
            ..Default::default()
        })
    }

    fn description(&self) -> &str {
        "Flags streaks described with both `straight` and `in a row`, as in `five straight wins in a row`."
    }
}

#[cfg(test)]
mod tests {
    use super::StraightInARow;
    use crate::linting::tests::{assert_good_and_bad_suggestions, assert_no_lints};

    // True positives from the issue

    #[test]
    fn cardinal_plural_noun() {
        assert_good_and_bad_suggestions(
            "Lost 12 straight bets in a row.",
            StraightInARow::default(),
            &["Lost 12 bets in a row.", "Lost 12 straight bets."],
            &[],
        );
    }

    #[test]
    fn cardinal_time_unit() {
        assert_good_and_bad_suggestions(
            "done in 2 straight days in a row",
            StraightInARow::default(),
            &["done in 2 days in a row", "done in 2 straight days"],
            &[],
        );
    }

    #[test]
    fn alphanumeric_noun() {
        assert_good_and_bad_suggestions(
            "Stephen Curry's 105 Straight 3s IN A ROW",
            StraightInARow::default(),
            &[
                "Stephen Curry's 105 3s IN A ROW",
                "Stephen Curry's 105 Straight 3s",
            ],
            &[],
        );
    }

    #[test]
    fn ordinal_digits_singular() {
        assert_good_and_bad_suggestions(
            "Will Zalatoris cards 3rd straight birdie in a row",
            StraightInARow::default(),
            &[
                "Will Zalatoris cards 3rd birdie in a row",
                "Will Zalatoris cards 3rd straight birdie",
            ],
            &[],
        );
    }

    #[test]
    fn ordinal_word_singular() {
        assert_good_and_bad_suggestions(
            "decline for the third straight year in a row",
            StraightInARow::default(),
            &[
                "decline for the third year in a row",
                "decline for the third straight year",
            ],
            &[],
        );
    }

    #[test]
    fn ordinal_word_large() {
        assert_good_and_bad_suggestions(
            "I told him for the thousandth straight time in a row",
            StraightInARow::default(),
            &[
                "I told him for the thousandth time in a row",
                "I told him for the thousandth straight time",
            ],
            &[],
        );
    }

    #[test]
    fn multi_word_noun_phrase() {
        assert_good_and_bad_suggestions(
            "Tigers Earn Fifth Straight Conference Shutout in a Row",
            StraightInARow::default(),
            &[
                "Tigers Earn Fifth Conference Shutout in a Row",
                "Tigers Earn Fifth Straight Conference Shutout",
            ],
            &[],
        );
    }

    #[test]
    fn cardinal_singular_colloquial() {
        assert_good_and_bad_suggestions(
            "I am on my 23 straight day in a row.",
            StraightInARow::default(),
            &["I am on my 23 day in a row.", "I am on my 23 straight day."],
            &[],
        );
    }

    #[test]
    fn elliptical_no_noun() {
        assert_good_and_bad_suggestions(
            "The Spurs have lost 16 straight in a row",
            StraightInARow::default(),
            &[
                "The Spurs have lost 16 in a row",
                "The Spurs have lost 16 straight",
            ],
            &[],
        );
    }

    // Other kinds of counts listed in the issue

    #[test]
    fn spelled_cardinal() {
        assert_good_and_bad_suggestions(
            "They won five straight games in a row.",
            StraightInARow::default(),
            &[
                "They won five games in a row.",
                "They won five straight games.",
            ],
            &[],
        );
    }

    #[test]
    fn hyphenated_spelled_cardinal() {
        assert_good_and_bad_suggestions(
            "That makes twenty-one straight wins in a row.",
            StraightInARow::default(),
            &[
                "That makes twenty-one wins in a row.",
                "That makes twenty-one straight wins.",
            ],
            &[],
        );
    }

    #[test]
    fn hyphenated_ordinal() {
        assert_good_and_bad_suggestions(
            "It was their twenty-first straight season in a row.",
            StraightInARow::default(),
            &[
                "It was their twenty-first season in a row.",
                "It was their twenty-first straight season.",
            ],
            &[],
        );
    }

    #[test]
    fn all_caps_ordinals() {
        assert_good_and_bad_suggestions(
            "Their FIFTH straight title in a row and our 8TH straight loss in a row.",
            StraightInARow::default(),
            &[
                "Their FIFTH title in a row and our 8TH straight loss in a row.",
                "Their FIFTH straight title and our 8TH straight loss in a row.",
                "Their FIFTH straight title in a row and our 8TH loss in a row.",
                "Their FIFTH straight title in a row and our 8TH straight loss.",
            ],
            &[],
        );
    }

    #[test]
    fn indefinite_quantifier() {
        assert_good_and_bad_suggestions(
            "We had a few straight nights in a row without rain.",
            StraightInARow::default(),
            &[
                "We had a few nights in a row without rain.",
                "We had a few straight nights without rain.",
            ],
            &[],
        );
    }

    #[test]
    fn adjective_in_noun_phrase() {
        assert_good_and_bad_suggestions(
            "They have won 4 straight home games in a row.",
            StraightInARow::default(),
            &[
                "They have won 4 home games in a row.",
                "They have won 4 straight home games.",
            ],
            &[],
        );
    }

    #[test]
    fn streak_of() {
        assert_good_and_bad_suggestions(
            "It was a streak of 7 straight wins in a row.",
            StraightInARow::default(),
            &[
                "It was a streak of 7 wins in a row.",
                "It was a streak of 7 straight wins.",
            ],
            &[],
        );
    }

    // False positives from the issue

    #[test]
    fn dont_flag_straight_after_of() {
        assert_no_lints(
            "9 games of straight stomps in a row",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_small_straight_cuts() {
        assert_no_lints(
            "Why Are Small Straight Cuts in a Row on Skin?",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_straight_tracks() {
        assert_no_lints(
            "Straight tracks in a row, what are they?",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_straight_and_in_a_row() {
        assert_no_lints(
            "hang 3 pictures straight and in a row",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_across_comma() {
        assert_no_lints(
            "Marquette wins 6th straight, three in a row over top 20 teams",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_across_slash() {
        assert_no_lints("5 straight/in a row", StraightInARow::default());
    }

    #[test]
    fn dont_flag_straight_flushes() {
        assert_no_lints(
            "I saw a guy flop two straight flushes in a row",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_straight_lines_with_count() {
        assert_no_lints("Draw 3 straight lines in a row.", StraightInARow::default());
    }

    #[test]
    fn dont_flag_a_straight_line() {
        assert_no_lints(
            "Draw a straight line in a row of dots.",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_a_straight_line_in_a_row() {
        assert_no_lints("a straight line in a row", StraightInARow::default());
    }

    #[test]
    fn dont_flag_straight_alone() {
        assert_no_lints(
            "They have won 5 straight games this season.",
            StraightInARow::default(),
        );
    }

    #[test]
    fn dont_flag_in_a_row_alone() {
        assert_no_lints(
            "They have won 5 games in a row this season.",
            StraightInARow::default(),
        );
    }
}
