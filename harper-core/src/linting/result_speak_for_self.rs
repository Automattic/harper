use crate::{
    Lint, Token, TokenStringExt,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, debug::format_lint_match, expr_linter::Chunk},
};

pub struct ResultSpeakForSelf {
    expr: SequenceExpr,
}

impl Default for ResultSpeakForSelf {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::word_set(["result", "results"])
                .t_ws()
                .then_word_set(["speak", "speaks"])
                .t_ws()
                .t_aco("for")
                .t_ws()
                .then_word_set(["itself", "themselves"]),
        }
    }
}

#[derive(PartialEq)]
enum Num {
    Sg,
    Pl,
}
use Num::*;

impl ExprLinter for ResultSpeakForSelf {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        eprintln!("🚨 {}", format_lint_match(toks, ctx, src));
        let (resi, spki, selfi) = (0, 2, 6);
        let (rest, spkt, selft) = (toks.get(resi)?, toks.get(spki)?, toks.get(selfi)?);
        let (resch, spkch, selfch) = (rest.get_ch(src), spkt.get_ch(src), selft.get_ch(src));
        let (resnum, spknum, selfnum) = (
            if resch.last()?.to_ascii_lowercase() == 's' {
                Pl
            } else {
                Sg
            },
            if spkch.last()?.to_ascii_lowercase() == 's' {
                Sg
            } else {
                Pl
            },
            if selfch.last()?.to_ascii_lowercase() == 's' {
                Pl
            } else {
                Sg
            },
        );

        #[derive(PartialEq)]
        enum Hmm {
            Valid,
            Easy,
            Tricky,
        }
        use Hmm::*;

        let hmm = match (resnum, spknum, selfnum) {
            (Sg, Sg, Sg) => Valid,  // result speaks for itself
            (Sg, Sg, Pl) => Easy,   //  result speaks for themselves -> itself
            (Sg, Pl, Sg) => Tricky, // Easy, //  result speak for itself -> speaks BUT!! let/make ...
            (Sg, Pl, Pl) => Tricky, // Easy, //  result speak for themselves -> results BUT!! always an error, but let determines whether the fix uses speak or speaks
            (Pl, Sg, Sg) => Tricky, // Easy, //  results speaks for itself -> result BUT!! record of results ~~
            (Pl, Sg, Pl) => Easy,   //  results speaks for themselves -> speak
            (Pl, Pl, Sg) => Easy,   //  results speak for itself -> themselves
            (Pl, Pl, Pl) => Valid,  // results speak for themselves
                                     // _ => Tricky,
        };
        if hmm == Valid {
            return None;
        }
        if hmm == Tricky {
            return None; // TODO
        }
        let span = toks.span()?;
        let suggestions = vec![Suggestion::replace_with_match_case_str(
            "correction",
            span.get_content(src),
        )];
        let message = "Fix this erorr".to_owned();
        Some(Lint {
            span,
            lint_kind: LintKind::Usage,
            suggestions,
            message,
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "A linter skeleton for contributors to copy into `harper_core/src/linting/` and rename."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_no_lints, assert_suggestion_result};

    use super::ResultSpeakForSelf;

    // Error combos

    #[test]
    fn s_k_it() {
        assert_suggestion_result(
            "The results speak for itself in their video demonstration.",
            ResultSpeakForSelf::default(),
            "The results speak for themselves in their video demonstration.",
        );
    }

    #[test]
    fn s_s_it() {
        assert_suggestion_result(
            "It was a demanding project, and the results speaks for itself",
            ResultSpeakForSelf::default(),
            "It was a demanding project, and the results speak for themselves",
        );
    }

    #[test]
    fn s_s_them() {
        assert_suggestion_result(
            "The first time playing the destroyer PRGRESSOR and the results speaks for themselves",
            ResultSpeakForSelf::default(),
            "The first time playing the destroyer PRGRESSOR and the results speak for themselves",
        );
    }

    #[test]
    fn t_s_them() {
        assert_suggestion_result(
            "The result speaks for themselves, Germany still hasn't reached France 90s levels of emissions.",
            ResultSpeakForSelf::default(),
            "The results speak for themselves, Germany still hasn't reached France 90s levels of emissions.",
        );
    }

    #[test]
    fn t_k_them() {
        assert_suggestion_result(
            "The result speak for themselves though, so it's clear I have some studying to do.",
            ResultSpeakForSelf::default(),
            "The results speak for themselves though, so it's clear I have some studying to do.",
        );
    }

    // Valid combos

    #[test]
    fn dont_flag_t_s_it() {
        assert_no_lints(
            "When the result speaks for itself, one short call and silence.",
            ResultSpeakForSelf::default(),
        );
    }

    #[test]
    fn dont_flag_s_k_them() {
        assert_no_lints(
            "This repository uses its own governance skill to manage changes and the results speak for themselves.",
            ResultSpeakForSelf::default(),
        );
    }

    // Tricky combos

    #[test]
    fn dont_flag_s_s_it() {
        assert_no_lints(
            "Smart people aren't afraid to teach others, because their ability to produce results speaks for itself.",
            ResultSpeakForSelf::default(),
        );
    }
}
