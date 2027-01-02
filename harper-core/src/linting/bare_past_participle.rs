use crate::{
    Span, Token,
    expr::{Expr, SequenceExpr},
    irregular_verbs::IrregularVerbs,
    linting::{
        ExprLinter, Lint, LintKind, Suggestion,
        expr_linter::{Chunk, followed_by_word},
    },
    patterns::WordSet,
};

/// Subject pronouns that can be followed by a bare participle, as in "I seen it".
/// "It" is left out because "it seen" is almost always passive or idiomatic.
const SUBJECTS: &[&str] = &["I", "we", "you", "they", "he", "she"];

/// Words that can come between the subject and the participle, as in "we all seen".
const FILLERS: &[&str] = &[
    "actually", "all", "already", "also", "always", "both", "even", "ever", "finally", "just",
    "never", "only", "really", "recently",
];

/// "Done" and "gone" are common as predicate adjectives, and "been", "born" and "borne"
/// usually point to a missing "be" rather than a missing "have".
const EXCLUDED: &[&str] = &["been", "born", "borne", "done", "gone"];

/// Participles that can take an object in a passive, as in "students never given a chance".
const DITRANSITIVE: &[&str] = &["given", "shown"];

/// Words that can introduce a clause whose subject is followed by a bare participle.
const CLAUSE_STARTERS: &[&str] = &[
    "after", "although", "and", "as", "because", "before", "but", "cause", "cuz", "how", "if",
    "once", "or", "since", "so", "than", "that", "though", "till", "unless", "until", "what",
    "when", "whenever", "where", "wherever", "which", "while", "who", "why",
];

/// Auxiliaries that put the subject after them in questions and inversions,
/// as in "have you seen" or "never had she seen".
const AUXILIARIES: &[&str] = &[
    "am",
    "are",
    "is",
    "was",
    "were",
    "be",
    "have",
    "has",
    "had",
    "hath",
    "do",
    "does",
    "did",
    "can",
    "could",
    "will",
    "would",
    "shall",
    "should",
    "may",
    "might",
    "must",
    "aren't",
    "isn't",
    "wasn't",
    "weren't",
    "haven't",
    "hasn't",
    "hadn't",
    "don't",
    "doesn't",
    "didn't",
    "can't",
    "couldn't",
    "won't",
    "wouldn't",
    "shouldn't",
    "mustn't",
];

/// Words after the participle that make it passive or idiomatic, as in "she seen as a leader".
const PASSIVE_FOLLOWERS: &[&str] = &["as", "by", "fit", "with"];

/// Flags past participles used without "have", as in "I seen it" or
/// "folks never seen a type system", and suggests the simple past or the present perfect.
pub struct BarePastParticiple {
    expr: SequenceExpr,
}

impl Default for BarePastParticiple {
    fn default() -> Self {
        let participles = || {
            WordSet::new(
                IrregularVerbs::curated()
                    .iter()
                    .filter(|&(lemma, preterite, participle)| {
                        !participle.eq_ignore_ascii_case(preterite)
                            && !participle.eq_ignore_ascii_case(lemma)
                            && !EXCLUDED.contains(&participle)
                    })
                    .map(|(_, _, participle)| participle),
            )
        };
        let filler = || SequenceExpr::word_set(FILLERS).t_ws();

        Self {
            expr: SequenceExpr::any_of([
                Box::new(
                    SequenceExpr::word_set(SUBJECTS)
                        .t_ws()
                        .then_optional(filler())
                        .then_optional(filler())
                        .then(participles()),
                ) as Box<dyn Expr>,
                Box::new(
                    SequenceExpr::default()
                        .then_kind_where(|kind| kind.is_noun() && !kind.is_pronoun())
                        .t_ws()
                        .t_aco("never")
                        .t_ws()
                        .then(participles()),
                ),
            ]),
        }
    }
}

