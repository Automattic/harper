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
) -> Arc<dyn DataLoader<BatchItem>> {
    let dataset = load_from_file(source.as_ref(), &tokenizer, max_seq_len, epoch_size);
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
                Context::Tokens(tokens) => tokens,
                Context::Document { text, last_start } => {
                    let start = rand::rng().random_range(0..=last_start);
                    let offset = text.char_indices().nth(start).unwrap().0;
                    self.tokenizer.text_to_indices(&text[offset..])
                }
            })
            .collect();
        let width = batch_width(rows.iter().map(Vec::len).max().unwrap(), self.max_seq_len);
        let eos = self.tokenizer.pad_id() as u32;
        let padded = |skip| {
            let ids: Vec<_> = rows
                .iter()
                .flat_map(|row| {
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
            .flat_map(|(row, tokens)| {
                let start = row * width;
                start..start + tokens.len().min(width)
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

/// Cache fixed contexts, but sample a fresh offset for long documents on each visit.
#[derive(Debug, Clone)]
enum Context {
    Tokens(Vec<u32>),
    Document { text: Arc<str>, last_start: usize },
}

const ESTIMATED_CHARACTERS_PER_TOKEN: f64 = 4.62;

fn load_from_file(
    path: &Path,
    tokenizer: &Tokenizer,
    max_seq_len: usize,
    epoch_size: usize,
) -> BucketedDataset<Context> {
    let file = File::open(path).unwrap();
    let reader = SerializedFileReader::new(file).unwrap();
    let reserved = ((max_seq_len + 1) as f64 * ESTIMATED_CHARACTERS_PER_TOKEN).ceil() as usize;
    let rows = reader.into_iter().map(|row| {
        let row = row.unwrap();
        let text = row.get_string(0).unwrap().as_str();
        let last_start = text.chars().count().saturating_sub(reserved);
        if last_start > 0 {
            Context::Document {
                text: text.into(),
                last_start,
            }
        } else {
            let mut tokens = tokenizer.text_to_indices(text);
            tokens.truncate(max_seq_len + 1);
            Context::Tokens(tokens)
        }
    });
    BucketedDataset::new(rows, epoch_size, |row| match row {
        Context::Tokens(tokens) => tokens.len().min(max_seq_len),
        Context::Document { .. } => max_seq_len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_rows_use_bucket_width_for_targets_and_loss_indices() {
        let tokenizer = Tokenizer::new();
        let eos = tokenizer.pad_id() as i32;
        let batcher = AutoregressiveBatcher {
            tokenizer,
            max_seq_len: 64,
        };
        let batch = batcher.batch(
            vec![Context::Tokens(vec![1]), Context::Tokens(vec![2, 3])],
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
        let batch = batcher.batch(vec![Context::Tokens(vec![1, 2, 3, 4])], &Device::flex());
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
