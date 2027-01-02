use crate::expr::{Expr, SequenceExpr};
use crate::linting::expr_linter::Chunk;
use crate::linting::{ExprLinter, LintKind, Suggestion};
use crate::patterns::{NominalPhrase, WordSet};
use crate::token_string_ext::TokenStringExt;
use crate::{CharStringExt, Lint, Token};

pub struct IfWouldve {
    expr: SequenceExpr,
}

impl Default for IfWouldve {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::aco("if")
                .t_ws()
                .then(NominalPhrase)
                .t_ws()
                .then_any_of([
                    Box::new(
                        SequenceExpr::word_set(["would", "had"])
                            .t_ws()
                            .then_word_set(["have", "of"]),
                    ) as Box<dyn Expr>,
                    Box::new(WordSet::new(["would've", "wouldve", "had've", "hadve"])),
                ])
                .t_ws()
                .then_verb_past_participle_form(),
        }
    }
}

impl IfWouldve {
    /// Returns `true` when the tokens immediately before `if` introduce an
    /// indirect polar question (where `if` means `whether`), such as
    /// `"I'm not sure if..."`, `"I don't know if..."`, or `"She asked me if..."`.
    /// In those clauses, `would have` is standard English rather than a
    /// counterfactual conditional error.
    fn is_indirect_question(before: &[Token], src: &[char]) -> bool {
        let mut words = before.iter().rev().filter(|tok| !tok.kind.is_whitespace());

        let Some(mut last) = words.next() else {
            return false;
        };
        if !last.kind.is_word() {
            return false;
        }

        // Allow a trailing "yet" right before "if" (e.g. "I'm not sure yet if...").
        if last.get_ch(src).eq_any_ignore_ascii_case_str(&["yet"]) {
            let Some(prev) = words.next() else {
                return false;
            };
            if !prev.kind.is_word() {
                return false;
            }
            last = prev;
        }

        let last_ch = last.get_ch(src);

        const INTERROGATIVE_PREDICATES: &[&str] = &[
            "sure",
            "unsure",
            "certain",
            "uncertain",
            "clear",
            "unclear",
            "curious",
            "doubtful",
            "skeptical",
            "sceptical",
            "convinced",
            "positive",
            "confident",
            "aware",
            "unaware",
            "know",
            "knows",
            "knew",
            "known",
            "knowing",
            "wonder",
            "wonders",
            "wondered",
            "wondering",
            "ask",
            "asks",
            "asked",
            "asking",
            "see",
            "sees",
            "saw",
            "seen",
            "seeing",
            "check",
            "checks",
            "checked",
            "checking",
            "doubt",
            "doubts",
            "doubted",
            "doubting",
            "question",
            "questions",
            "questioned",
            "questioning",
            "tell",
            "tells",
            "told",
            "telling",
            "decide",
            "decides",
            "decided",
            "deciding",
            "determine",
            "determines",
            "determined",
            "determining",
            "verify",
            "verifies",
            "verified",
            "verifying",
            "confirm",
            "confirms",
            "confirmed",
            "confirming",
            "test",
            "tests",
            "tested",
            "testing",
            "care",
            "cares",
            "cared",
            "caring",
            "matter",
            "matters",
            "mattered",
            "mattering",
            "forget",
            "forgets",
            "forgot",
            "forgotten",
            "forgetting",
            "remember",
            "remembers",
            "remembered",
            "remembering",
            "recall",
            "recalls",
            "recalled",
            "recalling",
            "inquire",
            "inquires",
            "inquired",
            "inquiring",
            "enquire",
            "enquires",
            "enquired",
            "enquiring",
        ];

        if last_ch.eq_any_ignore_ascii_case_str(INTERROGATIVE_PREDICATES) {
            return true;
        }

        let Some(prev) = words.next() else {
            return false;
        };
        if !prev.kind.is_word() {
            return false;
        }
        let prev_ch = prev.get_ch(src);

        if last_ch.eq_any_ignore_ascii_case_str(&["out"])
            && prev_ch.eq_any_ignore_ascii_case_str(&[
                "find", "finds", "found", "finding", "figure", "figures", "figured", "figuring",
                "work", "works", "worked", "working",
            ])
        {
            return true;
        }

        if last_ch.eq_any_ignore_ascii_case_str(&["on"])
            && prev_ch.eq_any_ignore_ascii_case_str(&["depend", "depends", "depended", "depending"])
        {
            return true;
        }

        if last_ch.eq_any_ignore_ascii_case_str(&["idea", "clue"])
            && prev_ch.eq_any_ignore_ascii_case_str(&["no", "any"])
        {
            return true;
        }

        if last_ch.eq_any_ignore_ascii_case_str(&[
            "me", "us", "you", "him", "her", "them", "someone", "anyone", "everyone",
        ]) && prev_ch.eq_any_ignore_ascii_case_str(&[
            "ask",
            "asks",
            "asked",
            "asking",
            "tell",
            "tells",
            "told",
            "telling",
            "inform",
            "informs",
            "informed",
            "informing",
            "notify",
            "notifies",
            "notified",
            "notifying",
        ]) {
            return true;
        }

        false
    }
}

