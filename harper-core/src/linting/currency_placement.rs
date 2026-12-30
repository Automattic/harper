use itertools::Itertools;

use crate::{Document, Span, Token, TokenStringExt, remove_overlaps};

use super::{Lint, LintKind, Linter, Suggestion};

#[derive(Debug, Default)]
pub struct CurrencyPlacement {}

impl Linter for CurrencyPlacement {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let mut lints = Vec::new();

        for chunk in document.iter_chunks() {
            for (a, b) in chunk.iter().tuple_windows() {
                lints.extend(generate_lint_for_tokens(a, b, document));
            }

            for (i, (a, b, c)) in chunk.iter().tuple_windows().enumerate() {
                let prev_is_currency = i > 0 && chunk[i - 1].kind.is_currency();
                // In "25 $30 tickets sold", the symbol belongs to the following number.
                let starts_amount = c.kind.is_currency()
                    && chunk.get(i + 3).is_some_and(|next| next.kind.is_number());
                if !b.kind.is_whitespace() || prev_is_currency || starts_amount {
                    continue;
                }

                lints.extend(generate_lint_for_tokens(a, c, document));
            }
        }

        remove_overlaps(&mut lints);

        lints
    }

    fn description(&self) -> &str {
        "The location of currency symbols varies by country. The rule looks for and corrects improper positioning."
    }
}

// Given two tokens that may have an error, check if they do and create a [`Lint`].
fn generate_lint_for_tokens(a: &Token, b: &Token, document: &Document) -> Option<Lint> {
    let punct = a.kind.as_punctuation().or(b.kind.as_punctuation())?;
    let currency = punct.as_currency()?;

    let number = a.kind.as_number().or(b.kind.as_number())?;

    let span = Span::new(a.span.start, b.span.end);

    let correct: Vec<_> = currency.format_amount(number).chars().collect();
    let actual = document.get_span_content(&span);

    if correct != actual {
        Some(Lint {
            span,
            lint_kind: LintKind::Formatting,
            suggestions: vec![Suggestion::ReplaceWith(correct)],
            message: "The position of the currency symbol matters.".to_owned(),
            priority: 63,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::CurrencyPlacement;
    use crate::linting::tests::{
        assert_lint_count, assert_markdown_suggestion_result, assert_suggestion_result,
    };
    use crate::{Document, linting::Linter};

    #[test]
    fn eof() {
        assert_suggestion_result(
            "It was my last bill worth more than 4$.",
            CurrencyPlacement::default(),
            "It was my last bill worth more than $4.",
        );
    }

    #[test]
    fn blog_title_allows_correct() {
        assert_lint_count("The Best $25 I Ever Spent", CurrencyPlacement::default(), 0);
    }

    #[test]
    fn blog_title() {
        assert_suggestion_result(
            "The Best 25$ I Ever Spent",
            CurrencyPlacement::default(),
            "The Best $25 I Ever Spent",
        );
    }

    #[test]
    fn blog_title_cents() {
        assert_suggestion_result(
            "The Best ¢25 I Ever Spent",
            CurrencyPlacement::default(),
            "The Best 25¢ I Ever Spent",
        );
    }

    #[test]
    fn blog_title_with_space() {
        assert_suggestion_result(
            "The Best 25   $ I Ever Spent",
            CurrencyPlacement::default(),
            "The Best $25 I Ever Spent",
        );
    }

    #[test]
    fn multiple_dollar_markdown() {
        assert_markdown_suggestion_result(
            "They were either 25\\$ 24\\$ or 23\\$.",
            CurrencyPlacement::default(),
            "They were either $25 $24 or $23.",
        );
    }

    #[test]
    fn multiple_dollar_plain_english() {
        assert_suggestion_result(
            "They were either 25$ 24$ or 23$.",
            CurrencyPlacement::default(),
            "They were either $25 $24 or $23.",
        );
    }

    #[test]
    fn multiple_pound() {
        assert_suggestion_result(
            "They were either 25£ 24£ or 23£.",
            CurrencyPlacement::default(),
            "They were either £25 £24 or £23.",
        );
    }

    #[test]
    fn yen_allows_correct() {
        assert_lint_count("It cost ¥380.", CurrencyPlacement::default(), 0);
    }

    #[test]
    fn multiple_yen() {
        assert_suggestion_result(
            "They were either 380¥ 24¥ or 23¥.",
            CurrencyPlacement::default(),
            "They were either ¥380 ¥24 or ¥23.",
        );
    }

    #[test]
    fn yen_with_space() {
        assert_suggestion_result(
            "It cost ¥ 380.",
            CurrencyPlacement::default(),
            "It cost ¥380.",
        );
    }

    #[test]
    fn yen_after_with_space() {
        assert_suggestion_result(
            "It cost 380 ¥.",
            CurrencyPlacement::default(),
            "It cost ¥380.",
        );
    }

    #[test]
    fn suffix() {
        assert_suggestion_result(
            "It was my 20th$.",
            CurrencyPlacement::default(),
            "It was my $20th.",
        );
    }

    #[test]
    fn seven_even_two_decimal_clean() {
        assert_lint_count("$7.00", CurrencyPlacement::default(), 0);
    }

    #[test]
    fn space_separated_at_chunk_start() {
        assert_suggestion_result("$ 25", CurrencyPlacement::default(), "$25");
        assert_suggestion_result("25 $", CurrencyPlacement::default(), "$25");
        assert_suggestion_result(
            "$ 25 is too much.",
            CurrencyPlacement::default(),
            "$25 is too much.",
        );
        assert_suggestion_result(
            "25 $ is too much.",
            CurrencyPlacement::default(),
            "$25 is too much.",
        );
    }

    #[test]
    fn ignores_quantity_before_ticket_price_in_markdown() {
        let markdown = Document::new_markdown_default_curated(r"25 \$30 tickets sold");
        assert!(CurrencyPlacement::default().lint(&markdown).is_empty());
    }

    #[test]
    fn ignores_quantity_before_ticket_price() {
        assert_lint_count("25 $30 tickets sold", CurrencyPlacement::default(), 0);
    }

    #[test]
    fn ignores_trailing_currency_after_valid_amount() {
        assert_lint_count("$25 $", CurrencyPlacement::default(), 0);
    }
}
