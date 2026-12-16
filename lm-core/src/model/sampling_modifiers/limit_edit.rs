use std::num::NonZeroUsize;
use std::sync::OnceLock;

use burn::Tensor;
use burn::tensor::{Bool, Float, Int, TensorData};

use super::super::tokenizer::Tokenizer;
use super::SamplingModifier;

/// Skip the prompt on the first call. On later calls, advance the rewrite
/// cursor with the last generated token before masking candidate tokens.
pub struct LimitEditModifier<'a> {
    rewrite: StructuredRewrite<'a>,
    tokenizer: &'a Tokenizer,
    saw_prompt: bool,
}

impl<'a> LimitEditModifier<'a> {
    pub fn new(
        source: &str,
        edit_only: &'a [char],
        max_consecutive_edits: Option<NonZeroUsize>,
        tokenizer: &'a Tokenizer,
    ) -> Self {
        Self {
            rewrite: StructuredRewrite::new(source, edit_only, max_consecutive_edits),
            tokenizer,
            saw_prompt: false,
        }
    }
}

impl SamplingModifier for LimitEditModifier<'_> {
    fn modify_logits(
        &mut self,
        inputs: Tensor<2, Int>,
        logits: Tensor<2, Float>,
    ) -> Tensor<2, Float> {
        if std::mem::replace(&mut self.saw_prompt, true) {
            let [_, len] = inputs.dims();
            let data = inputs.slice_dim(1, len - 1..len).into_data();
            let token = data.as_slice::<i32>().unwrap()[0] as u32;
            let bytes = self.tokenizer.indices_to_bytes(&[token]);
            if self.rewrite.advance(&bytes).is_none() {
                return Tensor::full(logits.dims(), f64::NEG_INFINITY, &logits.device());
            }
        }

        if let Some(excluded) = self.rewrite.exclusions(self.tokenizer) {
            let mask = Tensor::<2, Bool>::from_data(
                TensorData::new(excluded, logits.dims()),
                &logits.device(),
            );
            logits.mask_fill(mask, f64::NEG_INFINITY)
        } else {
            logits
        }
    }
}

/// Track the protected input independently of edits and unrestricted insertions.
/// Only the selected token advances the cursor; candidate checks are independent.
struct StructuredRewrite<'a> {
    protected: String,
    edit_only: &'a [char],
    max_consecutive_edits: Option<NonZeroUsize>,
    /// Consecutive edit-only tokens since the last match or unrestricted step.
    consecutive_edits: usize,
    cursor: Cursor,
}

/// Byte offset in the protected text and the unfinished UTF-8 character, if any.
/// An editable and a protected character can share the same initial bytes.
#[derive(Clone, Copy, Default)]
struct Cursor {
    matched: usize,
    partial: [u8; 4],
    len: usize,
}

impl<'a> StructuredRewrite<'a> {
    fn new(
        source: &str,
        edit_only: &'a [char],
        max_consecutive_edits: Option<NonZeroUsize>,
    ) -> Self {
        Self {
            protected: source.chars().filter(|c| !edit_only.contains(c)).collect(),
            edit_only,
            max_consecutive_edits,
            consecutive_edits: 0,
            cursor: Cursor::default(),
        }
    }

    /// Match the entire token, including any protected text after an editable prefix.
    /// A partial character must still be able to finish as an allowed character.
    fn after_token(&self, bytes: &[u8]) -> Option<Cursor> {
        let mut cursor = self.cursor;
        for &byte in bytes {
            cursor.partial[cursor.len] = byte;
            cursor.len += 1;
            let prefix = &cursor.partial[..cursor.len];
            let remaining = &self.protected[cursor.matched..];
            if remaining.as_bytes().starts_with(prefix) {
                if remaining.is_char_boundary(cursor.len) {
                    cursor.matched += cursor.len;
                    cursor.len = 0;
                }
            } else {
                let editable = self
                    .edit_only
                    .iter()
                    .find(|c| c.encode_utf8(&mut [0; 4]).as_bytes().starts_with(prefix))?;
                if editable.len_utf8() == cursor.len {
                    cursor.len = 0;
                }
            }
        }
        Some(cursor)
    }