impl BarePastParticiple {
    /// Whether the word before the subject allows it to start a clause.
    /// Auxiliaries ("have you seen") never do. Prepositions ("any of you seen") don't before
    /// a pronoun, but a noun after one can end a longer subject, as in "folks coming to Rust".
    fn starts_clause(
        subject: &str,
        is_pronoun_subject: bool,
        context: Option<(&[Token], &[Token])>,
        src: &[char],
    ) -> bool {
        let Some((before, _)) = context else {
            return true;
        };
        let Some(prev) = before.iter().rev().find(|tok| !tok.kind.is_whitespace()) else {
            return true;
        };
        if !prev.kind.is_word() {
            return true;
        }

        let prev_word = prev.get_str(src).to_lowercase();
        if CLAUSE_STARTERS.contains(&prev_word.as_str()) {
            return true;
        }
        if AUXILIARIES.contains(&prev_word.as_str()) {
            return false;
        }
        if !is_pronoun_subject {
            return true;
        }
        if prev.kind.is_preposition() {
            return false;
        }

        // "You" after a verb is usually its object, as in "I want you seen by a doctor".
        !(subject == "you" && prev.kind.is_verb() && !prev.kind.is_noun())
    }
}

impl ExprLinter for BarePastParticiple {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        context: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        let subject_tok = toks.first()?;
        let first_after_subject = toks.get(2)?;
        let participle_tok = toks.last()?;

        let subject = subject_tok.get_str(src).to_lowercase();
        let participle = participle_tok.get_str(src);
        let is_pronoun_subject = SUBJECTS.iter().any(|s| s.eq_ignore_ascii_case(&subject));

        if !Self::starts_clause(&subject, is_pronoun_subject, context, src)
            || followed_by_word(context, |word| {
                PASSIVE_FOLLOWERS.contains(&word.get_str(src).to_lowercase().as_str())
            })
        {
            return None;
        }

        // A noun followed by a participle is often a reduced relative clause, as in
        // "a bug never seen before", so only flag it when the participle has an object.
        if !is_pronoun_subject
            && (DITRANSITIVE.contains(&participle.to_lowercase().as_str())
                || !followed_by_word(context, |word| {
                    word.kind.is_determiner() || word.kind.is_pronoun()
                }))
        {
            return None;
        }

        let preterite = IrregularVerbs::curated()
            .get_preterite_for_past_participle(&participle)?
            .to_string();
        let preterite = if participle.starts_with(char::is_uppercase) {
            let mut chars = preterite.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        } else {
            preterite
        };

        let span = Span::new(first_after_subject.span.start, participle_tok.span.end);
        let fillers: String = src[first_after_subject.span.start..participle_tok.span.start]
            .iter()
            .collect();
        let flagged = span.get_content_string(src);

        let mut suggestions = vec![Suggestion::ReplaceWith(
            format!("{fillers}{preterite}").chars().collect(),
        )];

        // The noun right before "never" may not be the head of the subject, as in
        // "folks coming to Rust never seen", so only pick "have" or "has" when it's plural
        // or when the subject is a pronoun.
        let auxiliary = match subject.as_str() {
            "he" | "she" => Some("has"),
            _ if is_pronoun_subject || subject_tok.kind.is_plural_noun() => Some("have"),
            _ => None,
        };
        if let Some(auxiliary) = auxiliary {
            suggestions.push(Suggestion::ReplaceWith(
                format!("{auxiliary} {flagged}").chars().collect(),
            ));
        }

        let message = match auxiliary {
            Some(auxiliary) => format!(
                "`{participle}` needs a helping verb here. Use the simple past `{preterite}` or the present perfect `{auxiliary} {participle}`."
            ),
            None => format!(
                "`{participle}` needs a helping verb here. Use the simple past `{preterite}` or add `have` or `has`."
            ),
        };

