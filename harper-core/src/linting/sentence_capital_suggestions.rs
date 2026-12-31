use std::{collections::BTreeMap, sync::Arc};

use crate::{
    Document, Punctuation, TokenKind,
    capitalization::{
        NameAtSentenceStart, SentenceStart, sentence_start_at, starts_heading,
        with_sentence_capital,
    },
    spell::Dictionary,
};

use super::{FlatConfig, Lint, Suggestion};

/// Preserve sentence-start capitalization when a suggestion replaces or removes the first word.
pub struct SentenceCapitalSuggestions {
    dictionary: Arc<dyn Dictionary>,
}

impl SentenceCapitalSuggestions {
    pub fn new(dictionary: Arc<dyn Dictionary>) -> Self {
        Self { dictionary }
    }

    pub fn apply(
        &self,
        results: &mut BTreeMap<String, Vec<Lint>>,
        document: &Document,
        config: &FlatConfig,
    ) {
        let names = if config.is_rule_enabled("OrthographicConsistencySentenceCapitalization") {
            NameAtSentenceStart::Capitalized
        } else {
            NameAtSentenceStart::AsSpelled
        };
        for lints in results.values_mut() {
            lints.retain_mut(|lint| self.keep(lint, document, names));
        }
    }

    fn keep(&self, lint: &mut Lint, document: &Document, names: NameAtSentenceStart) -> bool {
        let replaced = document.get_span_content(&lint.span);
        if lint.suggestions.is_empty() || !replaced.first().is_some_and(|c| c.is_uppercase()) {
            return true;
        }

        let tokens = document.get_tokens();
        let Ok(index) = tokens.binary_search_by_key(&lint.span.start, |tok| tok.span.start) else {
            return true;
        };
        if !tokens[index].kind.is_word() || starts_heading(tokens, document.get_source(), index) {
            return true;
        }

        let start = sentence_start_at(tokens, index);
        if start == SentenceStart::No {
            return true;
        }

        for suggestion in &mut lint.suggestions {
            if let Suggestion::ReplaceWith(replacement) = suggestion
                && let Some(capitalized) = self.capitalize(replacement, names)
                && (start == SentenceStart::Yes || capitalized.as_slice() == replaced)
            {
                *replacement = capitalized;
            }
        }
        lint.suggestions.retain(
            |s| !matches!(s, Suggestion::ReplaceWith(replacement) if replacement.as_slice() == replaced),
        );

        if start == SentenceStart::Yes && lint.suggestions.iter().any(removes_text) {
            self.capitalize_after_removal(lint, document, names);
        }
        !lint.suggestions.is_empty()
    }

    fn capitalize(&self, text: &[char], names: NameAtSentenceStart) -> Option<Vec<char>> {
        with_sentence_capital(text, self.dictionary.as_ref(), names)
    }

    fn capitalize_after_removal(
        &self,
        lint: &mut Lint,
        document: &Document,
        names: NameAtSentenceStart,
    ) {
        let tokens = document.get_tokens();
        let source = document.get_source();
        let start = lint.span.end;
        let next = tokens.partition_point(|tok| tok.span.start < start);
        let Some((_, word)) = tokens.iter().enumerate().skip(next).find(|(index, token)| {
            !token.kind.is_space()
                && !matches!(token.kind, TokenKind::Punctuation(Punctuation::OpenSingle))
                && !token.kind.as_quote().is_some_and(|quote| {
                    quote.twin_loc.is_some_and(|twin| twin > *index)
                        || token.get_ch(source) == ['“']
                })
        }) else {
            return;
        };
        let gap = &source[start..word.span.start];
        if !word.kind.is_word()
            || !gap
                .iter()
                .all(|c| matches!(c, ' ' | '\t' | '"' | '“' | '‘'))
        {
            return;
        }
        let Some(capitalized) = self.capitalize(word.get_ch(source), names) else {
            return;
        };

        // A lint has one shared span. Extend it for the deletion and preserve the added
        // text unchanged in every other alternative.
        let untouched = &source[start..word.span.end];
        let original = document.get_span_content(&lint.span);
        for suggestion in &mut lint.suggestions {
            *suggestion = Suggestion::ReplaceWith(if removes_text(suggestion) {
                gap.iter()
                    .copied()
                    .chain(capitalized.iter().copied())
                    .collect()
            } else {
                match suggestion {
                    Suggestion::ReplaceWith(replacement) => {
                        replacement.extend_from_slice(untouched);
                        std::mem::take(replacement)
                    }
                    Suggestion::InsertAfter(insertion) => {
                        [original, insertion.as_slice(), untouched].concat()
                    }
                    Suggestion::Remove => unreachable!(),
                }
            });
        }
        lint.span.end = word.span.end;
    }
}

fn removes_text(suggestion: &Suggestion) -> bool {
    matches!(suggestion, Suggestion::Remove)
        || matches!(suggestion, Suggestion::ReplaceWith(replacement) if replacement.is_empty())
}
