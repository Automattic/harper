use super::super::{ExprLinter, Lint, LintKind};
use crate::expr::Expr;
use crate::expr::SequenceExpr;
use crate::linting::Suggestion;
use crate::linting::expr_linter::Chunk;
use crate::{CharString, CharStringExt};
use crate::{Token, char_string::char_string};

pub struct ToHop {
    expr: Box<dyn Expr>,
}

impl Default for ToHop {
    fn default() -> Self {
        let boarding = SequenceExpr::word_set(["hoping", "hoped", "hope"])
            .then_whitespace()
            .t_aco("on")
            .then_whitespace()
            .then_determiner()
            .then_whitespace()
            .then_word_set(["airplane", "plane", "bus", "call", "train"]);

        // "to hope around this array" -> "to hop around this array"
        let hop_around = SequenceExpr::aco("to")
            .then_whitespace()
            .t_aco("hope")
            .then_whitespace()
            .t_aco("around")
            .then_whitespace()
            .then_determiner();

        // "I was hopping for the best" -> "I was hoping for the best"
        let hoping_for =
            SequenceExpr::word_set(["i", "we", "you", "they", "he", "she", "me", "us"])
                .then_whitespace()
                .then_optional(
                    SequenceExpr::word_set(["am", "is", "are", "was", "were", "be", "been"])
                        .then_whitespace(),
                )
                .t_aco("hopping")
                .then_whitespace()
                .t_aco("for")
                .then_whitespace()
                .then_word_except(&[
                    "joy", "hours", "days", "weeks", "months", "years", "minutes", "seconds",
                    "ages", "a", "an", "about", "over", "nearly", "almost", "several", "some",
                    "half", "most", "much", "another", "cover", "food", "miles", "blocks", "rides",
                ]);

        let pattern = SequenceExpr::any_of([
            Box::new(boarding),
            Box::new(hop_around),
            Box::new(hoping_for),
        ]);

        Self {
            expr: Box::new(pattern),
        }
    }
}

impl ToHop {
    fn to_correct(word: &str) -> Option<CharString> {
        Some(match word.to_lowercase().as_str() {
            "hoping" => char_string!("hopping"),
            "hopping" => char_string!("hoping"),
            "hoped" => char_string!("hopped"),
            "hope" => char_string!("hop"),
            _ => return None,
        })
    }
}

impl ExprLinter for ToHop {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        self.expr.as_ref()
    }

    fn match_to_lint(&self, matched_tokens: &[Token], source: &[char]) -> Option<Lint> {
        let offending_word = matched_tokens.iter().find(|tok| {
            tok.kind.is_word() && Self::to_correct(&tok.get_ch(source).to_string()).is_some()
        })?;
        let word_chars = offending_word.get_ch(source);
        let word = word_chars.to_string();
        let correct = Self::to_correct(&word)?;

        Some(Lint {
            span: offending_word.span,
            lint_kind: LintKind::WordChoice,
            suggestions: vec![Suggestion::replace_with_match_case(
                correct.to_vec(),
                word_chars,
            )],
            message: format!(
                "Did you mean to use {} instead of {word} in this context?",
                correct.to_string()
            ),
            ..Default::default()
        })
    }

    fn description(&self) -> &'static str {
        "Detects incorrect usage of the words 'hoping,' 'hoped,' or 'hope' when referring to boarding or entering a mode of transportation. Suggests replacing them with the correct verb form such as 'hopping,' 'hopped,' or 'hop.'"
    }
}
