use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use burn::Tensor;
use burn::data::dataloader::batcher::Batcher;
use burn::data::dataloader::{DataLoader, DataLoaderBuilder};
use burn::data::dataset::transform::{SamplerDataset, SamplerDatasetOptions};
use burn::data::dataset::{Dataset, DatasetError};
use burn::prelude::Device;
use burn::tensor::TensorData;
use burn::tensor::ops::PadMode;
use parquet::file::reader::SerializedFileReader;
use parquet::record::{ListAccessor, RowAccessor};

use super::model_inner::BatchItem;
use super::tensor_utils::int_seq_to_tensor;
use super::tokenizer::{MAX_TOKEN_BYTES, Tokenizer};

/// Create a sampled loader for a Parquet file with a string and a boolean list per row.
/// Each boolean must correspond to one UTF-8 byte in the string. Empty rows
/// are skipped. The loader samples with replacement for `epoch_size` items.
///
/// # Panics
/// Panics if the file cannot be read or its rows do not contain a string and boolean list.
pub fn create_masking_dataloader(
    device: Device,
    batch_size: usize,
    tokenizer: Tokenizer,
    max_seq_len: usize,
    epoch_size: usize,
    source: impl AsRef<Path>,
) -> Arc<dyn DataLoader<BatchItem>> {
    let dataset = ParquetDataset::load_from_file(source.as_ref());
    let options = SamplerDatasetOptions::default()
        .with_replacement()
        .with_fixed_size(epoch_size);
    DataLoaderBuilder::new(MaskingBatcher {
        tokenizer,
        max_seq_len,
    })
    .set_device(device)
    .batch_size(batch_size)
    .num_workers(8)
    .build(SamplerDataset::new(dataset, options))
}

#[derive(Debug, Clone)]
struct UnbatchedItem {
    text: String,
    targets: Vec<bool>,
}

struct MaskingBatcher {
    tokenizer: Tokenizer,
    max_seq_len: usize,
}

impl Batcher<UnbatchedItem, BatchItem> for MaskingBatcher {
    fn batch(&self, items: Vec<UnbatchedItem>, device: &Device) -> BatchItem {
        let batch_size = items.len();
        let width = self.max_seq_len * MAX_TOKEN_BYTES;
        let encoded: Vec<_> = items
            .iter()
            .map(|item| {
                let (indices, lengths) =
                    self.tokenizer.text_to_indices_and_byte_lengths(&item.text);
                let tokens = int_seq_to_tensor(indices, device.clone());
                let length = lengths.len();
                (
                    tokens.pad(
                        [(0, self.max_seq_len - length)],
                        PadMode::Constant(self.tokenizer.pad_id() as f32),
                    ),
                    lengths,
                )
            })
            .collect();
        let targets: Vec<i64> = items
            .iter()
            .zip(&encoded)
            .flat_map(|(item, (_, lengths))| {
                let mut labels = item.targets.iter().copied();
                let row: Vec<_> = lengths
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
                    width - lengths.len() * MAX_TOKEN_BYTES,
                ))
            })
            .collect();
        let loss_indices = encoded
            .iter()
            .enumerate()
            .flat_map(|(row, (_, lengths))| {
                lengths
                    .iter()
                    .enumerate()
                    .flat_map(move |(token, &length)| {
                        (0..length).map(move |offset| {
                            (row * width + token * MAX_TOKEN_BYTES + offset) as i64
                        })
                    })
            })
            .collect();
        BatchItem {
            inputs: Tensor::cat(encoded.into_iter().map(|(tokens, _)| tokens).collect(), 0),
            autoregressive_targets: Tensor::empty([0, 0], device),
            mask_targets: Tensor::from_data(TensorData::new(targets, [batch_size, width]), device),
            loss_indices,
        }
    }
}

struct ParquetDataset {
    rows: Vec<UnbatchedItem>,
}

impl ParquetDataset {
    fn load_from_file(path: &Path) -> Self {
        let file = File::open(path).expect("cannot open masking dataset");
        let reader = SerializedFileReader::new(file).expect("invalid masking Parquet file");
        let rows: Vec<_> = reader
            .into_iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let row_number = index + 1;
                let row = row.unwrap_or_else(|error| panic!("masking row {row_number}: {error}"));
                let text = row.get_string(0).unwrap_or_else(|error| {
                    panic!("masking row {row_number}: expected a string: {error}")
                });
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
                Some(UnbatchedItem {
                    text: text.clone(),
                    targets,
                })
            })
            .collect();
        Self { rows }
    }
}

impl Dataset<UnbatchedItem> for ParquetDataset {
    fn get(&self, index: usize) -> Result<UnbatchedItem, DatasetError> {
        Ok(self.rows[index].clone())
    }

    fn len(&self) -> usize {
        self.rows.len()
    }
}
