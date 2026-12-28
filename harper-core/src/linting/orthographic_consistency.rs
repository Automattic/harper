use crate::capitalization::{Capitals, NameAtSentenceStart, Why, judge_word, starts_heading};
use crate::spell::Dictionary;
use crate::{Document, OrthFlags, Token, TokenStringExt};

use super::{Lint, LintKind, Linter, Suggestion};

/// Holds every word to capitals that one of its dictionary spellings explains.
///
/// [`crate::capitalization`] decides what is explained. This rule reports the rest.
pub struct OrthographicConsistency<T: Dictionary> {
    dictionary: T,
    names: NameAtSentenceStart,
}

impl<T: Dictionary> OrthographicConsistency<T> {
    /// Names such as `npm` and `iPhone` keep their spelling at the start of a sentence.
    pub fn new(dictionary: T) -> Self {
        Self {
            dictionary,
            names: NameAtSentenceStart::AsSpelled,
        }
    }

    /// Names such as `npm` and `iPhone` take a capital at the start of a sentence.
    pub fn new_capitalizing_sentences(dictionary: T) -> Self {
        Self {
            dictionary,
            names: NameAtSentenceStart::Capitalized,
        }
    }
}

fn next_to_hyphen(tokens: &[Token], index: usize) -> bool {
    let hyphen = |tok: Option<&Token>| tok.is_some_and(|tok| tok.kind.is_hyphen());

    hyphen(index.checked_sub(1).and_then(|i| tokens.get(i))) || hyphen(tokens.get(index + 1))
}

/// The spelling that [`OrthographicConsistency`] corrects the word at `index` to, and why, if
/// the word's capitals are wrong.
///
/// `SpellCheck` asks this too, before it leaves a word to this rule.
pub fn wrong_capitals<D: Dictionary + ?Sized>(
    tokens: &[Token],
    source: &[char],
    index: usize,
    dictionary: &D,
    names: NameAtSentenceStart,
) -> Option<(Vec<char>, Why)> {
    if next_to_hyphen(tokens, index) {
        return None;
    }

    // The title case rule decides how a name that starts a heading is written.
    let names = if starts_heading(tokens, source, index) {
        NameAtSentenceStart::Either
    } else {
        names
    };

    match judge_word(tokens, source, index, dictionary, names)? {
        Capitals::Wrong(spelling, why) => Some((spelling, why)),
        _ => None,
    }
}

impl<T: Dictionary> Linter for OrthographicConsistency<T> {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let tokens = document.get_tokens();
        let source = document.get_source();
        let mut lints = Vec::new();

        for index in document.iter_word_indices() {
            let Some((spelling, why)) =
                wrong_capitals(tokens, source, index, &self.dictionary, self.names)
            else {
                continue;
            };

            let word = &tokens[index];
            let written = word.get_ch(source);

            // Keep the apostrophes the writer chose.
            let suggestion: Vec<char> = spelling
                .iter()
                .zip(written)
                .map(|(want, have)| if want.is_alphabetic() { *want } else { *have })
                .collect();

            let shown: String = spelling.iter().collect();
            let wanted = OrthFlags::from_letters(&spelling);
            let lowercase_written = written.iter().all(|c| !c.is_uppercase());

            let (message, priority) = match why {
                Why::SentenceStart => (
                    "This name starts a sentence, so it takes a capital letter.".to_owned(),
                    31,
                ),
                Why::LowercaseName => (format!("The dictionary spells this name `{shown}`."), 31),
                Why::DoubleCapital => (
                    format!("Did you mean `{shown}`? Only the first letter should be capitalized."),
                    31,
                ),
                Why::Spelling if wanted.contains(OrthFlags::ALLCAPS) => (
                    "This word's canonical spelling is all-caps.".to_owned(),
                    // Two-letter matches are often typos (`ot` for `to`), so `SpellCheck` should win.
                    if written.len() > 2 { 31 } else { 127 },
                ),
                Why::Spelling if wanted.contains(OrthFlags::TITLECASE) && lowercase_written => (
                    format!("The canonical dictionary spelling is title case: `{shown}`."),
                    // A lowercase word that is only a name may be a typo for another word
                    // (`avery` for `very`). `SpellCheck` reports it when another word fits
                    // better, and should win then.
                    127,
                ),
                Why::Spelling => (
                    format!("The canonical dictionary spelling is `{shown}`."),
                    31,
                ),
            };

            lints.push(Lint {
                span: word.span,
                lint_kind: LintKind::Capitalization,
                suggestions: vec![Suggestion::ReplaceWith(suggestion)],
                message,
                priority,
            });
        }

