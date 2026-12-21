use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use burn::Tensor;
use burn::data::dataloader::batcher::Batcher;
use burn::data::dataloader::{DataLoader, DataLoaderBuilder};
use burn::prelude::Device;
use burn::tensor::TensorData;
use parquet::file::reader::SerializedFileReader;
use parquet::record::RowAccessor;
use rand::RngExt;

use super::bucketed_dataset::{BucketedDataset, batch_width};
use super::model_inner::BatchItem;
use super::tokenizer::Tokenizer;

/// Create a sampled loader of next-token batches from a single-column Parquet file.
pub fn create_autoregressive_dataloader(
    device: Device,
    batch_size: usize,
    tokenizer: Tokenizer,
    max_seq_len: usize,
    epoch_size: usize,
    source: impl AsRef<Path>,
    loss_after_char: Option<char>,
) -> Arc<dyn DataLoader<BatchItem>> {
    let dataset = load_from_file(
        source.as_ref(),
        &tokenizer,
        max_seq_len,
        epoch_size,
        loss_after_char,
    );
    DataLoaderBuilder::new(AutoregressiveBatcher {
        tokenizer,
        max_seq_len,
    })
    .set_device(device.clone())
    .batch_size(batch_size)
    .num_workers(8)
    .build(dataset)
}

struct AutoregressiveBatcher {
    tokenizer: Tokenizer,
    max_seq_len: usize,
}

impl Batcher<Context, BatchItem> for AutoregressiveBatcher {
    fn batch(&self, items: Vec<Context>, device: &Device) -> BatchItem {
        let rows: Vec<_> = items
            .into_iter()
            .map(|item| match item {
                Context::Tokens { tokens, loss_start } => (tokens, loss_start),
                Context::Document { text, last_start } => {
                    let start = rand::rng().random_range(0..=last_start);
                    let offset = text.char_indices().nth(start).unwrap().0;
                    (self.tokenizer.text_to_indices(&text[offset..]), 0)
                }
            })
            .collect();
        let width = batch_width(
            rows.iter().map(|(tokens, _)| tokens.len()).max().unwrap(),
            self.max_seq_len,
        );
        let eos = self.tokenizer.pad_id() as u32;
        let padded = |skip| {
            let ids: Vec<_> = rows
                .iter()
                .flat_map(|(row, _)| {
                    row.iter()
                        .copied()
                        .chain(std::iter::repeat(eos))
                        .skip(skip)
                        .take(width)
                })
                .collect();
            Tensor::from_data(TensorData::new(ids, [rows.len(), width]), device)
        };
        let loss_indices = rows
            .iter()
            .enumerate()
            .flat_map(|(row, (tokens, loss_start))| {
                let start = row * width;
                start + loss_start..start + tokens.len().min(width)
            })
            .map(|index| index as i64)
            .collect();
        BatchItem {
            inputs: padded(0),
            autoregressive_targets: padded(1),
            mask_targets: Tensor::empty([0, 0], device),
            loss_indices,
        }
    }
}

#[derive(Debug, Clone)]
enum Context {
    Tokens { tokens: Vec<u32>, loss_start: usize },
    Document { text: Arc<str>, last_start: usize },
}

const ESTIMATED_CHARACTERS_PER_TOKEN: f64 = 4.62;

/// Build a context for next-token prediction across the whole sample.
/// Short documents yield cached tokens. Long documents retain the full text
/// so the batcher can sample a new starting position on each visit.
fn document_context(text: &str, tokenizer: &Tokenizer, max_seq_len: usize) -> Context {
    let reserved = ((max_seq_len + 1) as f64 * ESTIMATED_CHARACTERS_PER_TOKEN).ceil() as usize;
    let last_start = text.chars().count().saturating_sub(reserved);
    if last_start > 0 {
        Context::Document {
            text: text.into(),
            last_start,
        }
    } else {
        let mut tokens = tokenizer.text_to_indices(text);
        tokens.truncate(max_seq_len + 1);
        Context::Tokens {
            tokens,
            loss_start: 0,
        }
    }
}

/// Build a fixed token sequence with the prompt as input and the rewrite as the target.
/// Scoring starts at the token that contains the end of the separator because
/// it predicts the first complete rewrite token.
fn rewrite_context(
    text: &str,
    separator: char,
    tokenizer: &Tokenizer,
    max_seq_len: usize,
    row: usize,
) -> Context {
    let mut matches = text.match_indices(separator);
    let (offset, _) = matches
        .next()
        .unwrap_or_else(|| panic!("row {row}: missing separator {separator:?}"));
    assert!(
        matches.next().is_none(),
        "row {row}: multiple separators {separator:?}"
    );

    let (mut tokens, lengths) = tokenizer.text_to_indices_and_byte_lengths(text);
    tokens.truncate(max_seq_len + 1);
    let boundary = offset + separator.len_utf8();
    let loss_start = lengths
        .into_iter()
        .scan(0, |end, len| {
            *end += len;
            Some(*end)
        })
        .position(|end| end >= boundary)
        .unwrap();
    assert!(
        loss_start + 1 < tokens.len(),
        "row {row}: no rewrite tokens after truncation"
    );
    Context::Tokens { tokens, loss_start }
}

