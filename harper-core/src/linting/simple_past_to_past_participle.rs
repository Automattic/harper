use crate::{
    CharStringExt, Token,
    expr::{All, Expr, SequenceExpr},
    irregular_verbs::IrregularVerbs,
    linting::{
        ExprLinter, Lint, LintKind, Suggestion,
        expr_linter::{
            Chunk, followed_by_hyphen, followed_by_token, followed_by_word, preceded_by_word,
        },
    },
    patterns::{InflectionOfBe, WordSet},
};

/// Adverbs that often come between an auxiliary verb and the participle,
/// as in "have already gone" or "was never seen".
const ADVERBS: &[&str] = &[
    "already",
    "also",
    "always",
    "apparently",
    "actually",
    "clearly",
    "definitely",
    "even",
    "eventually",
    "ever",
    "finally",
    "just",
    "never",
    "not",
    "now",
    "obviously",
    "only",
    "originally",
    "previously",
    "probably",
    "really",
    "recently",
    "simply",
    "since",
    "still",
];

/// Forms of "be" that can start a passive, including negated ones.
const PASSIVE_BE: &[&str] = &[
    "be", "am", "is", "are", "was", "were", "been", "being", "isn't", "aren't", "wasn't",
    "weren't", "isnt", "arent", "wasnt", "werent",
];

/// Nouns that often introduce an instruction with a base form, as in "the plan is take it slow".
const INSTRUCTION_NOUNS: &[&str] = &[
    "advice",
    "aim",
    "answer",
    "approach",
    "choice",
    "fix",
    "goal",
    "idea",
    "instinct",
    "instruction",
    "job",
    "key",
    "move",
    "option",
    "plan",
    "point",
    "priority",
    "reaction",
    "recommendation",
    "response",
    "rule",
    "solution",
    "step",
    "strategy",
    "suggestion",
    "task",
    "thing",
    "thought",
    "trick",
    "way",
    "workaround",
];

/// Corrects simple past tense verbs to past participle after auxiliary verbs like "have" or "be".
pub struct SimplePastToPastParticiple {
    expr: All,
}

impl Default for SimplePastToPastParticiple {
    fn default() -> Self {
        let adverb = || SequenceExpr::word_set(ADVERBS).t_ws();

        Self {
            expr: All::new(vec![
                // positive: the general case
                Box::new(
                    SequenceExpr::any_of([
                        Box::new(
                            SequenceExpr::any_of([
                                // for perfect tenses
                                Box::new(WordSet::new(["have", "had", "has", "having"]))
                                    as Box<dyn Expr>,
                                // for passive voice
                                Box::new(InflectionOfBe::default()),
                                // pronoun + have contractions
                                Box::new(WordSet::new([
                                    "I've", "I'd", "we've", "we'd", "you've", "you'd", "he's",
                                    "he'd", "she's", "she'd", "it's", "it'd", "they've", "they'd",
                                ])),
                                // negated auxiliaries
                                Box::new(WordSet::new([
                                    "haven't", "hasn't", "hadn't", "isn't", "aren't", "wasn't",
                                    "weren't", "havent", "hasnt", "hadnt", "isnt", "arent",
                                    "wasnt", "werent",
                                ])),
                                // modal + have contractions
                                Box::new(WordSet::new([
                                    "could've",
                                    "would've",
                                    "should've",
                                    "might've",
                                    "must've",
                                    "couldve",
                                    "wouldve",
                                    "shouldve",
                                    "mightve",
                                    "mustve",
                                ])),
                            ])
                            .t_ws()
                            .then_optional(adverb())
                            .then_optional(adverb()),
                        ) as Box<dyn Expr>,
                        // pronoun + have contractions missing apostrophes
                        Box::new(
                            SequenceExpr::word_set([
                                "Ive", "Id", "weve", "wed", "youve", "youd", "hes", "hed", "shes",
                                "shed", "its", "itd", "theyve", "theyd",
                            ])
                            .t_ws(),
                        ),
                    ])
                    .then_kind_where(|kind| {
                        (kind.is_verb_simple_past_form() || kind.is_verb_lemma())
                            && !kind.is_verb_past_participle_form()
                    }),
                ),
                // negative: exceptions
                Box::new(SequenceExpr::unless(
                    SequenceExpr::aco("id")
                        .t_any()
                        .then_word_set(["came", "did", "went"]),
                )),
            ]),
        }
    }
}

