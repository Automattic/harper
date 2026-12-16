use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use burn::Tensor;
use burn::data::dataloader::batcher::Batcher;
use burn::data::dataloader::{DataLoader, DataLoaderBuilder};
use burn::prelude::Device;
use burn::tensor::TensorData;
use burn::tensor::ops::PadMode;
use parquet::file::reader::SerializedFileReader;
use parquet::record::{ListAccessor, RowAccessor};

use super::bucketed_dataset::{BucketedDataset, batch_width};
use super::model_inner::BatchItem;
use super::tensor_utils::int_seq_to_tensor;
use super::tokenizer::{MAX_TOKEN_BYTES, Tokenizer};

/// Create a sampled loader for a Parquet file with a string and a boolean list per row.
/// Each boolean must correspond to one UTF-8 byte in the string. Empty rows
/// are skipped. The loader samples with replacement for `epoch_size` items.
///
/// # Panics
/// Panics if the file cannot be read, a row is malformed, or a row exceeds the token limit.
pub fn create_masking_dataloader(
    device: Device,
    batch_size: usize,
    tokenizer: Tokenizer,
    max_seq_len: usize,
    epoch_size: usize,
    source: impl AsRef<Path>,
) -> Arc<dyn DataLoader<BatchItem>> {
    let dataset = load_from_file(source.as_ref(), &tokenizer, epoch_size);
    DataLoaderBuilder::new(MaskingBatcher {
        pad_id: tokenizer.pad_id(),
        max_seq_len,
    })
    .set_device(device)
    .batch_size(batch_size)
    .num_workers(8)
    .build(dataset)
}

#[derive(Debug, Clone)]
struct MaskingRow {
    tokens: Vec<u32>,
    lengths: Vec<usize>,
    targets: Vec<bool>,
}

struct MaskingBatcher {
    pad_id: usize,
    max_seq_len: usize,
}

impl Batcher<MaskingRow, BatchItem> for MaskingBatcher {
    fn batch(&self, items: Vec<MaskingRow>, device: &Device) -> BatchItem {
        let batch_size = items.len();
        let longest = items.iter().map(|item| item.tokens.len()).max().unwrap();
        assert!(
            longest <= self.max_seq_len,
            "masking row exceeds token limit"
        );
        let tokens_per_row = batch_width(longest, self.max_seq_len);
        let width = tokens_per_row * MAX_TOKEN_BYTES;
        let targets: Vec<i64> = items
            .iter()
            .flat_map(|item| {
                let mut labels = item.targets.iter().copied();
                let row: Vec<_> = item
                    .lengths
                    .iter()
                    .flat_map(|&length| {
                        labels
                            .by_ref()
                            .take(length)
                            .map(i64::from)
                            .chain(std::iter::repeat_n(0, MAX_TOKEN_BYTES - length))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                row.into_iter().chain(std::iter::repeat_n(
                    0,
                    width - item.lengths.len() * MAX_TOKEN_BYTES,
                ))
            })
            .collect();
        let loss_indices = items
            .iter()
            .enumerate()
            .flat_map(|(row, item)| {
                item.lengths
                    .iter()
                    .enumerate()
                    .flat_map(move |(token, &length)| {
                        (0..length).map(move |offset| {
                            (row * width + token * MAX_TOKEN_BYTES + offset) as i64
                        })
                    })
            })
            .collect();
        let encoded = items
            .into_iter()
            .map(|item| {
                let padding = tokens_per_row - item.tokens.len();
                int_seq_to_tensor(item.tokens, device.clone())
                    .pad([(0, padding)], PadMode::Constant(self.pad_id as f32))
            })
            .collect();
        BatchItem {
            inputs: Tensor::cat(encoded, 0),
            autoregressive_targets: Tensor::empty([0, 0], device),
            mask_targets: Tensor::from_data(TensorData::new(targets, [batch_size, width]), device),
            loss_indices,
        }
    }
}

fn load_from_file(
    path: &Path,
    tokenizer: &Tokenizer,
    epoch_size: usize,
) -> BucketedDataset<MaskingRow> {
    let file = File::open(path).expect("cannot open masking dataset");
    let reader = SerializedFileReader::new(file).expect("invalid masking Parquet file");
    let rows = reader.into_iter().enumerate().filter_map(|(index, row)| {
        let row_number = index + 1;
        let row = row.unwrap_or_else(|error| panic!("masking row {row_number}: {error}"));
        let text = row
            .get_string(0)
            .unwrap_or_else(|error| panic!("masking row {row_number}: expected a string: {error}"));
        let labels = row.get_list(1).unwrap_or_else(|error| {
            panic!("masking row {row_number}: expected a boolean list: {error}")
        });
        let targets: Vec<bool> = (0..labels.len())
            .map(|i| {
                labels.get_bool(i).unwrap_or_else(|error| {
                    panic!("masking row {row_number}: invalid boolean at {i}: {error}")
                })
            })
            .collect();
        if text.is_empty() {
            return None;
        }
        let (tokens, lengths) = tokenizer.text_to_indices_and_byte_lengths(text);
        Some(MaskingRow {
            tokens,
            lengths,
            targets,
        })
    });
    BucketedDataset::new(rows, epoch_size, |row| row.tokens.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_loss_indices_use_the_bucket_width() {
        let tokenizer = Tokenizer::new();
        let row = |text: &str| {
            let (tokens, lengths) = tokenizer.text_to_indices_and_byte_lengths(text);
            MaskingRow {
                tokens,
                lengths,
                targets: vec![true; text.len()],
            }
        };
        let batcher = MaskingBatcher {
            pad_id: tokenizer.pad_id(),
            max_seq_len: 64,
        };
        let batch = batcher.batch(vec![row("é"), row("😀")], &Device::flex());
        let width = 16 * MAX_TOKEN_BYTES;
        assert_eq!(batch.inputs.dims(), [2, 16]);
        assert_eq!(batch.mask_targets.dims(), [2, width]);
        let width = width as i64;
        assert_eq!(
            batch.loss_indices,
            [
                0,
                1,
                width,
                width + 1,
                width + 2,
                width + MAX_TOKEN_BYTES as i64
            ]
        );
    }
}
