use std::num::NonZero;

use lru::LruCache;
use smallvec::ToSmallVec;

use crate::capitalization::{Capitals, NameAtSentenceStart, judge_word};
use crate::linting::orthographic_consistency::wrong_capitals;
#[cfg(feature = "context-ranking")]
use crate::spell::surrounding_words;
use crate::{
    CharString, CharStringExt, Dialect, TokenStringExt,
    document::Document,
    edit_distance::edit_distance,
    expr::{Filter, LongestMatchOf, SequenceExpr},
    linting::{
        Lint, LintKind, Linter, Suggestion, informal_laughter::is_informal_laughter,
        proper_noun_capitalization_linters::proper_nouns_expr,
    },
    remove_lints_overlapping_expr,
    spell::{Dictionary, spelling_candidates},
};

pub struct SpellCheck<T>
where
    T: Dictionary,
{
    dictionary: T,
    suggestion_cache: LruCache<CharString, Vec<(CharString, i32)>>,
    dialect: Dialect,
    proper_nouns: LongestMatchOf,
}

impl<T: Dictionary> SpellCheck<T> {
    pub fn new(dictionary: T, dialect: Dialect) -> Self {
        Self {
            dictionary,
            suggestion_cache: LruCache::new(NonZero::new(10000).unwrap()),
            dialect,
            proper_nouns: proper_nouns_expr(),
        }
    }

    const MAX_SUGGESTIONS: usize = 3;

    #[cfg(feature = "context-ranking")]
    const CACHED_CANDIDATES: usize = harper_context_ranker::MAX_CANDIDATES;
    #[cfg(not(feature = "context-ranking"))]
    const CACHED_CANDIDATES: usize = Self::MAX_SUGGESTIONS;

    fn suggest_correct_spelling(&mut self, word: &[char]) -> Vec<(CharString, i32)> {
        if let Some(hit) = self.suggestion_cache.get(word) {
            hit.clone()
        } else {
            let suggestions = spelling_candidates(
                word,
                &self.dictionary,
                self.dialect,
                Self::CACHED_CANDIDATES,
            );
            self.suggestion_cache.put(word.into(), suggestions.clone());
            suggestions
        }
    }
}

#[cfg(feature = "context-ranking")]
fn order_by_context(
    candidates: Vec<(CharString, i32)>,
    document: &Document,
    index: usize,
) -> Vec<CharString> {
    let (left, right) = surrounding_words(
        document.get_tokens(),
        document.get_source(),
        index,
        harper_context_ranker::CONTEXT_RADIUS,
    );
    let lowered: Vec<(String, i32)> = candidates
        .iter()
        .map(|(candidate, score)| (candidate.to_lower().iter().collect(), *score))
        .collect();

    harper_context_ranker::rank(&left, &right, &lowered)
        .into_iter()
        .map(|position| candidates[position].0.clone())
        .collect()
}

#[cfg(not(feature = "context-ranking"))]
fn order_by_context(
    candidates: Vec<(CharString, i32)>,
    _document: &Document,
    _index: usize,
) -> Vec<CharString> {
    candidates
        .into_iter()
        .map(|(candidate, _)| candidate)
        .collect()
}

fn parenthetical_plural_s_expr() -> Filter {
    Filter::new(vec![
        Box::new(
            SequenceExpr::default()
                .then_any_word()
                .then_kind_where(|kind| kind.is_open_round())
                .t_aco("s")
                .then_kind_where(|kind| kind.is_close_round()),
        ),
        Box::new(
            SequenceExpr::default()
                .then_kind_where(|kind| kind.is_open_round())
                .t_aco("s")
                .then_kind_where(|kind| kind.is_close_round()),
        ),
        Box::new(SequenceExpr::aco("s")),
    ])
}

impl<T: Dictionary> Linter for SpellCheck<T> {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let mut lints = Vec::new();