impl SimplePastToPastParticiple {
    /// The participle for a simple past form, as in "have went" → "have gone".
    fn participle_for_simple_past(verb: &str) -> Option<String> {
        IrregularVerbs::curated()
            .get_past_participle_for_preterite(verb)
            .filter(|pp| !pp.eq_ignore_ascii_case(verb))
            .map(str::to_string)
    }

    /// The participle for a base form in a passive, as in "were send" → "were sent".
    fn participle_for_lemma(
        toks: &[Token],
        src: &[char],
        context: Option<(&[Token], &[Token])>,
    ) -> Option<String> {
        let aux = toks.first()?.get_str(src).to_lowercase();
        let verb_tok = toks.last()?;
        let verb = verb_tok.get_str(src);

        if !PASSIVE_BE.contains(&aux.as_str())
            || verb_tok.kind.is_verb_simple_past_form()
            || verb_tok.kind.is_adjective()
            // "lie" can mean "tell a lie", whose participle is "lied", not "lain".
            || verb.eq_ignore_ascii_case("lie")
        {
            return None;
        }

        // "All you need to do is give it a try" uses the base form on purpose.
        let after_do = preceded_by_word(context, |tok| {
            tok.get_ch(src)
                .eq_any_ignore_ascii_case_str(&["do", "does", "did", "doing", "done"])
        });

        if verb_tok
            .get_ch(src)
            .eq_any_ignore_ascii_case_str(&["fall", "spring"])
            && preceded_by_word(context, |tok| tok.get_ch(src).eq_str("season"))
        {
            return None;
        }

        // "The jobs were build failures" uses the base form as a noun.
        let ends_phrase = followed_by_word(context, |word| {
            word.kind.is_preposition()
                || word.kind.is_determiner()
                || word.kind.is_pronoun()
                || word.kind.is_adverb()
        }) || (followed_by_token(context, |tok| tok.kind.is_punctuation())
            && !followed_by_hyphen(context))
            || context.is_none_or(|(_, after)| after.is_empty());

        // "The plan is take it slow" uses the base form on purpose.
        let after_instruction = preceded_by_word(context, |tok| {
            tok.get_ch(src)
                .eq_any_ignore_ascii_case_str(INSTRUCTION_NOUNS)
        }) && !followed_by_word(context, |word| {
            word.get_ch(src).eq_any_ignore_ascii_case_str(&["to", "by"])
        });

        if after_do || after_instruction || !ends_phrase {
            return None;
        }

        IrregularVerbs::curated()
            .get_past_participle_for_lemma(&verb)
            .filter(|pp| !pp.eq_ignore_ascii_case(&verb))
            .map(str::to_string)
    }
}

impl ExprLinter for SimplePastToPastParticiple {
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
        let verb_tok = toks.last()?;
        if toks.len() < 3 || !verb_tok.kind.is_verb() {
            return None;
        }

        let verb = verb_tok.get_str(src);
        let aux = toks[0].get_str(src).to_lowercase();
        if PASSIVE_BE.contains(&aux.as_str()) || matches!(aux.as_str(), "he's" | "she's" | "it's") {
            if verb.eq_ignore_ascii_case("woke")
                && !followed_by_word(context, |word| {
                    word.get_ch(src).eq_any_ignore_ascii_case_str(&["up", "by"])
                })
            {
                return None;
            }
            if verb.eq_ignore_ascii_case("broke")
                && (toks.len() > 3 || aux.ends_with("n't") || aux.ends_with("nt"))
            {
                return None;
            }
            if toks.len() > 3
                && toks[toks.len() - 3].get_ch(src).eq_str("still")
                && preceded_by_word(context, |word| {
                    word.get_ch(src)
                        .eq_any_ignore_ascii_case_str(&["who", "which", "that"])
                })
                && followed_by_word(context, |word| {
                    word.kind.is_determiner() || word.kind.is_pronoun()
                })
            {
                return None;
            }
        }