    /// The next token may bypass the rewrite mask, including its end-of-sequence check.
    fn is_unrestricted(&self) -> bool {
        self.max_consecutive_edits
            .is_some_and(|limit| self.consecutive_edits == limit.get())
    }

    /// An unrestricted token either matches in full or is inserted without
    /// consuming any protected text. It never starts the next run of edits.
    fn advance(&mut self, bytes: &[u8]) -> Option<()> {
        let next = self.after_token(bytes);
        if self.is_unrestricted() {
            self.cursor = next.unwrap_or(self.cursor);
            self.consecutive_edits = 0;
        } else {
            let next = next?;
            if next.matched != self.cursor.matched {
                self.consecutive_edits = 0;
            } else if next.len == 0 {
                // Do not count a split UTF-8 character until it is complete.
                self.consecutive_edits += 1;
            }
            self.cursor = next;
        }
        Some(())
    }

    fn complete(&self) -> bool {
        self.cursor.matched == self.protected.len() && self.cursor.len == 0
    }

    /// Mask invalid continuations and premature EOT, except on unrestricted steps.
    fn exclusions(&self, tokenizer: &Tokenizer) -> Option<Vec<bool>> {
        if self.is_unrestricted() {
            return None;
        }

        // Most tokens can be rejected by their first byte alone.
        type Bucket = Vec<(usize, Vec<u8>)>;
        static BY_FIRST_BYTE: OnceLock<[Bucket; 256]> = OnceLock::new();
        let buckets = BY_FIRST_BYTE.get_or_init(|| {
            let mut buckets = [const { Vec::new() }; 256];
            for id in 0..tokenizer.pad_id() {
                let bytes = tokenizer.indices_to_bytes(&[id as u32]);
                buckets[bytes[0] as usize].push((id, bytes));
            }
            buckets
        });

        let mut excluded = vec![true; tokenizer.vocab_size()];
        for (first, tokens) in buckets.iter().enumerate() {
            if self.after_token(&[first as u8]).is_some() {
                for (id, bytes) in tokens {
                    excluded[*id] = self.after_token(bytes).is_none();
                }
            }
        }
        excluded[tokenizer.pad_id()] = !self.complete();
        Some(excluded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tensor_utils::int_seq_to_tensor;

    #[test]
    fn modifier_skips_prompt_then_processes_each_generated_token() {
        let tokenizer = Tokenizer::new();
        let mut modifier = LimitEditModifier::new("a", &[','], NonZeroUsize::new(1), &tokenizer);
        let device = burn::prelude::Device::flex();
        let id = |text| tokenizer.text_to_indices(text)[0];
        let prompt = id("x");
        let comma = id(",");
        let protected = id("a");
        let eot = tokenizer.pad_id();
        let mut ending_score = |ids: &[u32]| {
            let inputs = int_seq_to_tensor(ids.to_vec(), device.clone());
            let logits = Tensor::zeros([1, tokenizer.vocab_size()], &device);
            modifier
                .modify_logits(inputs, logits)
                .into_data()
                .as_slice::<f32>()
                .unwrap()[eot]
        };
        assert_eq!(ending_score(&[prompt]), f32::NEG_INFINITY);
        assert_eq!(ending_score(&[prompt, comma]), 0.0); // Unrestricted step.
        assert_eq!(ending_score(&[prompt, comma, prompt]), f32::NEG_INFINITY);
        assert_eq!(ending_score(&[prompt, comma, prompt, protected]), 0.0);
    }

    #[test]
    fn only_editable_characters_can_change() {
        let mut rewrite = StructuredRewrite::new("A, cat.", &[',', '.', '!'], None);
        assert!(!rewrite.complete());
        rewrite.advance(b"A").unwrap();
        rewrite.advance(b"!! ").unwrap();
        for invalid in ["Cat", "cats", "ca!r", "!dog", "at", " cat"] {
            assert!(rewrite.advance(invalid.as_bytes()).is_none());
        }
        rewrite.advance(b"c.a,t").unwrap();
        assert!(rewrite.complete());
        rewrite.advance(b"!!").unwrap();
        assert!(rewrite.complete());
        assert!(rewrite.advance(b"!a").is_none());
    }

    #[test]
    fn editable_prefix_does_not_allow_arbitrary_text() {
        let mut rewrite = StructuredRewrite::new("cat", &[' '], None);
        assert!(rewrite.advance(b" dog").is_none());
        rewrite.advance(b" cat").unwrap();
        assert!(rewrite.complete());
    }

    #[test]
    fn an_empty_edit_set_requires_exact_copying() {
        let mut rewrite = StructuredRewrite::new("a\nb", &[], None);
        assert!(rewrite.advance(b"ab").is_none());
        rewrite.advance(b"a\nb").unwrap();
        assert!(rewrite.complete());
        assert!(rewrite.advance(b" ").is_none());
    }

    #[test]
    fn no_protected_text_allows_only_edits_or_end() {
        for source in ["", "!!!"] {
            let mut rewrite = StructuredRewrite::new(source, &['!'], None);
            assert!(rewrite.complete());
            assert!(rewrite.advance(b"!x").is_none());
            rewrite.advance(b"!!").unwrap();
            assert!(rewrite.complete());
        }
    }

    #[test]
    fn mixed_edit_tokens_unlock_one_insertion_without_consuming_a_partial_match() {
        let mut rewrite = StructuredRewrite::new(" cat", &[',', '.'], NonZeroUsize::new(2));
        rewrite.advance(b",,").unwrap(); // One token, not two.
        assert!(!rewrite.is_unrestricted());
        rewrite.advance(b".").unwrap();
        assert!(rewrite.is_unrestricted());
        rewrite.advance(b" car").unwrap();
        assert!(!rewrite.is_unrestricted());
        assert!(rewrite.advance(b" dog").is_none());
        rewrite.advance(b" cat").unwrap();
        assert!(rewrite.complete());
    }

    #[test]
    fn matching_tokens_advance_and_reset_the_count_even_on_an_unrestricted_step() {
        let mut rewrite = StructuredRewrite::new("abc", &['!'], NonZeroUsize::new(2));
        for token in ["!", "!a", "!"] {
            rewrite.advance(token.as_bytes()).unwrap();
            assert!(!rewrite.is_unrestricted());
        }
        rewrite.advance(b"!").unwrap();
        assert!(rewrite.is_unrestricted());
        rewrite.advance(b"b").unwrap();
        assert!(!rewrite.is_unrestricted());
        rewrite.advance(b"c").unwrap();
        assert!(rewrite.complete());
    }

    #[test]
    fn unrestricted_edits_do_not_count_toward_the_next_run() {
        let mut rewrite = StructuredRewrite::new("a", &['!'], NonZeroUsize::new(1));
        for _ in 0..2 {
            rewrite.advance(b"!").unwrap();
            assert!(rewrite.is_unrestricted());
            rewrite.advance(b"!").unwrap();
            assert!(!rewrite.is_unrestricted());
        }
    }

    #[test]
    fn a_split_edit_unlocks_only_after_the_last_byte() {
        let mut rewrite = StructuredRewrite::new("é", &['è'], NonZeroUsize::new(1));
        rewrite.advance(&[0xc3]).unwrap();
        assert!(!rewrite.is_unrestricted());
        rewrite.advance(&[0xa8]).unwrap();
        assert!(rewrite.is_unrestricted());
        rewrite.advance("é".as_bytes()).unwrap();
        assert!(rewrite.complete());
    }

    #[test]
    fn partial_utf8_can_complete_as_an_edit_or_the_next_protected_character() {
        let mut rewrite = StructuredRewrite::new("é😀", &['è', '😁'], None);
        rewrite.advance(&[0xc3]).unwrap();
        assert!(rewrite.advance(b"x").is_none());
        assert!(rewrite.advance(&[0xaa]).is_none());
        rewrite.advance(&[0xa8, 0xc3]).unwrap();
        rewrite.advance(&[0xa9, 0xf0, 0x9f]).unwrap();
        rewrite.advance(&[0x98, 0x80]).unwrap();
        assert!(rewrite.complete());
        rewrite.advance(&[0xf0, 0x9f, 0x98]).unwrap();
        assert!(!rewrite.complete());
        assert!(rewrite.advance(&[0x80]).is_none());
        rewrite.advance(&[0x81]).unwrap();
        assert!(rewrite.complete());
        assert!(rewrite.advance(&[0xff]).is_none());
    }
}