        for word_index in document.iter_word_indices() {
            let word = &document.get_tokens()[word_index];
            let word_chars = document.get_span_content(&word.span);

            if is_informal_laughter(word_chars) {
                continue;
            }

            if let Some(Some(metadata)) = word.kind.as_word()
                && metadata.dialects.is_dialect_enabled(self.dialect)
                && (self.dictionary.contains_exact_word(word_chars)
                    || self
                        .dictionary
                        .contains_exact_word(word_chars.normalized().as_ref())
                    || self
                        .dictionary
                        .contains_exact_word(word_chars.normalized().to_lower().as_ref())
                    // A capital that the word's place explains is not a misspelling.
                    || judge_word(
                        document.get_tokens(),
                        document.get_source(),
                        word_index,
                        &self.dictionary,
                        NameAtSentenceStart::Either,
                    ) == Some(Capitals::Right))
            {
                continue;
            };

            let candidates = self.suggest_correct_spelling(word_chars);
            let mut possibilities: Vec<CharString> =
                order_by_context(candidates, document, word_index)
                    .into_iter()
                    .take(Self::MAX_SUGGESTIONS)
                    .collect();

            // A dictionary word with only its capitals off (`paris`) is not misspelled, and
            // `OrthographicConsistency` reports it with the one right spelling. When another
            // word fits better (`avery` for `very`), it is a typo, and it stays here.
            if possibilities.first().is_some_and(|best| {
                best.to_lower().as_ref() == word_chars.normalized().to_lower().as_ref()
            }) && wrong_capitals(
                document.get_tokens(),
                document.get_source(),
                word_index,
                &self.dictionary,
                NameAtSentenceStart::Either,
            )
            .is_some()
            {
                continue;
            }

            // If the misspelled word is capitalized, capitalize the results too.
            if let Some(mis_f) = word_chars.first()
                && mis_f.is_uppercase()
            {
                for sug_f in possibilities.iter_mut().filter_map(|w| {
                    // Skip words that have uppercase chars in any position except the first.
                    // (For words with specific capitalization, like 'macOS')
                    w.iter()
                        .skip(1)
                        .all(|c| !c.is_uppercase())
                        .then_some(w.first_mut())
                        .flatten()
                }) {
                    if let Some(upper_c) = sug_f.to_uppercase().next() {
                        *sug_f = upper_c;
                    }
                }
            }

            // `OrthographicConsistency` leaves two-letter words to us, since they're often typos.
            // Offer the all-caps form last, so that `uk` can still become `UK`.
            if word_chars.len() == 2
                && let Some(canonical) = self.dictionary.get_correct_capitalization_of(word_chars)
                && canonical.iter().all(|c| c.is_uppercase())
            {
                possibilities.push(canonical.to_smallvec());
            }

            let suggestions: Vec<_> = possibilities
                .iter()
                .map(|sug| Suggestion::ReplaceWith(sug.to_vec()))
                .collect();

            // If there's only one suggestion, save the user a step in the GUI
            let message = if suggestions.len() == 1 {
                format!(
                    "Did you mean `{}`?",
                    possibilities.first().unwrap().iter().collect::<String>()
                )
            } else {
                format!(
                    "Did you mean to spell `{}` this way?",
                    document.get_span_content_str(&word.span)
                )
            };

            lints.push(Lint {
                span: word.span,
                lint_kind: LintKind::Spelling,
                suggestions,
                message,
                priority: if possibilities.first().is_some_and(|candidate| {
                    word_chars.len() < 255
                        && candidate.len() < 255
                        && edit_distance(word_chars, candidate) == 1
                }) {
                    32
                } else {
                    63
                },
            })
        }

        remove_lints_overlapping_expr(&parenthetical_plural_s_expr(), document, &mut lints);
        // Names keep their official spelling in every dialect, such as `Pearl Harbor` in British
        // English. Their capitalization is handled by `ProperNounCapitalizationLinter`.
        remove_lints_overlapping_expr(&self.proper_nouns, document, &mut lints);

        lints
    }

    fn description(&self) -> &'static str {
        "Looks and provides corrections for misspelled words."
    }
}

#[cfg(test)]
mod tests {
    use strum::IntoEnumIterator;

    use super::SpellCheck;
    use crate::dict_word_metadata::DialectFlags;
    use crate::linting::Linter;
    use crate::linting::pooled_linter::for_tests::create_test_pool;
    use crate::linting::tests::{
        assert_first_suggestion_result, assert_good_and_bad_suggestions, assert_no_lints,
    };
    use crate::spell::{Dictionary, FstDictionary, MergedDictionary, MutableDictionary};
    use crate::{
        Dialect,
        linting::tests::{assert_lint_count, assert_suggestion_result},
    };
    use crate::{DictWordMetadata, Document};
    use std::sync::Arc;