fn load_from_file(
    path: &Path,
    tokenizer: &Tokenizer,
    max_seq_len: usize,
    epoch_size: usize,
    loss_after_char: Option<char>,
) -> BucketedDataset<Context> {
    let file = File::open(path).unwrap();
    let reader = SerializedFileReader::new(file).unwrap();
    let rows = reader.into_iter().enumerate().map(|(index, row)| {
        let row = row.unwrap();
        let text = row.get_string(0).unwrap().as_str();
        match loss_after_char {
            Some(separator) => rewrite_context(text, separator, tokenizer, max_seq_len, index + 1),
            None => document_context(text, tokenizer, max_seq_len),
        }
    });
    BucketedDataset::new(rows, epoch_size, |row| match row {
        Context::Tokens { tokens, .. } => tokens.len().min(max_seq_len),
        Context::Document { .. } => max_seq_len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_document_caches_tokens_and_scores_from_the_start() {
        let tokenizer = Tokenizer::new();
        let text = "a b c d";
        let Context::Tokens { tokens, loss_start } = document_context(text, &tokenizer, 2) else {
            panic!("expected cached tokens");
        };
        assert_eq!(tokens, tokenizer.text_to_indices(text)[..3]);
        assert_eq!(loss_start, 0);
    }

    #[test]
    fn long_document_keeps_the_full_text_for_random_cropping() {
        let text = "A long document with several possible starting points.";
        let Context::Document {
            text: stored,
            last_start,
        } = document_context(text, &Tokenizer::new(), 2)
        else {
            panic!("expected a document");
        };
        assert_eq!(&*stored, text);
        assert!(last_start > 0);
    }

    #[test]
    fn rewrite_loss_includes_first_complete_target_and_eos_but_not_padding() {
        let batcher = AutoregressiveBatcher {
            tokenizer: Tokenizer::new(),
            max_seq_len: 64,
        };
        let tokenizer = &batcher.tokenizer;
        let rows = vec![
            rewrite_context("a|b", '|', tokenizer, 64, 1),
            rewrite_context("é🙂hello world", '🙂', tokenizer, 64, 2),
            // The separator is inside the single token "hello".
            rewrite_context("hello world", 'e', tokenizer, 64, 3),
        ];
        let batch = batcher.batch(rows, &Device::flex());
        let data = batch.autoregressive_targets.into_data();
        let targets = data.as_slice::<i32>().unwrap();
        let scored: Vec<_> = batch
            .loss_indices
            .iter()
            .map(|&i| targets[i as usize] as u32)
            .collect();
        let eos = tokenizer.pad_id() as u32;
        let expected: Vec<_> = ["b", "hello world", " world"]
            .into_iter()
            .flat_map(|text| tokenizer.text_to_indices(text).into_iter().chain([eos]))
            .collect();
        assert_eq!(scored, expected);
    }

    #[test]
    fn rewrite_truncation_keeps_the_prompt_and_first_target() {
        let tokenizer = Tokenizer::new();
        let row = rewrite_context("a|b c d", '|', &tokenizer, 2, 1);
        let batch = AutoregressiveBatcher {
            tokenizer,
            max_seq_len: 2,
        }
        .batch(vec![row], &Device::flex());
        assert_eq!(batch.loss_indices, [1]);
    }

    #[test]
    #[should_panic(expected = "row 3: missing separator")]
    fn missing_separator() {
        rewrite_context("abc", '|', &Tokenizer::new(), 64, 3);
    }

    #[test]
    #[should_panic(expected = "row 2: multiple separators")]
    fn duplicate_separator_beyond_context_limit() {
        rewrite_context("a|b c d|", '|', &Tokenizer::new(), 2, 2);
    }

    #[test]
    #[should_panic(expected = "row 1: no rewrite tokens")]
    fn empty_rewrite() {
        rewrite_context("abc|", '|', &Tokenizer::new(), 64, 1);
    }

    #[test]
    #[should_panic(expected = "row 1: no rewrite tokens")]
    fn truncated_rewrite() {
        rewrite_context("a|b", '|', &Tokenizer::new(), 1, 1);
    }

    #[test]
    fn short_rows_use_bucket_width_for_targets_and_loss_indices() {
        let tokenizer = Tokenizer::new();
        let eos = tokenizer.pad_id() as i32;
        let batcher = AutoregressiveBatcher {
            tokenizer,
            max_seq_len: 64,
        };
        let batch = batcher.batch(
            vec![
                Context::Tokens {
                    tokens: vec![1],
                    loss_start: 0,
                },
                Context::Tokens {
                    tokens: vec![2, 3],
                    loss_start: 0,
                },
            ],
            &Device::flex(),
        );
        assert_eq!(batch.inputs.dims(), [2, 16]);
        assert_eq!(batch.loss_indices, [0, 16, 17]);
        assert_eq!(
            batch
                .autoregressive_targets
                .into_data()
                .as_slice::<i32>()
                .unwrap(),
            [eos; 16]
                .into_iter()
                .chain([3])
                .chain([eos; 15])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_last_input_can_predict_a_token_beyond_context_capacity() {
        let batcher = AutoregressiveBatcher {
            tokenizer: Tokenizer::new(),
            max_seq_len: 3,
        };
        let batch = batcher.batch(
            vec![Context::Tokens {
                tokens: vec![1, 2, 3, 4],
                loss_start: 0,
            }],
            &Device::flex(),
        );
        assert_eq!(batch.inputs.dims(), [1, 3]);
        assert_eq!(batch.loss_indices, [0, 1, 2]);
        assert_eq!(
            batch
                .autoregressive_targets
                .into_data()
                .as_slice::<i32>()
                .unwrap(),
            &[2, 3, 4]
        );
    }
}
