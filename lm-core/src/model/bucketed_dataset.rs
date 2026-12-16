use std::collections::BTreeMap;

use burn::data::dataset::{Dataset, DatasetError};
use rand::Rng;
use rand::distr::{Distribution, weighted::WeightedIndex};
use rand::seq::IndexedRandom;

const BUCKET_WIDTH: usize = 16;

pub fn batch_width(longest: usize, max_seq_len: usize) -> usize {
    longest
        .max(1)
        .next_multiple_of(BUCKET_WIDTH)
        .min(max_seq_len)
}

/// Samples each batch from one length bucket, with replacement. Weighting buckets by
/// population gives every row the same marginal probability, including in short batches.
pub struct BucketedDataset<T> {
    buckets: Vec<Vec<T>>,
    distribution: WeightedIndex<usize>,
    epoch_size: usize,
}

impl<T> BucketedDataset<T> {
    pub fn new(
        rows: impl IntoIterator<Item = T>,
        epoch_size: usize,
        token_count: impl Fn(&T) -> usize,
    ) -> Self {
        let mut by_length = BTreeMap::<_, Vec<_>>::new();
        for row in rows {
            let bucket = token_count(&row).saturating_sub(1) / BUCKET_WIDTH;
            by_length.entry(bucket).or_default().push(row);
        }
        let buckets: Vec<_> = by_length.into_values().collect();
        let distribution = WeightedIndex::new(buckets.iter().map(Vec::len))
            .expect("training or validation dataset has no rows");
        Self {
            buckets,
            distribution,
            epoch_size,
        }
    }

    fn sample_bucket(&self, rng: &mut impl Rng) -> &[T] {
        &self.buckets[self.distribution.sample(rng)]
    }
}

impl<T: Clone + Send + Sync> Dataset<T> for BucketedDataset<T> {
    fn get(&self, index: usize) -> Result<T, DatasetError> {
        assert!(index < self.epoch_size);
        let mut rng = rand::rng();
        let bucket = self.sample_bucket(&mut rng);
        Ok(bucket.choose(&mut rng).unwrap().clone())
    }

    // Burn's fixed-size batch strategy requests all rows for a batch in one call.
    fn get_many(&self, indexes: Vec<usize>) -> Result<Vec<T>, DatasetError> {
        let mut rng = rand::rng();
        let bucket = self.sample_bucket(&mut rng);
        Ok(indexes
            .into_iter()
            .map(|index| {
                assert!(index < self.epoch_size);
                bucket.choose(&mut rng).unwrap().clone()
            })
            .collect())
    }

    fn len(&self) -> usize {
        self.epoch_size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burn::data::dataloader::{DataLoaderBuilder, batcher::Batcher};
    use burn::prelude::Device;

    #[test]
    fn sample_by_population_not_length_or_number_of_buckets() {
        let dataset = BucketedDataset::new([1, 15, 16, 49], 100, |&n| n);
        assert_eq!(dataset.buckets, [vec![1, 15, 16], vec![49]]);
        assert!(dataset.distribution.weights().eq([3, 1]));
    }

    #[test]
    fn burn_workers_sample_one_bucket_per_batch_including_the_remainder() {
        struct Rows;
        impl Batcher<usize, Vec<usize>> for Rows {
            fn batch(&self, items: Vec<usize>, _: &Device) -> Vec<usize> {
                items
            }
        }

        let dataset = BucketedDataset::new([16, 17, 48], 103, |&n| n);
        let loader = DataLoaderBuilder::new(Rows)
            .set_device(Device::flex())
            .batch_size(10)
            .num_workers(2)
            .build(dataset);
        let batches = loader.iter().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(batches.len(), 11);
        assert_eq!(batches.iter().map(Vec::len).sum::<usize>(), 103);
        for batch in batches {
            assert!(batch.iter().all(|&length| length == batch[0]));
        }
    }
}