    create_test_pool!(
        SpellCheck,
        SpellCheck<Arc<FstDictionary>>,
        SpellCheck::new(FstDictionary::curated(), Dialect::American)
    );

    #[test]
    fn close_spelling_guesses_have_priority_over_generic_splits() {
        let mut linter = SpellCheck::new(FstDictionary::curated(), Dialect::American);
        for (source, priority) in [("coresponding", 32), ("worthchecking", 63)] {
            let document = Document::new_plain_english_curated(source);
            let lints = linter.lint(&document);
            assert_eq!(lints.len(), 1);
            assert_eq!(lints[0].priority, priority, "{source}");
        }
    }

    // Capitalization tests

    // A word with only its capitals off is left to `OrthographicConsistency`.
    #[test]
    fn america_is_not_a_misspelling() {
        assert_no_lints("The word america should be capitalized.", test_linter());
    }

    #[test]
    fn leaves_names_that_lost_their_capital() {
        for text in [
            "We went to paris last year.",
            "I have lived in london for ten years.",
            "I will see you on monday at the office.",
            "The team at microsoft shipped it last week.",
        ] {
            assert_no_lints(text, test_linter());
        }
    }

    // Issue 5225.
    #[test]
    fn keeps_a_typo_that_is_also_a_name() {
        assert_first_suggestion_result(
            "Many people have worked avery hard for years.",
            test_linter(),
            "Many people have worked very hard for years.",
        );
        assert_first_suggestion_result(
            "She has ben working on it for weeks.",
            test_linter(),
            "She has been working on it for weeks.",
        );
    }

    // `OrthographicConsistency` passes over a word next to a hyphen, so it stays here.
    #[test]
    fn keeps_a_lowercase_name_next_to_a_hyphen() {
        assert_lint_count("They are a paris-based company.", test_linter(), 1);
    }

    // Dialect tests

    #[test]
    fn harper_automattic_capitalized() {
        assert_lint_count("So should harper and automattic.", test_linter(), 2);
    }

    #[test]
    fn american_color_in_british_dialect() {
        assert_lint_count(
            "Do you like the color?",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            1,
        );
    }

    #[test]
    fn lowercase_uk_suggests_all_caps() {
        assert_good_and_bad_suggestions(
            "We flew to the uk.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            &["We flew to the UK."],
            &[],
        );
    }

    #[test]
    fn american_spelling_in_name_in_british_dialect() {
        assert_lint_count(
            "The attack on Pearl Harbor came before Labor Day.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            0,
        );
    }

    #[test]
    fn title_case_nz_suggests_all_caps() {
        assert_good_and_bad_suggestions(
            "We flew to Nz.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            &["We flew to NZ."],
            &[],
        );
    }

    #[test]
    fn british_spelling_in_name_in_american_dialect() {
        assert_lint_count(
            "The Ministry of Defence met the Labour Party.",
            SpellCheck::new(FstDictionary::curated(), Dialect::American),
            0,
        );
    }

    #[test]
    fn american_spelling_outside_name_in_british_dialect() {
        assert_lint_count(
            "The ship left the harbor near Pearl Harbor.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            1,
        );
    }

    #[test]
    fn british_ise_words_in_british_dialect() {
        assert_lint_count(
            "We anonymise it with the customisable tokeniser, then we synthesised the results.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            0,
        );
    }

    #[test]
    fn british_ise_words_in_american_dialect() {
        assert_lint_count(
            "We anonymise it with the customisable tokeniser, then we synthesised the results.",
            SpellCheck::new(FstDictionary::curated(), Dialect::American),
            4,
        );
    }

    #[test]
    fn canadian_words_in_australian_dialect() {
        assert_lint_count(
            "Does your mom like yogourt?",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            2,
        );
    }

    #[test]
    fn australian_words_in_canadian_dialect() {
        assert_lint_count(
            "We mine bauxite to make aluminium.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Canadian),
            1,
        );
    }

    #[test]
    fn mum_and_mummy_not_just_commonwealth() {
        assert_lint_count(
            "Mum's the word about that Egyptian mummy.",
            test_linter(),
            0,
        );
    }

    #[test]
    fn australian_verandah() {
        assert_lint_count(
            "Our house has a verandah.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            0,
        );
    }

    #[test]
    fn australian_verandah_in_american_dialect() {
        assert_lint_count("Our house has a verandah.", test_linter(), 1);
    }