        Some(Lint {
            span,
            lint_kind: LintKind::Grammar,
            suggestions,
            message,
            ..Default::default()
        })
    }

    fn description(&self) -> &str {
        "Flags past participles such as `seen` or `written` used without `have`, as in `I seen it`, and suggests the simple past or the present perfect."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::pooled_linter::for_tests::create_test_pool;

    create_test_pool!(
        BarePastParticiple,
        BarePastParticiple,
        BarePastParticiple::default()
    );
    use super::BarePastParticiple;
    use crate::linting::tests::{
        assert_first_suggestion_result, assert_lint_count, assert_lint_message, assert_no_lints,
        assert_suggestion_result,
    };

    // Simple past and present perfect suggestions

    #[test]
    fn issue_5224_simple_past() {
        assert_first_suggestion_result(
            "In a way, many folks coming to Rust never seen a ML type system in action, thus they assign all those features to Rust, when in reality they predate Rust for almost 40 years.",
            test_linter(),
            "In a way, many folks coming to Rust never saw a ML type system in action, thus they assign all those features to Rust, when in reality they predate Rust for almost 40 years.",
        );
    }

    #[test]
    fn i_seen_simple_past() {
        assert_first_suggestion_result(
            "I seen it with my own eyes.",
            test_linter(),
            "I saw it with my own eyes.",
        );
    }

    #[test]
    fn i_seen_present_perfect() {
        assert_suggestion_result(
            "I seen it with my own eyes.",
            test_linter(),
            "I have seen it with my own eyes.",
        );
    }

    #[test]
    fn we_seen_simple_past() {
        assert_first_suggestion_result(
            "We seen the whole thing.",
            test_linter(),
            "We saw the whole thing.",
        );
    }

    #[test]
    fn we_seen_present_perfect() {
        assert_suggestion_result(
            "We seen the whole thing.",
            test_linter(),
            "We have seen the whole thing.",
        );
    }

    #[test]
    fn they_never_seen_simple_past() {
        assert_first_suggestion_result(
            "They never seen anything like it.",
            test_linter(),
            "They never saw anything like it.",
        );
    }

    #[test]
    fn they_never_seen_present_perfect() {
        assert_suggestion_result(
            "They never seen anything like it.",
            test_linter(),
            "They have never seen anything like it.",
        );
    }

    #[test]
    fn he_seen_simple_past() {
        assert_first_suggestion_result("He seen the light.", test_linter(), "He saw the light.");
    }

    #[test]
    fn he_seen_present_perfect() {
        assert_suggestion_result(
            "He seen the light.",
            test_linter(),
            "He has seen the light.",
        );
    }

    #[test]
    fn she_already_written_simple_past() {
        assert_first_suggestion_result(
            "She already written the letter.",
            test_linter(),
            "She already wrote the letter.",
        );
    }

    #[test]
    fn she_already_written_present_perfect() {
        assert_suggestion_result(
            "She already written the letter.",
            test_linter(),
            "She has already written the letter.",
        );
    }

    #[test]
    fn i_never_known_simple_past() {
        assert_first_suggestion_result("I never known that.", test_linter(), "I never knew that.");
    }

    #[test]
    fn i_never_known_present_perfect() {
        assert_suggestion_result(
            "I never known that.",
            test_linter(),
            "I have never known that.",
        );
    }

    #[test]
    fn you_seen_question_simple_past() {
        assert_first_suggestion_result("You seen my keys?", test_linter(), "You saw my keys?");
    }

    #[test]
    fn you_seen_question_present_perfect() {
        assert_suggestion_result("You seen my keys?", test_linter(), "You have seen my keys?");
    }

    #[test]
    fn when_i_seen_simple_past() {
        assert_first_suggestion_result(
            "When I seen him, I ran.",
            test_linter(),
            "When I saw him, I ran.",
        );
    }

    #[test]
    fn when_i_seen_present_perfect() {
        assert_suggestion_result(
            "When I seen him, I ran.",
            test_linter(),
            "When I have seen him, I ran.",
        );
    }

    #[test]
    fn last_time_i_seen_simple_past() {
        assert_first_suggestion_result(
            "The last time I seen her was in May.",
            test_linter(),
            "The last time I saw her was in May.",
        );
    }

    #[test]
    fn trouble_they_seen_simple_past() {
        assert_first_suggestion_result(
            "That's the worst trouble they seen in years.",
            test_linter(),
            "That's the worst trouble they saw in years.",
        );
    }

    #[test]
    fn we_all_seen_simple_past() {
        assert_first_suggestion_result(
            "We all seen what happened.",
            test_linter(),
            "We all saw what happened.",
        );
    }

    #[test]
    fn we_all_seen_present_perfect() {
        assert_suggestion_result(
            "We all seen what happened.",
            test_linter(),
            "We have all seen what happened.",
        );
    }

    #[test]
    fn i_just_eaten_simple_past() {
        assert_first_suggestion_result("I just eaten lunch.", test_linter(), "I just ate lunch.");
    }

    #[test]
    fn i_just_eaten_present_perfect() {
        assert_suggestion_result(
            "I just eaten lunch.",
            test_linter(),
            "I have just eaten lunch.",
        );
    }

    #[test]
    fn they_taken_simple_past() {
        assert_first_suggestion_result(
            "They taken the last seat.",
            test_linter(),
            "They took the last seat.",
        );
    }

    #[test]
    fn they_taken_present_perfect() {
        assert_suggestion_result(
            "They taken the last seat.",
            test_linter(),
            "They have taken the last seat.",
        );
    }

    #[test]
    fn he_broken_simple_past() {
        assert_first_suggestion_result(
            "He broken the window again.",
            test_linter(),
            "He broke the window again.",
        );
    }

    #[test]
    fn he_broken_present_perfect() {
        assert_suggestion_result(
            "He broken the window again.",
            test_linter(),
            "He has broken the window again.",
        );
    }

    #[test]
    fn she_forgotten_simple_past() {
        assert_first_suggestion_result(
            "She forgotten her password.",
            test_linter(),
            "She forgot her password.",
        );
    }

    #[test]
    fn she_forgotten_present_perfect() {
        assert_suggestion_result(
            "She forgotten her password.",
            test_linter(),
            "She has forgotten her password.",
        );
    }

    #[test]
    fn i_spoken_simple_past() {
        assert_first_suggestion_result(
            "I spoken to him yesterday.",
            test_linter(),
            "I spoke to him yesterday.",
        );
    }

    #[test]
    fn we_drunk_simple_past() {
        assert_first_suggestion_result(
            "We drunk too much last night.",
            test_linter(),
            "We drank too much last night.",
        );
    }

    #[test]
    fn they_sung_simple_past() {
        assert_first_suggestion_result(
            "They sung that song before.",
            test_linter(),
            "They sang that song before.",
        );
    }

    #[test]
    fn they_sung_present_perfect() {
        assert_suggestion_result(
            "They sung that song before.",
            test_linter(),
            "They have sung that song before.",
        );
    }

    #[test]
    fn and_i_seen_simple_past() {
        assert_first_suggestion_result(
            "And I seen nothing wrong with it.",
            test_linter(),
            "And I saw nothing wrong with it.",
        );
    }

    #[test]
    fn kids_never_seen_simple_past() {
        assert_first_suggestion_result(
            "The kids never seen a computer before this year.",
            test_linter(),
            "The kids never saw a computer before this year.",
        );
    }

    #[test]
    fn kids_never_seen_present_perfect() {
        assert_suggestion_result(
            "The kids never seen a computer before this year.",
            test_linter(),
            "The kids have never seen a computer before this year.",
        );
    }

    #[test]
    fn after_comma_simple_past() {
        assert_first_suggestion_result(
            "Honestly, I seen worse.",
            test_linter(),
            "Honestly, I saw worse.",
        );
    }

    #[test]
    fn after_comma_present_perfect() {
        assert_suggestion_result(
            "Honestly, I seen worse.",
            test_linter(),
            "Honestly, I have seen worse.",
        );
    }

    #[test]
    fn two_fillers_simple_past() {
        assert_first_suggestion_result(
            "I just never seen it work.",
            test_linter(),
            "I just never saw it work.",
        );
    }

    #[test]
    fn two_fillers_present_perfect() {
        assert_suggestion_result(
            "I just never seen it work.",
            test_linter(),
            "I have just never seen it work.",
        );
    }

    #[test]
    fn she_never_written_simple_past() {
        assert_first_suggestion_result(
            "She never written back.",
            test_linter(),
            "She never wrote back.",
        );
    }

    #[test]
    fn she_never_written_present_perfect() {
        assert_suggestion_result(
            "She never written back.",
            test_linter(),
            "She has never written back.",
        );
    }

    #[test]
    fn they_chosen_simple_past() {
        assert_first_suggestion_result(
            "They chosen the wrong path.",
            test_linter(),
            "They chose the wrong path.",
        );
    }

    #[test]
    fn they_chosen_present_perfect() {
        assert_suggestion_result(
            "They chosen the wrong path.",
            test_linter(),
            "They have chosen the wrong path.",
        );
    }

    #[test]
    fn i_driven_simple_past() {
        assert_first_suggestion_result(
            "I driven this road before.",
            test_linter(),
            "I drove this road before.",
        );
    }

    #[test]
    fn i_driven_present_perfect() {
        assert_suggestion_result(
            "I driven this road before.",
            test_linter(),
            "I have driven this road before.",
        );
    }

    #[test]
    fn we_flown_simple_past() {
        assert_first_suggestion_result(
            "We flown that route twice.",
            test_linter(),
            "We flew that route twice.",
        );
    }

    #[test]
    fn we_flown_present_perfect() {
        assert_suggestion_result(
            "We flown that route twice.",
            test_linter(),
            "We have flown that route twice.",
        );
    }

    #[test]
    fn he_ridden_simple_past() {
        assert_first_suggestion_result(
            "He ridden that horse for years.",
            test_linter(),
            "He rode that horse for years.",
        );
    }

    #[test]
    fn he_ridden_present_perfect() {
        assert_suggestion_result(
            "He ridden that horse for years.",
            test_linter(),
            "He has ridden that horse for years.",
        );
    }

    #[test]
    fn they_stolen_simple_past() {
        assert_first_suggestion_result(
            "They stolen my bike.",
            test_linter(),
            "They stole my bike.",
        );
    }

    #[test]
    fn they_stolen_present_perfect() {
        assert_suggestion_result(
            "They stolen my bike.",
            test_linter(),
            "They have stolen my bike.",
        );
    }

    #[test]
    fn you_thrown_simple_past() {
        assert_first_suggestion_result("You thrown it away.", test_linter(), "You threw it away.");
    }

    #[test]
    fn you_thrown_present_perfect() {
        assert_suggestion_result(
            "You thrown it away.",
            test_linter(),
            "You have thrown it away.",
        );
    }

    #[test]
    fn we_grown_simple_past() {
        assert_first_suggestion_result(
            "We grown tomatoes every summer.",
            test_linter(),
            "We grew tomatoes every summer.",
        );
    }

    #[test]
    fn i_woken_simple_past() {
        assert_first_suggestion_result("I woken up late.", test_linter(), "I woke up late.");
    }

    #[test]
    fn she_hidden_simple_past() {
        assert_first_suggestion_result(
            "She hidden the keys again.",
            test_linter(),
            "She hid the keys again.",
        );
    }

    #[test]
    fn she_hidden_present_perfect() {
        assert_suggestion_result(
            "She hidden the keys again.",
            test_linter(),
            "She has hidden the keys again.",
        );
    }

    #[test]
    fn he_worn_simple_past() {
        assert_first_suggestion_result(
            "He worn that shirt all week.",
            test_linter(),
            "He wore that shirt all week.",
        );
    }

    #[test]
    fn he_worn_present_perfect() {
        assert_suggestion_result(
            "He worn that shirt all week.",
            test_linter(),
            "He has worn that shirt all week.",
        );
    }

    #[test]
    fn title_case_simple_past() {
        assert_first_suggestion_result("I Seen It All", test_linter(), "I Saw It All");
    }

    // Messages and counts

    #[test]
    fn message_for_pronoun_subject() {
        assert_lint_message(
            "She seen it.",
            test_linter(),
            "`seen` needs a helping verb here. Use the simple past `saw` or the present perfect `has seen`.",
        );
    }

    #[test]
    fn message_for_singular_noun_subject() {
        assert_lint_message(
            "The town never seen a flood like it.",
            test_linter(),
            "`seen` needs a helping verb here. Use the simple past `saw` or add `have` or `has`.",
        );
    }

    #[test]
    fn flags_each_clause() {
        assert_lint_count("I seen it and they seen it too.", test_linter(), 2);
    }

    // Constructions that shouldn't be flagged

    #[test]
    fn dont_flag_have_you_seen() {
        assert_no_lints("Have you seen my keys?", test_linter());
    }

    #[test]
    fn dont_flag_never_have_i_seen() {
        assert_no_lints("Never have I seen such a mess.", test_linter());
    }

    #[test]
    fn dont_flag_had_she_seen() {
        assert_no_lints("Had she seen it, she would have left.", test_linter());
    }

    #[test]
    fn dont_flag_havent_we_seen() {
        assert_no_lints("Haven't we seen this before?", test_linter());
    }

    #[test]
    fn dont_flag_was_he_seen() {
        assert_no_lints("Was he seen leaving the building?", test_linter());
    }

    #[test]
    fn dont_flag_any_of_you_seen() {
        assert_no_lints("Have any of you seen my phone?", test_linter());
    }

    #[test]
    fn dont_flag_want_you_seen() {
        assert_no_lints("I want you seen by a doctor.", test_linter());
    }

    #[test]
    fn dont_flag_get_it_seen_to() {
        assert_no_lints("Get it seen to as soon as possible.", test_linter());
    }

    #[test]
    fn dont_flag_skies_never_seen_by() {
        assert_no_lints("The skies never seen by human eyes.", test_linter());
    }

    #[test]
    fn dont_flag_bug_never_seen_before() {
        assert_no_lints("It is a bug never seen before.", test_linter());
    }

    #[test]
    fn dont_flag_features_never_seen_working() {
        assert_no_lints("These are features never seen working.", test_linter());
    }

    #[test]
    fn dont_flag_students_never_given() {
        assert_no_lints("Students never given a chance will leave.", test_linter());
    }

    #[test]
    fn dont_flag_seen_as() {
        assert_no_lints("She seen as a leader by many.", test_linter());
    }

    #[test]
    fn dont_flag_seen_with() {
        assert_no_lints("He seen with the actress again.", test_linter());
    }

    #[test]
    fn dont_flag_ive_seen() {
        assert_no_lints("I've seen it.", test_linter());
    }

    #[test]
    fn dont_flag_theyd_written() {
        assert_no_lints("They'd written it down.", test_linter());
    }

    #[test]
    fn dont_flag_were_done() {
        assert_no_lints("We're done here.", test_linter());
    }

    #[test]
    fn dont_flag_they_gone() {
        assert_no_lints("They gone home.", test_linter());
    }

    #[test]
    fn dont_flag_i_been() {
        assert_no_lints("I been there.", test_linter());
    }

    #[test]
    fn dont_flag_born() {
        assert_no_lints("He was born in May.", test_linter());
    }

    #[test]
    fn dont_flag_ellipsis() {
        assert_no_lints("Never seen anything like it.", test_linter());
    }

    #[test]
    fn dont_flag_it_seen_fit() {
        assert_no_lints("It seen fit to rain all day.", test_linter());
    }

    #[test]
    fn dont_flag_written_by_hand() {
        assert_no_lints("The letter written by hand was lost.", test_linter());
    }

    #[test]
    fn dont_flag_i_come() {
        assert_no_lints("I come here every day.", test_linter());
    }

    #[test]
    fn dont_flag_they_run() {
        assert_no_lints("They run every morning.", test_linter());
    }

    #[test]
    fn dont_flag_you_become() {
        assert_no_lints("You become what you think.", test_linter());
    }

    #[test]
    fn dont_flag_simple_past() {
        assert_no_lints("I saw it and she wrote it down.", test_linter());
    }

    #[test]
    fn dont_flag_had_eaten() {
        assert_no_lints("The cake they had eaten was stale.", test_linter());
    }
}
