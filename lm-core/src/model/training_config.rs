use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct TrainingConfig {
    /// Select next-token training when true, or character-mask training when false.
    pub autoregressive: bool,
    /// The dataset used to train the model. Must match the `autoregressive` field.
    pub train_dataset: PathBuf,
    /// The dataset used to test the model during training. Must match the `autoregressive` field.
    pub validate_dataset: PathBuf,
    /// The size of the batches used while sampling the dataset. Ideally, batch size should be scaled to maximize the use of GPU memory and utilization.
    pub batch_size: usize,
    /// Number of microbatches per optimizer update.
    pub gradient_accumulation: usize,
    pub learning_rate: f64,
    pub optim_beta_1: f64,
    pub optim_beta_2: f64,
    pub optim_epsilon: f64,
    pub optim_weight_decay: f64,
    pub lr_warmup_duration: usize,
    /// How many total checkpoints to train on.
    pub checkpoints: usize,
    /// The period between checkpoints in samples.
    pub checkpoint_period: usize,
    /// The number of samples to perform while testing the model during training.
    pub validation_duration: usize,
}