        lints
    }

    fn description(&self) -> &str {
        "Ensures word casing matches the dictionary's canonical orthography."
    }
}

#[cfg(test)]
mod tests {
    use crate::Dialect;
    use crate::linting::LintGroup;
    use crate::linting::tests::{
        assert_first_suggestion_result, assert_good_and_bad_suggestions, assert_lint_count,
        assert_no_lints, assert_suggestion_count, assert_suggestion_result,
    };
    use crate::spell::FstDictionary;

    use super::OrthographicConsistency;

    fn curated_linter() -> LintGroup {
        LintGroup::new_curated(FstDictionary::curated(), Dialect::American)
    }

    #[test]
    fn lowercase_bbc_beats_spell_check() {
        assert_suggestion_result(
            "The bbc reported it.",
            curated_linter(),
            "The BBC reported it.",
        );
    }

    #[test]
    fn title_case_bbc_beats_spell_check() {
        assert_suggestion_result(
            "The Bbc reported it.",
            curated_linter(),
            "The BBC reported it.",
        );
    }

    #[test]
    fn lowercase_html_beats_spell_check() {
        assert_suggestion_result(
            "Validate the html first.",
            curated_linter(),
            "Validate the HTML first.",
        );
    }

    #[test]
    fn lowercase_nhs_beats_spell_check() {
        assert_suggestion_result(
            "The nhs is very busy.",
            curated_linter(),
            "The NHS is very busy.",
        );
    }

    #[test]
    fn two_letter_typo_stays_with_spell_check() {
        assert_suggestion_result(
            "We went ot the shop.",
            curated_linter(),
            "We went out the shop.",
        );
    }

    #[test]
    fn a_name_without_its_capital_gets_one_suggestion() {
        for (text, fixed) in [
            ("We went to paris last year.", "We went to Paris last year."),
            (
                "I have lived in london for ten years.",
                "I have lived in London for ten years.",
            ),
            (
                "I will see you on monday at the office.",
                "I will see you on Monday at the office.",
            ),
            (
                "She speaks english at home with her children.",
                "She speaks English at home with her children.",
            ),
            (
                "The team at microsoft shipped it last week.",
                "The team at Microsoft shipped it last week.",
            ),
            (
                "They are a company based in boston.",
                "They are a company based in Boston.",
            ),
            (
                "He lives in america with his family.",
                "He lives in America with his family.",
            ),
        ] {
            assert_lint_count(text, curated_linter(), 1);
            assert_suggestion_count(text, curated_linter(), 1);
            assert_suggestion_result(text, curated_linter(), fixed);
        }
    }

    // Issue 5225.
    #[test]
    fn a_typo_that_is_also_a_name_stays_with_spell_check() {
        assert_first_suggestion_result(
            "Many people have worked avery hard for years.",
            curated_linter(),
            "Many people have worked very hard for years.",
        );
        assert_first_suggestion_result(
            "She has ben working on it for weeks.",
            curated_linter(),
            "She has been working on it for weeks.",
        );
    }