impl ExprLinter for IfWouldve {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    /// Identifies and corrects incorrect conditional phrases like "would've", "would have", "would of", etc.
    /// to use the correct "had" construction in conditional statements.
    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        context: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        if let Some((before, _)) = context
            && Self::is_indirect_question(before, src)
        {
            return None;
        }
        // We examine tokens in pairs, moving backwards from the end of the phrase
        // to find the incorrect verb construction to replace with "had".
        // The pattern we're looking for is: [if] [NP] [would/had] [have/of/ve] [verb]

        // Start from the end of the token sequence (before the verb)
        let matched_tokens = (2..toks.len() - 2)
            .rev()
            .step_by(2) // Check every other token since we're looking at pairs
            .find_map(|i| {
                let prev = toks[i - 2].get_ch(src);
                let curr = toks[i].get_ch(src);

                let would_had = &["would", "had"];

                // Determine which tokens to replace based on the pattern
                match () {
                    // Handle contractions like "would've" or "had've"
                    _ if curr.ends_with_ignore_ascii_case_str("ve") => {
                        if curr.starts_with_any_ignore_ascii_case_str(would_had) {
                            Some(&toks[i..=i]) // Single token like "would've"
                        } else if prev.starts_with_any_ignore_ascii_case_str(would_had) {
                            Some(&toks[i - 2..=i]) // Two tokens like "would have"
                        } else {
                            None
                        }
                    }
                    // Handle "would of" / "had of"
                    _ if curr.ends_with_ignore_ascii_case_str("of")
                        && prev.starts_with_any_ignore_ascii_case_str(would_had) =>
                    {
                        Some(&toks[i - 2..=i])
                    }
                    _ => None,
                }
            });

        matched_tokens.and_then(|tokens_to_replace| {
            let span = tokens_to_replace.span()?;

            Some(Lint {
                span,
                lint_kind: LintKind::Nonstandard,
                suggestions: vec![Suggestion::replace_with_match_case(
                    vec!['h', 'a', 'd'],
                    span.get_content(src),
                )],
                message: "If this is counterfactual or hypothetical, use `had` after `if` rather than `would have` or `had have`.".to_owned(),
                ..Default::default()
            })
        })
    }

    fn description(&self) -> &str {
        "Corrects `if I would've done` etc. to `if I had done` etc."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    use super::*;

    #[test]
    fn flag_if_i_wouldve_done_x() {
        assert_suggestion_result(
            "If I would've done X...",
            IfWouldve::default(),
            "If I had done X...",
        );
    }

    #[test]
    fn flag_if_you_would_have_done_y() {
        assert_suggestion_result(
            "If you would have done Y...",
            IfWouldve::default(),
            "If you had done Y...",
        );
    }

    #[test]
    fn flag_if_we_would_of_z() {
        assert_suggestion_result(
            "If we would of done Z...",
            IfWouldve::default(),
            "If we had done Z...",
        );
    }

    #[test]
    fn flag_if_he_hadve_done_w() {
        assert_suggestion_result(
            "If he hadve done W...",
            IfWouldve::default(),
            "If he had done W...",
        );
    }

    #[test]
    fn flag_if_she_hadve_done_x() {
        assert_suggestion_result(
            "If she had've done X...",
            IfWouldve::default(),
            "If she had done X...",
        );
    }

    #[test]
    fn flag_if_it_had_of_done_x() {
        assert_suggestion_result(
            "If it had of done X...",
            IfWouldve::default(),
            "If it had done X...",
        );
    }

    #[test]
    fn flag_if_np_wouldve() {
        assert_suggestion_result(
            "If that guy would've thought it through...",
            IfWouldve::default(),
            "If that guy had thought it through...",
        );
    }

    #[test]
    fn dont_flag_non_counterfactual_done() {
        assert_no_lints(
            "I don't know if they would have done that for a designer",
            IfWouldve::default(),
        );
    }

    #[test]
    fn dont_flag_non_counterfactual_gotten() {
        assert_no_lints(
            "I don't know if a normal programmer would have gotten that treatment.",
            IfWouldve::default(),
        );
    }

    #[test]
    fn dont_flag_non_counterfactual_been() {
        assert_no_lints(
            "I don't know if they would have been interested anyway",
            IfWouldve::default(),
        );
    }

    #[test]
    fn dont_flag_issue_5260_not_sure_if() {
        assert_no_lints(
            "I'm not sure if using all vegetable oil would have made a difference though.",
            IfWouldve::default(),
        );
    }

    #[test]
    fn dont_flag_other_indirect_questions() {
        for sentence in [
            "I wonder if she would have gone.",
            "I was wondering if they would've done it.",
            "Let's see if that would have made a difference.",
            "Can you check if they would have been ready?",
            "It's unclear if he would have gotten there.",
            "She asked me if I would have gone.",
            "We wanted to find out if it would have been enough.",
            "I have no idea if that would have made sense.",
            "It doesn't matter if they would have done it.",
            "I'm not sure yet if they would have gone.",
        ] {
            assert_no_lints(sentence, IfWouldve::default());
        }
    }

    #[test]
    fn still_flag_embedded_conditionals() {
        assert_suggestion_result(
            "I think if I would have done it, it would have worked.",
            IfWouldve::default(),
            "I think if I had done it, it would have worked.",
        );
        assert_suggestion_result(
            "It would have been better if he would have gone.",
            IfWouldve::default(),
            "It would have been better if he had gone.",
        );
    }
}
