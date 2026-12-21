use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct TrainingConfig {
    /// Select next-token training when true, or character-mask training when false.
    pub autoregressive: bool,
    /// For next-token training, score only tokens entirely after this character and EOS.
    /// Each row must contain exactly one separator and at least one rewrite token
    /// after truncation. Omit this field to score all targets and allow random cropping.
    pub loss_after_char: Option<char>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loss_after_char_is_optional() {
        let mut config = serde_json::json!({
            "autoregressive": true, "train_dataset": "train", "validate_dataset": "test",
            "batch_size": 1, "gradient_accumulation": 1, "learning_rate": 0.001,
            "optim_beta_1": 0.9, "optim_beta_2": 0.99, "optim_epsilon": 1e-8,
            "optim_weight_decay": 0.0, "lr_warmup_duration": 1, "checkpoints": 1,
            "checkpoint_period": 1, "validation_duration": 1
        });
        let parse = |value| {
            serde_json::from_value::<TrainingConfig>(value)
                .unwrap()
                .loss_after_char
        };
        assert_eq!(parse(config.clone()), None);
        config["loss_after_char"] = serde_json::Value::Null;
        assert_eq!(parse(config.clone()), None);
        config["loss_after_char"] = "→".into();
        assert_eq!(parse(config), Some('→'));
    }
}
