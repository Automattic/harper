use crate::{
    CharStringExt, Lint, Token,
    expr::{Expr, SequenceExpr},
    linting::{
        ExprLinter, LintKind, Suggestion,
        expr_linter::{Chunk, followed_by_word, preceded_by_word},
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

        // `only few` stands alone as a pronoun with a verb after it: `only few are chosen`,
        // `which only few have noticed`. Adding `a` there flips "scarcely any" to "some".
        // `few and far between` is an idiom. Neither has a `just few` counterpart in corpora.
        if toks[0]
            .span
            .get_content(src)
            .eq_any_ignore_ascii_case_str(&["only"])
        {
            if followed_by_word(ctx, |wt| {
                wt.span.get_content(src).eq_any_ignore_ascii_case_str(&[
                    "are", "were", "have", "had", "do", "did", "can", "could", "will", "would",
                    "may", "might", "must", "should",
                ])
            }) {
                return None;
            }

            if let Some((_, [ws, and, ws2, far, ..])) = ctx
                && ws.kind.is_whitespace()
                && ws2.kind.is_whitespace()
                && and
                    .span
                    .get_content(src)
                    .eq_any_ignore_ascii_case_str(&["and"])
                && far
                    .span
                    .get_content(src)
                    .eq_any_ignore_ascii_case_str(&["far"])
            {
                return None;
            }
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
    use crate::linting::Linter;
    use crate::linting::few_units_of_time_ago::FewUnitsOfTimeAgo;
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};
    use crate::{Document, remove_overlaps};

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
    fn fixes_irregular_plurals_and_mass_nouns() {
        for (bad, good) in [
            ("Only few data were kept.", "Only a few data were kept."),
            ("We saw only few species.", "We saw only a few species."),
            ("We met only few people.", "We met only a few people."),
        ] {
            assert_suggestion_result(bad, OnlyJustAFew::default(), good);
        }
    }

    #[test]
    fn fixes_just_few_more_minutes() {
        assert_suggestion_result(
            "I need just few more minutes.",
            OnlyJustAFew::default(),
            "I need just a few more minutes.",
        );
    }

    #[test]
    fn fixes_after_list_markers_and_punctuation() {
        for (bad, good) in [
            ("• only few people", "• only a few people"),
            ("- Only few people", "- Only a few people"),
            ("* only few people", "* only a few people"),
            ("\"only few people\"", "\"only a few people\""),
            ("(only few people)", "(only a few people)"),
            ("• Just few days", "• Just a few days"),
        ] {
            assert_suggestion_result(bad, OnlyJustAFew::default(), good);
        }
    }

    #[test]
    fn allows_few_and_far_between() {
        assert_no_lints(
            "Good examples are only few and far between.",
            OnlyJustAFew::default(),
        );
    }

    #[test]
    fn still_fixes_only_few_and_other_words() {
        assert_suggestion_result(
            "Only few and simple rules apply.",
            OnlyJustAFew::default(),
            "Only a few and simple rules apply.",
        );
    }

    #[test]
    fn allows_only_few_as_pronoun_subject() {
        for text in [
            "Only few are chosen.",
            "Many are called, but only few are chosen.",
            "These are things which only few have noticed.",
            "Only few can say so.",
            "Only few will remember it.",
        ] {
            assert_no_lints(text, OnlyJustAFew::default());
        }
    }

    #[test]
    fn does_not_duplicate_few_units_of_time_ago() {
        let doc = Document::new_plain_english_curated("She left just few minutes ago.");
        let mut lints = OnlyJustAFew::default().lint(&doc);
        lints.extend(FewUnitsOfTimeAgo::default().lint(&doc));
        remove_overlaps(&mut lints);
        assert_eq!(lints.len(), 1);
        assert_eq!(lints[0].span.get_content_string(doc.get_source()), "few");
    }

    #[test]
    fn allows_only_fewer() {
        assert_no_lints("Only fewer people came.", OnlyJustAFew::default());
    }
}