    // `us`, `who` and `it` are common words, even though `US`, `WHO` and `IT` are also dictionary
    // entries, so they shouldn't be changed to all-caps.
    #[test]
    fn dont_capitalize_common_words_that_match_acronyms() {
        assert_no_lints(
            "They told us who it was.",
            OrthographicConsistency::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn nasa_should_be_all_caps() {
        assert_suggestion_result(
            "Nasa is a governmental institution.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "NASA is a governmental institution.",
        );
    }

    #[test]
    fn ikea_should_be_all_caps() {
        assert_suggestion_result(
            "Ikea operates a vast retail network.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "IKEA operates a vast retail network.",
        );
    }

    #[test]
    fn nato_should_be_all_caps() {
        assert_suggestion_result(
            "Nato is a military alliance.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "NATO is a military alliance.",
        );
    }

    #[test]
    fn fbi_should_be_all_caps() {
        assert_suggestion_result(
            "Fbi investigates federal crimes.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "FBI investigates federal crimes.",
        );
    }

    #[test]
    fn cia_should_be_all_caps() {
        assert_suggestion_result(
            "Cia gathers intelligence.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "CIA gathers intelligence.",
        );
    }

    #[test]
    fn hiv_should_be_all_caps() {
        assert_suggestion_result(
            "Hiv is a virus.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "HIV is a virus.",
        );
    }

    #[test]
    fn dna_should_be_all_caps() {
        assert_suggestion_result(
            "Dna carries genetic information.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "DNA carries genetic information.",
        );
    }

    #[test]
    fn rna_should_be_all_caps() {
        assert_suggestion_result(
            "Rna participates in protein synthesis.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "RNA participates in protein synthesis.",
        );
    }

    #[test]
    fn cpu_should_be_all_caps() {
        assert_suggestion_result(
            "Cpu executes instructions.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "CPU executes instructions.",
        );
    }

    #[test]
    fn gpu_should_be_all_caps() {
        assert_suggestion_result(
            "Gpu accelerates graphics.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "GPU accelerates graphics.",
        );
    }

    #[test]
    fn html_should_be_all_caps() {
        assert_suggestion_result(
            "Html structures web documents.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "HTML structures web documents.",
        );
    }

    #[test]
    fn url_should_be_all_caps() {
        assert_suggestion_result(
            "Url identifies a resource.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "URL identifies a resource.",
        );
    }

    #[test]
    fn faq_should_be_all_caps() {
        assert_suggestion_result(
            "Faq answers common questions.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "FAQ answers common questions.",
        );
    }

    #[test]
    fn linkedin_should_use_canonical_case() {
        assert_suggestion_result(
            "I updated my linkedin profile yesterday.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "I updated my LinkedIn profile yesterday.",
        );
    }

    #[test]
    fn wordpress_should_use_canonical_case() {
        assert_suggestion_result(
            "She writes daily on her wordpress blog.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "She writes daily on her WordPress blog.",
        );
    }

    #[test]
    fn iphone_should_use_canonical_case() {
        assert_suggestion_result(
            "She bought a new iphone last week.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "She bought a new iPhone last week.",
        );
    }

    #[test]
    fn ipad_should_use_canonical_case() {
        assert_suggestion_result(
            "He reads on his ipad every morning.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "He reads on his iPad every morning.",
        );
    }

    #[test]
    fn ipod_should_use_canonical_case() {
        assert_suggestion_result(
            "She still listens to her ipod on long flights.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "She still listens to her iPod on long flights.",
        );
    }

    #[test]
    fn imac_should_use_canonical_case() {
        assert_suggestion_result(
            "She edits photos on her imac at home.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "She edits photos on her iMac at home.",
        );
    }

    #[test]
    fn itunes_should_use_canonical_case() {
        assert_suggestion_result(
            "She bought the album on itunes years ago.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "She bought the album on iTunes years ago.",
        );
    }

    #[test]
    fn pdf_should_be_all_caps() {
        assert_suggestion_result(
            "Pdf preserves formatting.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "PDF preserves formatting.",
        );
    }

    #[test]
    fn ceo_should_be_all_caps() {
        assert_suggestion_result(
            "Our Ceo approved the budget.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "Our CEO approved the budget.",
        );
    }

    #[test]
    fn cfo_should_be_all_caps() {
        assert_suggestion_result(
            "The Cfo presented the report.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "The CFO presented the report.",
        );
    }

    #[test]
    fn hr_should_be_all_caps() {
        assert_suggestion_result(
            "The Hr team scheduled interviews.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "The HR team scheduled interviews.",
        );
    }

    #[test]
    fn ai_should_be_all_caps() {
        assert_suggestion_result(
            "Ai enables new capabilities.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "AI enables new capabilities.",
        );
    }

    #[test]
    fn ufo_should_be_all_caps() {
        assert_suggestion_result(
            "Ufo sightings provoke debate.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "UFO sightings provoke debate.",
        );
    }

    #[test]
    fn markdown_should_be_caps() {
        assert_suggestion_result(
            "I adore markdown.",
            OrthographicConsistency::new(FstDictionary::curated()),
            "I adore Markdown.",
        );
    }

    #[test]
    fn canonical_forms_should_not_be_flagged() {
        let sentences = [
            "NASA is a governmental institution.",
            "IKEA operates a vast retail network.",
            "LEGO bricks encourage creativity.",
            "NATO is a military alliance.",
            "FBI investigates federal crimes.",
            "CIA gathers intelligence.",
            "HIV is a virus.",
            "DNA carries genetic information.",
            "RNA participates in protein synthesis.",
            "CPU executes instructions.",
            "GPU accelerates graphics.",
            "HTML structures web documents.",
            "URL identifies a resource.",
            "FAQ answers common questions.",
            "I updated my LinkedIn profile yesterday.",
            "She writes daily on her WordPress blog.",
            "PDF preserves formatting.",
            "Our CEO approved the budget.",
            "The CFO presented the report.",
            "The HR team scheduled interviews.",
            "AI enables new capabilities.",
            "UFO sightings provoke debate.",
            "I adore Markdown.",
        ];

        for sentence in sentences {
            assert_no_lints(
                sentence,
                OrthographicConsistency::new(FstDictionary::curated()),
            );
        }
    }

    #[test]
    fn corrects_accidental_double_initial_capitals() {
        for (input, expected) in [
            ("THe", "The"),
            ("LIzard", "Lizard"),
            ("DOor", "Door"),
            ("THe lizard opened the door.", "The lizard opened the door."),
            ("A LIzard opened the door.", "A Lizard opened the door."),
            ("Open the DOor.", "Open the Door."),
            ("\"THe\"", "\"The\""),
            ("LIzard!", "Lizard!"),
            ("DOor?", "Door?"),
            ("THe, DOor", "The, Door"),
            ("THe\nLIzard", "The\nLizard"),
            ("THe\tDOor", "The\tDoor"),
            ("HEllo", "Hello"),
            ("WOrld", "World"),
            ("ENgland", "England"),
        ] {
            assert_suggestion_result(
                input,
                OrthographicConsistency::new(FstDictionary::curated()),
                expected,
            );
        }
    }

    #[test]
    fn preserves_other_casing_and_unknown_words() {
        for input in [
            "The lizard opened the door.",
            "Lizard Door",
            "THE LIZARD DOOR",
            "NASA",
            "iPhone",
            "LinkedIn",
            "WordPress",
            "macOS",
            "YouTube",
            "DO",
            "PR",
            "QZxqzq",
            "tHe",
            "lIzard",
            "DOOr",
            "THe-like",
            "pre-DOor",
        ] {
            assert_no_lints(
                input,
                OrthographicConsistency::new(FstDictionary::curated()),
            );
        }
    }

    #[test]
    fn allows_news() {
        assert_no_lints(
            "This is the best part of the news broadcast.",
            OrthographicConsistency::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn allows_issue_2465() {
        assert_no_lints(
            "The post’s problem was not in its complexity.",
            OrthographicConsistency::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn no_improper_suggestion_for_macos() {
        assert_good_and_bad_suggestions(
            "MacOS",
            OrthographicConsistency::new(FstDictionary::curated()),
            &["macOS"],
            &["MacOS"],
        );
    }

    #[test]
    fn accept_case_variants() {
        // At the time of writing this test, "Pr" (despite being a word in the curated dictionary)
        // would be linted for the supposed reason of the canonical spelling being "PR".
        // Since both words are in the curated dictionary, neither should be linted.
        assert_no_lints(
            "Pr PR",
            OrthographicConsistency::new(FstDictionary::curated()),
        );
        assert_no_lints(
            "Apr APR",
            OrthographicConsistency::new(FstDictionary::curated()),
        ); // https://github.com/Automattic/harper/issues/3080
        assert_no_lints(
            "install.md",
            OrthographicConsistency::new(FstDictionary::curated()),
        ); // https://github.com/Automattic/harper/issues/3073
    }

    #[test]
    #[ignore = "Words with multiple known orthographic variants are not currently supported"]
    fn dont_accept_undefined_case_variants() {
        // "pr" isn't defined in the dictionary, so it should be linted.
        assert_lint_count(
            "pr",
            OrthographicConsistency::new(FstDictionary::curated()),
            1,
        );
    }

    #[test]
    fn lets_confusion_description() {
        assert_no_lints(
            "It's often hard to determine where the subject should go with the word `let`. This rule attempts to find common errors with redundancy and contractions that may lead to confusion for readers.",
            OrthographicConsistency::new(FstDictionary::curated()),
        )
    }

    mod with_a_writers_dictionaries {
        use std::sync::Arc;

        use super::super::OrthographicConsistency;
        use crate::linting::tests::{assert_no_lints, assert_suggestion_result};
        use crate::spell::{FstDictionary, MergedDictionary, MutableDictionary};
        use crate::{Dialect, DictWordMetadata, linting::LintGroup};

        /// Harper's dictionary, a Weirpack's flagged entries and a personal word list.
        fn dictionary() -> Arc<MergedDictionary> {
            let pack = MutableDictionary::from_rune_files(
                "5\nZorvath/Og\nZorPay/Og\nqpkg/Og\nskrell/NSg\nBill/Og\n",
                include_str!("../../annotations.json"),
            )
            .unwrap();

            let mut personal = MutableDictionary::new();
            for word in ["Brindlemoor", "ikea", "al"] {
                personal.append_word_str(word, DictWordMetadata::default());
            }

            let mut merged = MergedDictionary::new();
            merged.add_dictionary(FstDictionary::curated());
            merged.add_dictionary(Arc::new(pack));
            merged.add_dictionary(Arc::new(personal));
            Arc::new(merged)
        }

        fn as_spelled() -> OrthographicConsistency<Arc<MergedDictionary>> {
            OrthographicConsistency::new(dictionary())
        }

        fn capitalizing() -> OrthographicConsistency<Arc<MergedDictionary>> {
            OrthographicConsistency::new_capitalizing_sentences(dictionary())
        }

        fn whole_harper() -> LintGroup {
            LintGroup::new_curated(dictionary(), Dialect::American)
        }

        #[test]
        fn corrects_a_packs_names() {
            for text in [
                "We paid with zorpay at the gate.",
                "We paid with Zorpay at the gate.",
                "We paid with ZORPAY at the gate.",
            ] {
                assert_suggestion_result(text, whole_harper(), "We paid with ZorPay at the gate.");
            }
            assert_suggestion_result(
                "We met ZORVATH at the gate.",
                whole_harper(),
                "We met Zorvath at the gate.",
            );
        }

        #[test]
        fn a_personal_entry_adds_a_spelling() {
            // Issues 2156 and 4473.
            assert_no_lints("The poet was called al Ghazal.", as_spelled());
            assert_no_lints("We bought it at ikea and at IKEA.", as_spelled());
            assert_suggestion_result(
                "We walked to BRINDLEMOOR in the rain.",
                as_spelled(),
                "We walked to Brindlemoor in the rain.",
            );
        }

        #[test]
        fn holds_lowercase_names_inside_a_sentence() {
            for linter in [as_spelled, capitalizing] {
                assert_suggestion_result(
                    "Then install Qpkg on the server.",
                    linter(),
                    "Then install qpkg on the server.",
                );
                assert_suggestion_result(
                    "Then start TMUX on the server.",
                    linter(),
                    "Then start tmux on the server.",
                );
                assert_suggestion_result(
                    "We ran Qpkg’s installer on the server.",
                    linter(),
                    "We ran qpkg’s installer on the server.",
                );
                assert_no_lints("Then install qpkg and tmux on the iPhone.", linter());
            }
        }

        #[test]
        fn leaves_ordinary_words_and_words_with_two_spellings() {
            for linter in [as_spelled, capitalizing] {
                assert_no_lints("Please pay the bill before Bill leaves.", linter());
                assert_no_lints("The moon is bright, and the Moon is far.", linter());
                assert_no_lints("The Skrell live here, and a skrell is tall.", linter());
                assert_no_lints("Git is a tool. The Cathedral stands on Earth.", linter());
                assert_no_lints("They will march in March, I said NO.", linter());
            }
        }

        #[test]
        fn names_as_spelled_at_a_sentence_start() {
            assert_no_lints("It works. qpkg is installed on the server.", as_spelled());
            assert_no_lints("It works. iPhone sales rose again.", as_spelled());
            assert_suggestion_result(
                "It works. Qpkg is installed on the server.",
                as_spelled(),
                "It works. qpkg is installed on the server.",
            );
            assert_suggestion_result(
                "It works. IPhone sales rose again.",
                as_spelled(),
                "It works. iPhone sales rose again.",
            );
        }

        #[test]
        fn names_capitalized_at_a_sentence_start() {
            assert_no_lints("It works. Qpkg is installed on the server.", capitalizing());
            assert_no_lints("It works. IPhone sales rose again.", capitalizing());
            assert_suggestion_result(
                "It works. qpkg is installed on the server.",
                capitalizing(),
                "It works. Qpkg is installed on the server.",
            );
            assert_suggestion_result(
                "It works. iPhone sales rose again.",
                capitalizing(),
                "It works. IPhone sales rose again.",
            );
            assert_suggestion_result(
                "It works, and IPhone sales rose again.",
                capitalizing(),
                "It works, and iPhone sales rose again.",
            );
        }

        #[test]
        fn capitalizing_leaves_places_that_style_decides() {
            for text in [
                "One tool matters: qpkg does the rest.",
                "One tool matters: Qpkg does the rest.",
                "qpkg install",
                "Qpkg install",
                "He said, “qpkg is down again.”",
                "He said, “Qpkg is down again.”",
            ] {
                assert_no_lints(text, capitalizing());
            }
        }

        #[test]
        fn leaves_lines_in_capitals() {
            assert_no_lints("WE WENT TO PARIS WITH AN IPHONE.", whole_harper());
            assert_no_lints("WE WENT TO PARIS WITH ZORVATH.", as_spelled());
        }

        #[test]
        fn the_whole_of_harper_agrees_at_sentence_starts() {
            // No rule asks for the capital that another rule removes.
            for text in [
                "It was late. tmux was the topic of a long talk yesterday.",
                "It was late. iPhone sales were the topic of a long talk yesterday.",
                "It was late. March was the topic of a long talk yesterday.",
            ] {
                assert_no_lints(text, whole_harper());
            }
            assert_suggestion_result(
                "It was late. march was the topic of a long talk yesterday.",
                whole_harper(),
                "It was late. March was the topic of a long talk yesterday.",
            );
        }
    }
}
