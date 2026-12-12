use crate::{
    Lint, Span, Token, TokenStringExt,
    char_string::CharStringExt,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
};

pub struct RedundantPreferMore {
    expr: SequenceExpr,
}

impl Default for RedundantPreferMore {
    fn default() -> Self {
        Self {
            expr: SequenceExpr::word_set(["prefer", "preferred", "preferring", "prefers"])
                .t_ws()
                .then_any_of([
                    Box::new(SequenceExpr::default().then_object_pronoun()),
                    Box::new(SequenceExpr::word_set(["this", "that", "these", "those"])),
                ])
                .t_ws()
                .t_aco("more"),
        }
    }
}

impl ExprLinter for RedundantPreferMore {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        let like_ch: &[char] = match toks.first()?.get_ch(src).last()?.to_ascii_lowercase() {
            'd' => &['l', 'i', 'k', 'e', 'd'],
            'g' => &['l', 'i', 'k', 'i', 'n', 'g'],
            's' => &['l', 'i', 'k', 'e', 's'],
            _ => &['l', 'i', 'k', 'e'],
        };

        let base_span = toks.span()?;

        // Match `[ws, "than", rest @ ..]` directly in `after`
        let than_and_rest = if let Some((_, [ws1, than, rest @ ..])) = ctx
            && ws1.kind.is_whitespace()
            && than.get_ch(src).eq_str("than")
        {
            Some((than, rest))
        } else {
            None
        };

        let span = match than_and_rest {
            Some((than, _)) => Span::new(base_span.start, than.span.end),
            None => base_span,
        };
        let template = span.get_content(src);

        // Slice from the whitespace after `prefer` (toks[1]) to the end of `span`
        let rest_of_like = Span::new(toks[1].span.start, span.end).get_content(src);

        // 1. Always suggest replacing `prefer` -> `like` ("like it more" / "like it more than")
        let mut suggestions = vec![Suggestion::replace_with_match_case(
            like_ch.iter().chain(rest_of_like).copied().collect(),
            template,
        )];

        if let Some((_, rest)) = than_and_rest {
            // Check if `rest` starts with `[ws, subject_pronoun, ..]` (e.g. "than I do")
            let followed_by_subject = matches!(
                rest,
                [ws2, subj, ..] if ws2.kind.is_whitespace() && subj.kind.is_subject_pronoun()
            );

            if !followed_by_subject {
                let prefer_pron_ws = toks[0..=3].span()?.get_content(src);
                suggestions.extend(
                    [&['t', 'o'][..], &['o', 'v', 'e', 'r'][..]]
                        .into_iter()
                        .map(|prep| {
                            Suggestion::replace_with_match_case(
                                prefer_pron_ws.iter().chain(prep).copied().collect(),
                                template,
                            )
                        }),
                );
            }
        } else {
            // No "than": suggest dropping " more" ("prefer it", i.e. toks[0..=2])
            let prefer_pron = toks[0..=2].span()?.get_content(src);
            suggestions.push(Suggestion::replace_with_match_case(
                prefer_pron.to_vec(),
                template,
            ));
        }

        Some(Lint {
            span,
            lint_kind: LintKind::Redundancy,
            suggestions,
            message: "This phrasing may be redundant.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Avoid the redundancy of combining `prefer` with `more`."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::assert_good_and_bad_suggestions;

    use super::RedundantPreferMore;

    // Contrived tests

    #[test]
    fn without_than() {
        assert_good_and_bad_suggestions(
            "But do they prefer those more?",
            RedundantPreferMore::default(),
            &["But do they like those more?", "But do they prefer those?"],
            &[],
        );
    }

    // Real-world tests

    #[test]
    fn they_prefer_it() {
        assert_good_and_bad_suggestions(
            "But do they prefer it more than men?",
            RedundantPreferMore::default(),
            &[
                "But do they like it more than men?",
                "But do they prefer it to men?",
                "But do they prefer it over men?",
            ],
            &[],
        );
    }

    #[test]
    fn prefer_them() {
        assert_good_and_bad_suggestions(
            "I think if it was more acceptable to alias them to R1, R2, etc I'd prefer them more than I do.",
            RedundantPreferMore::default(),
            &[
                "I think if it was more acceptable to alias them to R1, R2, etc I'd like them more than I do.",
            ],
            &[],
        );
    }

    #[test]
    fn prefer_those() {
        assert_good_and_bad_suggestions(
            "probably for my type of usecase people prefer those more than jitsi or janus",
            RedundantPreferMore::default(),
            &[
                "probably for my type of usecase people like those more than jitsi or janus",
                "probably for my type of usecase people prefer those to jitsi or janus",
                "probably for my type of usecase people prefer those over jitsi or janus",
            ],
            &[],
        );
    }

    #[test]
    fn i_prefer_it() {
        assert_good_and_bad_suggestions(
            "I do think Kotlin is an excellent language and I prefer it more than C#",
            RedundantPreferMore::default(),
            &[
                "I do think Kotlin is an excellent language and I prefer it to C#",
                "I do think Kotlin is an excellent language and I prefer it over C#",
                "I do think Kotlin is an excellent language and I like it more than C#",
            ],
            &[],
        );
    }
}