        let (past_participle, message) = if let Some(pp) = Self::participle_for_simple_past(&verb) {
            let message = format!(
                "Use the past participle `{pp}` instead of `{verb}` when using compound tenses or passive voice."
            );
            (pp, message)
        } else {
            let pp = Self::participle_for_lemma(toks, src, context)?;
            let message =
                format!("Use the past participle `{pp}` instead of `{verb}` in the passive voice.");
            (pp, message)
        };

        Some(Lint {
            span: verb_tok.span,
            lint_kind: LintKind::Grammar,
            suggestions: vec![Suggestion::replace_with_match_case(
                past_participle.chars().collect(),
                verb_tok.get_ch(src),
            )],
            message,
            ..Default::default()
        })
    }

    fn description(&self) -> &str {
        "Corrects simple past tense and base form verbs to past participle after auxiliary verbs like \"have\" or \"be\"."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::pooled_linter::for_tests::create_test_pool;

    create_test_pool!(
        SimplePastToPastParticiple,
        SimplePastToPastParticiple,
        SimplePastToPastParticiple::default()
    );
    use super::SimplePastToPastParticiple;
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    // "Be" and "have"

    #[test]
    fn correct_have_went() {
        assert_suggestion_result(
            "I have went into the btle.py file and added a print statement in _connect()",
            test_linter(),
            "I have gone into the btle.py file and added a print statement in _connect()",
        );
    }

    #[test]
    fn correct_had_went() {
        assert_suggestion_result(
            "Not sure if TroLoos had went from Tasmota->minimal->Tasmota, or directly Minimal->Tasmota, but going ESPHome->Minimal->Tasmota is not possible",
            test_linter(),
            "Not sure if TroLoos had gone from Tasmota->minimal->Tasmota, or directly Minimal->Tasmota, but going ESPHome->Minimal->Tasmota is not possible",
        );
    }

    #[test]
    fn correct_having_went() {
        assert_suggestion_result(
            "Having went through the setup guidelines and picking react starter, running npm run watch results in an error",
            test_linter(),
            "Having gone through the setup guidelines and picking react starter, running npm run watch results in an error",
        );
    }

    #[test]
    fn correct_has_went() {
        assert_suggestion_result(
            "I would like to report that the package request which you are loading has went into maintenance mode.",
            test_linter(),
            "I would like to report that the package request which you are loading has gone into maintenance mode.",
        );
    }

    #[test]
    fn correct_have_wrote() {
        assert_suggestion_result(
            "and while people have wrote partial ImGuiStyle save and ...",
            test_linter(),
            "and while people have written partial ImGuiStyle save and ...",
        );
    }

    #[test]
    fn correct_has_came() {
        assert_suggestion_result(
            "and mail has came to a work account",
            test_linter(),
            "and mail has come to a work account",
        );
    }

    #[test]
    fn correct_have_took() {
        assert_suggestion_result(
            "The Keychain took longer than I'd like it to have took, but it still works",
            test_linter(),
            "The Keychain took longer than I'd like it to have taken, but it still works",
        );
    }

    #[test]
    fn correct_have_did() {
        assert_suggestion_result(
            "so I have did like below: cd ~/.pub-cache/hosted/pub.dev/",
            test_linter(),
            "so I have done like below: cd ~/.pub-cache/hosted/pub.dev/",
        );
    }

    #[test]
    fn correct_has_fell() {
        assert_suggestion_result(
            "ScopedHistory instance has fell out of scope ...",
            test_linter(),
            "ScopedHistory instance has fallen out of scope ...",
        );
    }

    #[test]
    fn correct_have_broke() {
        assert_suggestion_result(
            "PlanningEnitity to see the hard constraints that it may have broke",
            test_linter(),
            "PlanningEnitity to see the hard constraints that it may have broken",
        );
    }

    #[test]
    fn correct_had_began() {
        assert_suggestion_result(
            "I had began learning Android App development since Aug 2021",
            test_linter(),
            "I had begun learning Android App development since Aug 2021",
        );
    }

    #[test]
    fn correct_have_gave() {
        assert_suggestion_result(
            "I'm not aware we have gave up SM75, why are you asking this?",
            test_linter(),
            "I'm not aware we have given up SM75, why are you asking this?",
        );
    }

    #[test]
    fn correct_have_saw() {
        assert_suggestion_result(
            "I have saw that your paper has been accepted by JAIR",
            test_linter(),
            "I have seen that your paper has been accepted by JAIR",
        );
    }

    #[test]
    fn correct_have_spoke() {
        assert_suggestion_result(
            "so i may have spoke in error",
            test_linter(),
            "so i may have spoken in error",
        );
    }

    #[test]
    fn correct_has_became() {
        assert_suggestion_result(
            "but it has became failed after v2.6.1",
            test_linter(),
            "but it has become failed after v2.6.1",
        );
    }

    #[test]
    fn correct_have_knew() {
        assert_suggestion_result(
            "Oh, I have knew this. You can decrypted it in \"Assetstudio\".",
            test_linter(),
            "Oh, I have known this. You can decrypted it in \"Assetstudio\".",
        );
    }

    #[test]
    fn correct_have_drank() {
        assert_suggestion_result(
            "User should be able to see approximately how much water they have drank today",
            test_linter(),
            "User should be able to see approximately how much water they have drunk today",
        );
    }

    #[test]
    fn being_woke() {
        assert_suggestion_result(
            "and the containers will not being woke up until I execute a \"docker ps\"",
            test_linter(),
            "and the containers will not being woken up until I execute a \"docker ps\"",
        );
    }

    #[test]
    fn correct_has_flew() {
        assert_suggestion_result(
            "Well time has flew and I was quite busy but I remember this conversation so I am sharing this with you.",
            test_linter(),
            "Well time has flown and I was quite busy but I remember this conversation so I am sharing this with you.",
        );
    }

    #[test]
    fn correct_being_stole() {
        assert_suggestion_result(
            "any requests to obtain the hostname will return the hostname of the container being stole",
            test_linter(),
            "any requests to obtain the hostname will return the hostname of the container being stolen",
        );
    }

    #[test]
    fn correct_are_broke() {
        assert_suggestion_result(
            "They all worked wonderfully under 3.4.2 and all are broke under 3.5.1.",
            test_linter(),
            "They all worked wonderfully under 3.4.2 and all are broken under 3.5.1.",
        );
    }

    #[test]
    fn correct_were_gave() {
        assert_suggestion_result(
            "Some devices were gave up during a storm recently, but some are still the same as before.",
            test_linter(),
            "Some devices were given up during a storm recently, but some are still the same as before.",
        );
    }

    #[test]
    fn correct_be_saw() {
        assert_suggestion_result(
            "Currently, it's 14560/14550 for default mavlink RX/TX, which can be saw in wfb-cli .",
            test_linter(),
            "Currently, it's 14560/14550 for default mavlink RX/TX, which can be seen in wfb-cli .",
        );
    }

    #[test]
    fn correct_was_began() {
        assert_suggestion_result(
            "The initial intent, when v1alpha3 was began, was that almost all usages of InitConfiguration outside of kubeadm init code, could be easily replaced",
            test_linter(),
            "The initial intent, when v1alpha3 was begun, was that almost all usages of InitConfiguration outside of kubeadm init code, could be easily replaced",
        );
    }

    #[test]
    fn correct_was_gave() {
        assert_suggestion_result(
            "you will find the config file path was gave by -c argument",
            test_linter(),
            "you will find the config file path was given by -c argument",
        );
    }

    #[test]
    fn correct_be_began() {
        assert_suggestion_result(
            "Ticket requires something from design before it can be began.",
            test_linter(),
            "Ticket requires something from design before it can be begun.",
        );
    }

    #[test]
    fn correct_being_took() {
        assert_suggestion_result(
            "Dunno, I saw some old threads about port not being took into account in asw-sdk library but seems fixed on aws side.",
            test_linter(),
            "Dunno, I saw some old threads about port not being taken into account in asw-sdk library but seems fixed on aws side.",
        );
    }

    #[test]
    fn correct_are_took() {
        assert_suggestion_result(
            "In the example provided, TP53 and LMNB1 genes are took as seeds.",
            test_linter(),
            "In the example provided, TP53 and LMNB1 genes are taken as seeds.",
        );
    }

    // Contractions

    #[test]
    fn correct_ive_went() {
        assert_suggestion_result(
            "I've went through some tutorials and went back and forth with AI translating programs from one language to the other.",
            test_linter(),
            "I've gone through some tutorials and went back and forth with AI translating programs from one language to the other.",
        );
    }

    #[test]
    fn correct_ive_went_no_apostrophe() {
        assert_suggestion_result(
            "I've went thru all the steps to help fix this Virus issue and im locked up.",
            test_linter(),
            "I've gone thru all the steps to help fix this Virus issue and im locked up.",
        );
    }

    #[test]
    fn correct_id_did() {
        assert_suggestion_result(
            "I'd did a calibration after the FW update now.",
            test_linter(),
            "I'd done a calibration after the FW update now.",
        );
    }

    #[test]
    fn correct_weve_went() {
        assert_suggestion_result(
            "Thanks for the feedback, but the issue is no longer relevant since we've went with different approach.",
            test_linter(),
            "Thanks for the feedback, but the issue is no longer relevant since we've gone with different approach.",
        );
    }

    #[test]
    fn correct_wed_chose() {
        assert_suggestion_result(
            "whatever number we'd chose, only one tab will be allowed to run",
            test_linter(),
            "whatever number we'd chosen, only one tab will be allowed to run",
        );
    }

    #[test]
    fn correct_youve_wrote() {
        assert_suggestion_result(
            "I love this project, it's impressing how many refactoring you've wrote in a limited amount of time.",
            test_linter(),
            "I love this project, it's impressing how many refactoring you've written in a limited amount of time.",
        );
    }

    #[test]
    fn correct_youve_ran_no_apostrophe() {
        assert_suggestion_result(
            "after youve ran it, execute the file_mover.ps1 using powershell",
            test_linter(),
            "after youve run it, execute the file_mover.ps1 using powershell",
        );
    }

    #[test]
    fn correct_youd_wrote() {
        assert_suggestion_result(
            "When I saw you'd wrote a terminal emulator I had to try it and so far it's amazing.",
            test_linter(),
            "When I saw you'd written a terminal emulator I had to try it and so far it's amazing.",
        );
    }

    #[test]
    fn correct_its_broke() {
        assert_suggestion_result(
            "Not sure why it's broke for me but not for you.",
            test_linter(),
            "Not sure why it's broken for me but not for you.",
        );
    }

    #[test]
    fn correct_its_broke_no_apostrophe() {
        assert_suggestion_result(
            "Now its broke and won't do batch images (decoding error).",
            test_linter(),
            "Now its broken and won't do batch images (decoding error).",
        );
    }

    #[test]
    fn correct_theyve_broke() {
        assert_suggestion_result(
            "They've broke something again :D.",
            test_linter(),
            "They've broken something again :D.",
        );
    }

    #[test]
    fn correct_theyd_forgot() {
        assert_suggestion_result(
            "they found the process they'd forgot they were running",
            test_linter(),
            "they found the process they'd forgotten they were running",
        );
    }

    // Known exceptions

    #[test]
    fn dont_flag_being_woke() {
        assert_no_lints(
            "Being woke to gender discrimination is difficult",
            test_linter(),
        );
    }

    #[test]
    fn dont_flag_be_woke() {
        assert_no_lints(
            "So You Want To Be Woke. The path to becoming woke is hard",
            test_linter(),
        );
    }

    #[test]
    fn dont_flag_id_did() {
        assert_no_lints("Prop id did not match.", test_linter());
    }

    #[test]
    fn dont_flag_id_came() {
        assert_no_lints(
            "I'm a longtime user of UniFi and site ID came around after my account was established.",
            test_linter(),
        );
    }

    #[test]
    fn dont_flag_id_went() {
        assert_no_lints(
            "Could not determine debug ID went away after cleaning the dist/ before the build, so that's unrelated.",
            test_linter(),
        );
    }

    #[test]
    fn dont_flag_have_lost_issue_3011() {
        assert_no_lints("Elite Universities Have Lost Their Way", test_linter());
    }

    #[test]
    fn dont_flag_has_lost() {
        assert_no_lints("He has lost his keys.", test_linter());
    }

    #[test]
    fn alice() {
        assert_no_lints("it had struck her foot!", test_linter());
    }

    #[test]
    fn gatsby() {
        assert_no_lints(
            "the tuning-fork that had been struck upon a star",
            test_linter(),
        );
    }

    // Adverbs, negations and modal contractions

    #[test]
    fn correct_ive_already_ran_issue_5241() {
        assert_suggestion_result(
            "I've already ran into a snag on my desktop Linux test.",
            test_linter(),
            "I've already run into a snag on my desktop Linux test.",
        );
    }

    #[test]
    fn correct_have_never_saw() {
        assert_suggestion_result(
            "I have never saw anything like it.",
            test_linter(),
            "I have never seen anything like it.",
        );
    }

    #[test]
    fn correct_had_just_began() {
        assert_suggestion_result(
            "We had just began the meeting.",
            test_linter(),
            "We had just begun the meeting.",
        );
    }

    #[test]
    fn correct_has_since_became() {
        assert_suggestion_result(
            "It has since became a standard.",
            test_linter(),
            "It has since become a standard.",
        );
    }

    #[test]
    fn correct_was_never_took() {
        assert_suggestion_result(
            "The city was never took by force.",
            test_linter(),
            "The city was never taken by force.",
        );
    }

    #[test]
    fn correct_havent_even_saw() {
        assert_suggestion_result(
            "I haven't even saw the movie.",
            test_linter(),
            "I haven't even seen the movie.",
        );
    }

    #[test]
    fn correct_hasnt_ate() {
        assert_suggestion_result(
            "She hasn't ate since yesterday.",
            test_linter(),
            "She hasn't eaten since yesterday.",
        );
    }

    #[test]
    fn correct_could_have_contraction_went() {
        assert_suggestion_result(
            "They could've went home earlier.",
            test_linter(),
            "They could've gone home earlier.",
        );
    }

    #[test]
    fn correct_should_have_contraction_wrote() {
        assert_suggestion_result(
            "You should've wrote it down.",
            test_linter(),
            "You should've written it down.",
        );
    }

    // Base forms in the passive voice

    #[test]
    fn correct_were_send_issue_5016() {
        assert_suggestion_result(
            "I would still be using lockdown mode if the call notifications were send to my Apple Watch.",
            test_linter(),
            "I would still be using lockdown mode if the call notifications were sent to my Apple Watch.",
        );
    }

    #[test]
    fn correct_were_build_issue_4861() {
        assert_suggestion_result(
            "The houses were build with local stone.",
            test_linter(),
            "The houses were built with local stone.",
        );
    }

    #[test]
    fn correct_being_give_issue_4861() {
        assert_suggestion_result(
            "They ended up being give the honor of op code UD0.",
            test_linter(),
            "They ended up being given the honor of op code UD0.",
        );
    }

    #[test]
    fn correct_has_been_send() {
        assert_suggestion_result(
            "The letter has been send to the wrong address.",
            test_linter(),
            "The letter has been sent to the wrong address.",
        );
    }

    #[test]
    fn correct_was_build_at_end() {
        assert_suggestion_result(
            "The bridge was build.",
            test_linter(),
            "The bridge was built.",
        );
    }

    #[test]
    fn dont_flag_base_form_after_do() {
        assert_no_lints("All you need to do is give it a try.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_after_did() {
        assert_no_lints("What I did was give him the keys.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_as_noun() {
        assert_no_lints("The nightly jobs were build failures.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_after_plan() {
        assert_no_lints("The plan was find the leak first.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_after_thing() {
        assert_no_lints("The best thing is take a break.", test_linter());
    }

    #[test]
    fn dont_flag_adjective_light() {
        assert_no_lints("The room is light and airy.", test_linter());
    }

    #[test]
    fn dont_flag_adjective_mean() {
        assert_no_lints("That is mean of you.", test_linter());
    }

    #[test]
    fn dont_flag_not_broke() {
        assert_no_lints("I'm not broke, I just spent less.", test_linter());
    }

    #[test]
    fn dont_flag_always_broke() {
        assert_no_lints("We were always broke as students.", test_linter());
    }

    #[test]
    fn dont_flag_isnt_broke() {
        assert_no_lints("If it isn't broke, don't fix it.", test_linter());
    }

    #[test]
    fn dont_flag_there_saw() {
        assert_no_lints("The man who was there saw it.", test_linter());
    }

    #[test]
    fn dont_flag_id_just_went() {
        assert_no_lints("The ID just went away after cleaning.", test_linter());
    }

    #[test]
    fn dont_flag_show_and_tell() {
        assert_no_lints("It was show and tell at school.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_before_hyphen() {
        assert_no_lints("What we have is make-believe.", test_linter());
    }

    #[test]
    fn dont_flag_base_form_after_thought() {
        assert_no_lints("My first thought was go home.", test_linter());
    }

    #[test]
    fn dont_flag_fall_as_a_season() {
        assert_no_lints("My favorite season is fall.", test_linter());
    }

    #[test]
    fn dont_flag_spring_as_a_season() {
        assert_no_lints("My favorite season is spring.", test_linter());
    }

    #[test]
    fn dont_flag_still_as_a_predicate_adjective() {
        assert_no_lints("The people who were still saw the bird.", test_linter());
    }

    #[test]
    fn dont_flag_woke_after_negated_be() {
        assert_no_lints("He isn't woke.", test_linter());
    }

    #[test]
    fn dont_flag_woke_after_an_adverb() {
        assert_no_lints("They are always woke.", test_linter());
    }

    #[test]
    fn dont_flag_broke_after_contracted_be() {
        assert_no_lints("He's always broke.", test_linter());
    }

    #[test]
    fn correct_woke_in_the_perfect() {
        assert_suggestion_result(
            "They have already woke up.",
            test_linter(),
            "They have already woken up.",
        );
    }

    #[test]
    fn correct_still_saw_in_the_passive() {
        assert_suggestion_result(
            "The visitors who were still saw by the guard left.",
            test_linter(),
            "The visitors who were still seen by the guard left.",
        );
    }

    #[test]
    fn correct_have_already_broke() {
        assert_suggestion_result(
            "I have already broke the glass.",
            test_linter(),
            "I have already broken the glass.",
        );
    }

    #[test]
    fn correct_passive_with_plan_as_subject() {
        assert_suggestion_result(
            "The plan was send to the team.",
            test_linter(),
            "The plan was sent to the team.",
        );
    }

    #[test]
    fn correct_passive_after_do_in_another_clause() {
        assert_suggestion_result(
            "How do we know the letter was send?",
            test_linter(),
            "How do we know the letter was sent?",
        );
    }
}