    #[test]
    fn australian_verandah_in_british_dialect() {
        assert_lint_count(
            "Our house has a verandah.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            1,
        );
    }

    #[test]
    fn australian_verandah_in_canadian_dialect() {
        assert_lint_count(
            "Our house has a verandah.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Canadian),
            1,
        );
    }

    #[test]
    fn mixing_australian_and_canadian_dialects() {
        assert_lint_count(
            "In summer we sit on the verandah and eat yogourt.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            1,
        );
    }

    #[test]
    fn mixing_canadian_and_australian_dialects() {
        assert_lint_count(
            "In summer we sit on the verandah and eat yogourt.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Canadian),
            1,
        );
    }

    #[test]
    fn australian_and_canadian_spellings_that_are_not_american() {
        assert_lint_count(
            "In summer we sit on the verandah and eat yogourt.",
            test_linter(),
            2,
        );
    }

    #[test]
    fn australian_and_canadian_spellings_that_are_not_british() {
        assert_lint_count(
            "In summer we sit on the verandah and eat yogourt.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            2,
        );
    }

    #[test]
    fn australian_labour_vs_labor() {
        assert_lint_count(
            "In Australia we write 'labour' but the political party is the 'Labor Party'.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            0,
        )
    }

    #[test]
    fn australian_words_flagged_for_american_english() {
        assert_lint_count(
            "There's an esky full of beers in the back of the ute.",
            test_linter(),
            2,
        );
    }

    #[test]
    fn american_words_not_flagged_for_australian_english() {
        assert_lint_count(
            "In general, utes have unibody construction while pickups have frames.",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            0,
        );
    }

    #[test]
    fn abandonware_correction() {
        assert_suggestion_result(
            "abanonedware",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            "abandonware",
        );
    }

    // Unit tests for specific spellcheck corrections

    #[test]
    fn corrects_abandonedware_1131_1166() {
        // assert_suggestion_result(
        assert_suggestion_result(
            "Abandonedware is abandoned. Do not bother submitting issues about the empty page bug. Author moved to greener pastures",
            test_linter(),
            "Abandonware is abandoned. Do not bother submitting issues about the empty page bug. Author moved to greener pastures",
        );
    }

    #[test]
    fn afterwards_not_us() {
        assert_lint_count("afterwards", test_linter(), 1);
    }

    #[test]
    fn afterward_is_us() {
        assert_lint_count("afterward", test_linter(), 0);
    }

    #[test]
    fn afterward_not_au() {
        assert_lint_count(
            "afterward",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            1,
        );
    }

    #[test]
    fn afterwards_is_au() {
        assert_lint_count(
            "afterwards",
            SpellCheck::new(FstDictionary::curated(), Dialect::Australian),
            0,
        );
    }

    #[test]
    fn afterward_not_ca() {
        assert_lint_count(
            "afterward",
            SpellCheck::new(FstDictionary::curated(), Dialect::Canadian),
            1,
        );
    }

    #[test]
    fn afterwards_is_ca() {
        assert_lint_count(
            "afterwards",
            SpellCheck::new(FstDictionary::curated(), Dialect::Canadian),
            0,
        );
    }

    #[test]
    fn afterward_not_uk() {
        assert_lint_count(
            "afterward",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            1,
        );
    }

    #[test]
    fn afterwards_is_uk() {
        assert_lint_count(
            "afterwards",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            0,
        );
    }

    #[test]
    fn corrects_hes() {
        assert_suggestion_result(
            "hes",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "he's",
        );
    }

    #[test]
    fn corrects_shes() {
        assert_suggestion_result(
            "shes",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "she's",
        );
    }

    #[test]
    fn issue_1876() {
        let user_dialect = Dialect::American;

        // Create a user dictionary with a word normally of another dialect in it.
        let mut user_dict = MutableDictionary::new();
        user_dict.append_word_str(
            "Calibre",
            DictWordMetadata {
                dialects: DialectFlags::from_dialect(user_dialect),
                ..Default::default()
            },
        );

        // Create a merged dictionary, using curated first.
        let mut merged_dict = MergedDictionary::new();
        merged_dict.add_dictionary(FstDictionary::curated());
        merged_dict.add_dictionary(std::sync::Arc::from(user_dict));
        assert!(merged_dict.contains_word_str("Calibre"));

        // No dialect issues should be found if the word from another dialect is in our user dictionary.
        assert_eq!(
            SpellCheck::new(merged_dict.clone(), user_dialect)
                .lint(&Document::new_markdown_default(
                    "I like to use the software Calibre.",
                    &merged_dict
                ))
                .len(),
            0,
            "Calibre is not part of the user's dialect!"
        );

        assert_eq!(
            SpellCheck::new(merged_dict.clone(), user_dialect)
                .lint(&Document::new_markdown_default(
                    "I like to use the spelling colour.",
                    &merged_dict
                ))
                .len(),
            1
        );
    }

    #[test]
    fn matt_is_allowed() {
        for dialect in Dialect::iter() {
            dbg!(dialect);
            assert_no_lints(
                "Matt is a great name.",
                SpellCheck::new(FstDictionary::curated(), dialect),
            );
        }
    }

    #[test]
    fn issue_2026() {
        assert_suggestion_result(
            "'Tere' is supposed to be 'There'",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "'There' is supposed to be 'There'",
        );

        assert_suggestion_result(
            "'fll' is supposed to be 'fill'",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "'fill' is supposed to be 'fill'",
        );
    }
    #[test]
    fn issue_2261() {
        assert_suggestion_result(
            "Generaly",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Generally",
        );
    }

    #[test]
    fn issue_5326_allows_this_ll() {
        assert_no_lints("I think this'll work.", test_linter());
        assert_no_lints("This'll be fun.", test_linter());
        assert_no_lints("This’ll be fun.", test_linter());
    }

    #[test]
    fn flag_prepone_in_non_indian_english() {
        assert_lint_count("We had to prepone the meeting", test_linter(), 1);
    }

    #[test]
    fn dont_flag_prepone_in_indian_english() {
        assert_no_lints(
            "We had to prepone the meeting",
            SpellCheck::new(FstDictionary::curated(), Dialect::Indian),
        );
    }

    #[test]
    fn dont_flag_certain_entries_with_multiple_case_variants_in_dict() {
        assert_no_lints("PR", test_linter());
        assert_no_lints("MB", test_linter());
        assert_no_lints("OS", test_linter()); // Issue #2585
    }

    #[test]
    fn allows_multiple_parenthetical_plural_s_markers() {
        assert_no_lints("Review the person(s) and document(s).", test_linter());
    }

    #[test]
    fn allows_uppercase_parenthetical_plural_s() {
        assert_no_lints("CONTACT THE PERSON(S).", test_linter());
    }

    #[test]
    fn still_flags_misspelled_word_before_parenthetical_plural_s() {
        assert_lint_count("Please ask each persson(s) to sign.", test_linter(), 1);
    }

    #[test]
    fn still_flags_parenthetical_s_without_preceding_word() {
        assert_lint_count("Please mark (s) on the form.", test_linter(), 1);
    }

    #[test]
    fn still_flags_spaced_parenthetical_s() {
        assert_lint_count("Please ask each person (s) to sign.", test_linter(), 1);
    }

    #[test]
    fn still_flags_longer_parenthetical_marker() {
        assert_lint_count("Please ask each person(ss) to sign.", test_linter(), 1);
    }

    // Tests that were previously in `spell/mod.rs`

    // Tests for dialect-specific misspelling patterns

    // is_ou_misspelling
    #[test]
    fn suggest_color_for_colour_lowercase() {
        assert_suggestion_result("colour", test_linter(), "color");
    }

    #[test]
    fn suggest_colour_for_color_lowercase() {
        assert_suggestion_result(
            "color",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "colour",
        );
    }

    // titlecase
    #[test]
    fn suggest_color_for_colour_titlecase() {
        assert_suggestion_result("Colour", test_linter(), "Color");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_colour_for_color_titlecase() {
        assert_suggestion_result(
            "Color",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Colour",
        );
    }

    // all-caps
    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_color_for_colour_all_caps() {
        assert_suggestion_result("COLOUR", test_linter(), "COLOR");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_colour_for_color_all_caps() {
        assert_suggestion_result(
            "COLOR",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "COLOUR",
        );
    }

    // is_cksz_misspelling

    // s/z as in realise/realize
    #[test]
    #[ignore = "both spellings are acceptable in UK, AU, and IN despite popular opinion"]
    fn suggest_realise_for_realize() {
        assert_suggestion_result(
            "realize",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "realise",
        );
    }

    #[test]
    fn suggest_realize_for_realise() {
        assert_suggestion_result("realise", test_linter(), "realize");
    }

    #[test]
    #[ignore = "both spellings are acceptable in UK, AU, and IN despite popular opinion"]
    fn suggest_realise_for_realize_titlecase() {
        assert_suggestion_result(
            "Realize",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Realise",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_realize_for_realise_titlecase() {
        assert_suggestion_result("Realise", test_linter(), "Realize");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_realise_for_realize_all_caps() {
        assert_suggestion_result(
            "REALIZE",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "REALISE",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_realize_for_realise_all_caps() {
        assert_suggestion_result("REALISE", test_linter(), "REALIZE");
    }

    // s/c as in defense/defence
    #[test]
    fn suggest_defence_for_defense() {
        assert_suggestion_result(
            "defense",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "defence",
        );
    }

    #[test]
    fn suggest_defense_for_defence() {
        assert_suggestion_result("defence", test_linter(), "defense");
    }

    #[test]
    fn suggest_defense_for_defence_titlecase() {
        assert_suggestion_result(
            "Defense",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Defence",
        );
    }

    #[test]
    fn suggest_defence_for_defense_titlecase() {
        assert_suggestion_result("Defence", test_linter(), "Defense");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_defense_for_defence_all_caps() {
        assert_suggestion_result(
            "DEFENSE",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "DEFENCE",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_defence_for_defense_all_caps() {
        assert_suggestion_result("DEFENCE", test_linter(), "DEFENSE");
    }

    // k/c as in skeptic/sceptic
    #[test]
    fn suggest_sceptic_for_skeptic() {
        assert_suggestion_result(
            "skeptic",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "sceptic",
        );
    }

    #[test]
    fn suggest_skeptic_for_sceptic() {
        assert_suggestion_result("sceptic", test_linter(), "skeptic");
    }

    #[test]
    fn suggest_sceptic_for_skeptic_titlecase() {
        assert_suggestion_result(
            "Skeptic",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Sceptic",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_skeptic_for_sceptic_titlecase() {
        assert_suggestion_result("Sceptic", test_linter(), "Skeptic");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_skeptic_for_sceptic_all_caps() {
        assert_suggestion_result(
            "SKEPTIC",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "SCEPTIC",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_sceptic_for_skeptic_all_caps() {
        assert_suggestion_result("SCEPTIC", test_linter(), "SKEPTIC");
    }

    // is_er_misspelling
    // as in meter/metre
    #[test]
    fn suggest_centimeter_for_centimetre() {
        assert_suggestion_result("centimetre", test_linter(), "centimeter");
    }

    #[test]
    fn suggest_centimetre_for_centimeter() {
        assert_suggestion_result(
            "centimeter",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "centimetre",
        );
    }

    #[test]
    fn suggest_centimeter_for_centimetre_titlecase() {
        assert_suggestion_result("Centimetre", test_linter(), "Centimeter");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_centimetre_for_centimeter_titlecase() {
        assert_suggestion_result(
            "Centimeter",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Centimetre",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_centimeter_for_centimetre_all_caps() {
        assert_suggestion_result("CENTIMETRE", test_linter(), "CENTIMETER");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_centimetre_for_centimeter_all_caps() {
        assert_suggestion_result(
            "CENTIMETER",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "CENTIMETRE",
        );
    }

    // is_ll_misspelling
    // as in traveller/traveler
    #[test]
    fn suggest_traveler_for_traveller() {
        assert_suggestion_result("traveller", test_linter(), "traveler");
    }

    #[test]
    fn suggest_traveller_for_traveler() {
        assert_suggestion_result(
            "traveler",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "traveller",
        );
    }

    #[test]
    fn suggest_traveler_for_traveller_titlecase() {
        assert_suggestion_result("Traveller", test_linter(), "Traveler");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_traveller_for_traveler_titlecase() {
        assert_suggestion_result(
            "Traveler",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "Traveller",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_traveler_for_traveller_all_caps() {
        assert_suggestion_result("TRAVELLER", test_linter(), "TRAVELER");
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_traveller_for_traveler_all_caps() {
        assert_suggestion_result(
            "TRAVELER",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "TRAVELLER",
        );
    }

    // is_ay_ey_misspelling
    // as in gray/grey

    #[test]
    fn suggest_grey_for_gray_in_non_american() {
        assert_suggestion_result(
            "I've got a gray cat.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "I've got a grey cat.",
        );
    }

    #[test]
    fn suggest_gray_for_grey_in_american() {
        assert_suggestion_result(
            "It's a greyscale photo.",
            test_linter(),
            "It's a grayscale photo.",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_grey_for_gray_in_non_american_titlecase() {
        assert_suggestion_result(
            "I've Got a Gray Cat.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "I've Got a Grey Cat.",
        );
    }

    #[test]
    fn suggest_gray_for_grey_in_american_titlecase() {
        assert_suggestion_result(
            "It's a Greyscale Photo.",
            test_linter(),
            "It's a Grayscale Photo.",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_grey_for_gray_in_non_american_all_caps() {
        assert_suggestion_result(
            "GRAY",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "GREY",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn suggest_gray_for_grey_in_american_all_caps() {
        assert_suggestion_result("GREY", test_linter(), "GRAY");
    }

    // Tests for non-dialectal misspelling patterns

    // is_ei_ie_misspelling
    #[test]
    fn fix_cheif_and_recieved() {
        assert_suggestion_result(
            "The cheif recieved a letter.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "The chief received a letter.",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn fix_cheif_and_recieved_titlecase() {
        assert_suggestion_result(
            "The Cheif Recieved a Letter.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "The Chief Received a Letter.",
        );
    }

    #[test]
    #[ignore = "known failure due to bug"]
    fn fix_cheif_and_recieved_all_caps() {
        assert_suggestion_result(
            "THE CHEIF RECIEVED A LETTER.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "THE CHEIF RECEIVED A LETTER.",
        );
    }

    #[test]
    fn fix_vs_apostrophe() {
        assert_suggestion_result(
            "v's",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "vs",
        );
    }

    #[test]
    fn fix_vs_typographical_apostrophe() {
        assert_suggestion_result(
            "v’s",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "vs",
        );
    }

    #[test]
    fn fix_childrens_missing_apostrophe() {
        assert_suggestion_result(
            "childrens",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
            "children's",
        );
    }

    #[test]
    fn allows_informal_laughter() {
        for source in ["hahah", "hahaha", "hahahah", "Hahahah", "HAHAHA"] {
            assert_no_lints(source, test_linter());
        }
    }

    #[test]
    fn allows_surveilled_and_surveilling() {
        assert_no_lints(
            "The suspect was closely surveilled by the agents.",
            test_linter(),
        );
        assert_no_lints("They were surveilling the premises.", test_linter());
        assert_no_lints(
            "The suspect was closely surveilled by the agents.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
        );
        assert_no_lints(
            "They were surveilling the premises.",
            SpellCheck::new(FstDictionary::curated(), Dialect::British),
        );
    }
}

#[cfg(test)]
mod test_context_ranking {
    use super::SpellCheck;
    use crate::linting::{Linter, Suggestion};
    use crate::spell::FstDictionary;
    use crate::{Dialect, Document};

    fn suggestions(text: &str) -> Vec<String> {
        SpellCheck::new(FstDictionary::curated(), Dialect::American)
            .lint(&Document::new_plain_english_curated(text))
            .into_iter()
            .next()
            .map(|lint| {
                lint.suggestions
                    .iter()
                    .map(|suggestion| match suggestion {
                        Suggestion::ReplaceWith(word) => word.iter().collect(),
                        _ => String::new(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn lowercase(words: &[String]) -> Vec<String> {
        words.iter().map(|word| word.to_lowercase()).collect()
    }

    #[cfg(feature = "context-ranking")]
    fn assert_first_suggestions(examples: &[(&str, &str)]) {
        let wrong: Vec<_> = examples
            .iter()
            .map(|(text, expected)| (*text, *expected, lowercase(&suggestions(text))))
            .filter(|(_, expected, found)| found.first().map(String::as_str) != Some(*expected))
            .collect();

        assert!(wrong.is_empty(), "wrong first suggestion: {wrong:#?}");
    }

    #[test]
    #[cfg(feature = "context-ranking")]
    fn context_picks_the_first_suggestion() {
        assert_first_suggestions(&[
            ("one two tree four fibe", "five"),
            ("one two three four fibe", "five"),
            ("The house caught fibe", "fire"),
            ("I wark at Automattic", "work"),
            ("The colors have a strong contrat", "contrast"),
            ("She drank a glass of waer", "water"),
            ("The teacher wrote on the boird", "board"),
            ("Add salt and peper to taste", "pepper"),
            ("Save the fike to your desktop", "file"),
            ("Please shut the winow", "window"),
            ("My whole bady hurts", "body"),
            ("The early bird catches the wrom", "worm"),
            ("It is raning outside today", "raining"),
            ("He told me a funny sotry", "story"),
            ("We need to sove this problem", "solve"),
        ]);
    }

    #[test]
    #[cfg(feature = "context-ranking")]
    fn the_same_typo_gets_the_word_that_fits_each_sentence() {
        assert_first_suggestions(&[
            ("We ate luch at noon", "lunch"),
            ("Good luch with the exam", "luck"),
            ("I will see you next weel", "week"),
            ("The car lost a front weel", "wheel"),
            ("People all over the worls", "world"),
            ("Say a few worls to the crowd", "words"),
            ("Please be quet in the library", "quiet"),
            ("He will quet his job tomorrow", "quit"),
            ("That story is ture", "true"),
            ("Ture left at the light", "turn"),
        ]);
    }

    #[test]
    #[cfg(feature = "context-ranking")]
    fn context_finds_words_beyond_the_spelling_top_three() {
        use crate::spell::spelling_candidates;

        let dictionary = FstDictionary::curated();
        let examples = [
            ("one two three four fibe", "fibe", "five"),
            ("I wark at Automattic", "wark", "work"),
            ("We ate luch at noon", "luch", "lunch"),
            ("The car lost a front weel", "weel", "wheel"),
            ("People all over the worls", "worls", "world"),
            ("She drank a glass of waer", "waer", "water"),
            ("My whole bady hurts", "bady", "body"),
        ];

        for (text, typo, expected) in examples {
            let typo: Vec<char> = typo.chars().collect();
            let spelling_top_three: Vec<String> =
                spelling_candidates(&typo, dictionary.as_ref(), Dialect::American, 3)
                    .into_iter()
                    .map(|(word, _)| word.iter().collect())
                    .collect();

            assert!(!spelling_top_three.iter().any(|word| word == expected));
            assert_eq!(suggestions(text)[0], expected, "{text}");
        }
    }

    #[test]
    #[cfg(feature = "context-ranking")]
    #[ignore = "The 64d table puts another word first in these sentences."]
    fn context_picks_the_first_suggestion_known_misses() {
        assert_first_suggestions(&[
            ("The fibe is corrupt", "file"),
            ("We wark to the park", "walk"),
            ("Legal reviewed the contrat", "contract"),
            ("Please pay the invoce", "invoice"),
            ("The bady cried all night", "baby"),
            ("He rode a hoyse across the field", "horse"),
            ("The fish swam in the lke", "lake"),
        ]);
    }

    #[test]
    #[cfg(not(feature = "context-ranking"))]
    fn without_the_feature_the_spelling_order_stays() {
        assert_eq!(
            suggestions("one two three four fibe"),
            ["fife", "file", "fine"]
        );
        assert_eq!(suggestions("We ate luch at noon"), ["lush", "lech", "luck"]);
    }

    #[test]
    fn no_surrounding_text_keeps_the_spelling_order() {
        assert_eq!(suggestions("fibe"), ["fife", "file", "fine"]);
    }

    #[test]
    fn the_previous_sentence_does_not_count() {
        assert_eq!(
            lowercase(&suggestions("One two three four. Fibe")),
            ["fife", "file", "fine"]
        );
    }

    #[test]
    fn there_are_at_most_three_suggestions() {
        for text in [
            "one two three four fibe",
            "We ate luch at noon",
            "The car lost a front weel",
            "It is raning outside today",
        ] {
            let found = suggestions(text);
            assert!(!found.is_empty() && found.len() <= 3, "{text}: {found:?}");
        }
    }

    #[test]
    fn valid_words_stay_unflagged() {
        assert!(suggestions("one two tree four five").is_empty());
    }

    #[test]
    fn a_capitalized_typo_gets_capitalized_suggestions() {
        assert!(
            suggestions("Fibe people came")
                .iter()
                .all(|word| word.starts_with(char::is_uppercase))
        );
    }
}
