use std::io::{Read, Write};
use std::task::Wake;

use burn::Tensor;
#[cfg(feature = "train")]
use burn::lr_scheduler::linear::LinearLrSchedulerConfig;
use burn::module::Module;
use burn::nn::transformer::{TransformerEncoderAutoregressiveCache, TransformerEncoderConfig};
use burn::nn::{EmbeddingConfig, LinearConfig};
#[cfg(feature = "train")]
use burn::optim::{AdamConfig, decay::WeightDecayConfig};
use burn::prelude::Device;
use burn::store::{BurnpackStore, ModuleRecord, ModuleSnapshot};
use burn::tensor::activation::softmax;
use burn::tensor::ops::PadMode;
use burn::tensor::{Bool, Bytes, Float, Int, TensorData};
#[cfg(feature = "train")]
use burn::train::{
    Learner, SupervisedTraining,
    checkpoint::FileCheckpointer,
    metric::{LearningRateMetric, LossMetric},
};

#[cfg(feature = "train")]
use self::autoregressive_dataloader::create_autoregressive_dataloader;
#[cfg(feature = "train")]
use self::lora_weights::LoraCheckpointer;
#[cfg(feature = "train")]
use self::masking_dataloader::create_masking_dataloader;
use self::model_inner::ModelInner;
use self::tokenizer::Tokenizer;

#[cfg(feature = "train")]
mod autoregressive_dataloader;
#[cfg(feature = "train")]
mod bucketed_dataset;
mod lora;
mod lora_config;
mod lora_weights;
#[cfg(feature = "train")]
mod masking_dataloader;
mod model_config;
mod model_inner;
mod sampling_config;
mod sampling_modifiers;
mod tensor_utils;
mod tokenizer;
#[cfg(feature = "train")]
mod training_config;

pub use lora_config::LoraConfig;
pub use model_config::ModelConfig;
pub use sampling_config::{SamplingConfig, SamplingMode};
#[cfg(feature = "train")]
pub use training_config::TrainingConfig;

#[derive(Clone)]
pub struct Model {
    inner: ModelInner,
    config: ModelConfig,
    device: Device,
    tokenizer: Tokenizer,
}

impl Model {
    /// Same as [`Self::new`], but setup for CPU only.
    pub fn new_cpu(config: ModelConfig, prepare_for_training: bool) -> Self {
        Self::new(config, &Device::flex(), prepare_for_training)
    }

    pub fn new(config: ModelConfig, device: &Device, prepare_for_training: bool) -> Self {
        let tokenizer = Tokenizer::new();

        let device = if prepare_for_training {
            #[cfg(not(feature = "train"))]
            panic!("Training requires the `train` feature");
            #[cfg(feature = "train")]
            device.clone().autodiff()
        } else {
            device.clone()
        };

        Self {
            inner: ModelInner {
                embedding: EmbeddingConfig::new(
                    tokenizer.vocab_size(),
                    config.embedding_dimensions,
                )
                .init(&device),
                pos_embedding: EmbeddingConfig::new(
                    config.max_seq_len,
                    config.embedding_dimensions,
                )
                .init(&device),
                transformer: TransformerEncoderConfig::new(
                    config.embedding_dimensions,
                    config.hidden_size,
                    config.attention_heads,
                    config.transformer_blocks,
                )
                .with_dropout(0.0)
                .with_norm_first(true)
                .init(&device),
                resizer: LinearConfig::new(config.embedding_dimensions, tokenizer.vocab_size())
                    .init(&device),
                lora_config: None,
                pad_idx: tokenizer.pad_id(),
            },
            config,
            device: device.clone(),
            tokenizer,
        }
    }

    pub fn load_from_weights(&mut self, weights: Vec<u8>) {
        let bytes = Bytes::from_bytes_vec(weights).shared();
        let mut store = BurnpackStore::from_bytes(Some(bytes));

        // Load only base parameters, even when LoRA is active.
        let config = self.inner.lora_config;
        let factors = config.map(|_| {
            self.inner
                .clone()
                .into_record_group(lora::factor_group(self.inner.transformer.layers.len()))
        });
        let mut base = lora::remove(self.inner.clone());
        base.load_from(&mut store).unwrap();
        if let Some(config) = config {
            base = lora::attach(base, config).load_record(factors.unwrap().allow_partial(true));
        }
        self.inner = base;
    }

    pub fn load_empty_lora_weights(&mut self, config: LoraConfig) {
        self.inner = lora::attach(self.inner.clone().fork(&self.device), config);
    }

    pub fn load_lora_from_weights(&mut self, weights: Vec<u8>, config: LoraConfig) {
        self.inner = lora_weights::load(weights, config, &self.inner, &self.device);
    }

    pub fn unload_lora(&mut self) {
        self.inner = lora::remove(self.inner.clone());
    }

    /// Classify each UTF-8 byte using the logits of its token.
    /// A positive logit is true. Empty text produces an empty mask.
    ///
    /// # Panics
    /// Panics if the input exceeds the model's token capacity.
    pub fn mask(&self, text: &str) -> Vec<bool> {
        self.mask_logits(text)
            .into_iter()
            .map(|logit| logit > 0.0)
            .collect()
    }

    /// Return a byte mask, or `None` when the text exceeds the model's token capacity.
    pub fn try_mask(&self, text: &str) -> Option<Vec<bool>> {
        let (indices, _) = self.tokenizer.text_to_indices_and_byte_lengths(text);
        if indices.len() > self.config.max_seq_len {
            return None;
        }
        Some(self.mask(text))
    }

    /// Return one non-causal binary-classification logit per UTF-8 byte.
    ///
    /// # Panics
    /// Panics if the input exceeds the model's token capacity.
    pub fn mask_logits(&self, text: &str) -> Vec<f32> {
        if text.is_empty() {
            return Vec::new();
        }
        let (indices, lengths) = self.tokenizer.text_to_indices_and_byte_lengths(text);
        let inputs = tensor_utils::int_seq_to_tensor(indices, self.device.clone());
        assert!(
            inputs.dims()[1] <= self.config.max_seq_len,
            "text exceeds token capacity"
        );
        let inference = self
            .inner
            .lora_config
            .map(|_| self.inner.clone().valid().materialize());
        let inner = inference.as_ref().unwrap_or(&self.inner);
        let logits = inner.forward_infer(
            inputs,
            &mut inner.transformer.new_autoregressive_cache(),
            false,
        );
        let logits = logits
            .slice_dim(1, 0..tokenizer::MAX_TOKEN_BYTES)
            .into_data()
            .try_to_vec::<f32>()
            .unwrap();
        logits
            .chunks_exact(tokenizer::MAX_TOKEN_BYTES)
            .zip(lengths)
            .flat_map(|(row, length)| row[..length].iter().copied())
            .collect()
    }

    /// Stream up to `tok_limit` tokens, using the prompt itself as the rewrite source.
    pub fn completion(
        &mut self,
        text: &str,
        sampling_config: &SamplingConfig,
        on_tok_complete: impl FnMut(&[u8]),
        tok_limit: usize,
    ) -> Vec<u8> {
        print!("{text}");
        self.generate(text, text, sampling_config, on_tok_complete, tok_limit)
            .0
    }

    /// Generate a complete replacement. Prompt formatting is not part of the
    /// protected source. Return `None` rather than a truncated rewrite.
    pub fn rewrite(
        &self,
        prompt: &str,
        source: &str,
        sampling_config: &SamplingConfig,
    ) -> Option<Vec<u8>> {
        // Editable characters can repeat indefinitely. Allow one token per
        // source byte plus a full context of edits and the end token.
        let limit = if matches!(sampling_config.mode, SamplingMode::LimitEditChars { .. }) {
            source
                .len()
                .saturating_add(self.config.max_seq_len)
                .saturating_add(1)
        } else {
            usize::MAX
        };
        let (bytes, finished) = self.generate(prompt, source, sampling_config, |_| {}, limit);
        finished.then_some(bytes)
    }

    /// Return the generated bytes and whether the model reached end-of-sequence.
    fn generate(
        &self,
        prompt: &str,
        source: &str,
        sampling_config: &SamplingConfig,
        mut on_tok_complete: impl FnMut(&[u8]),
        tok_limit: usize,
    ) -> (Vec<u8>, bool) {
        let mut modifier =
            sampling_modifiers::for_mode(&sampling_config.mode, source, &self.tokenizer);
        // Autoregressive inference needs at least one prompt token.
        let prompt = if prompt.is_empty()
            && matches!(sampling_config.mode, SamplingMode::LimitEditChars { .. })
        {
            "\n"
        } else {
            prompt
        };
        let mut idxs = self.tokenizer.text_to_tensor(prompt, self.device.clone());
        let inference = self
            .inner
            .lora_config
            .map(|_| self.inner.clone().valid().materialize());
        let inner = inference.as_ref().unwrap_or(&self.inner);
        let mut ar_cache = inner.transformer.new_autoregressive_cache();

        let mut output_bytes = Vec::new();

        for _ in 0..tok_limit {
            let [batch_size, cur_len] = idxs.dims();
            assert_eq!(batch_size, 1);

            let truncated_idxs = if cur_len > self.config.max_seq_len {
                // A shifted window is no longer an extension of the cached prefix.
                ar_cache = inner.transformer.new_autoregressive_cache();
                let start = cur_len - self.config.max_seq_len;
                idxs.clone().slice_dim(1, start..cur_len)
            } else {
                idxs.clone()
            };

            let logits = inner.forward_next_token(truncated_idxs, &mut ar_cache);
            let logits = modifier.modify_logits(idxs.clone(), logits);
            let Some(next_tok) = self.sample(logits, sampling_config) else {
                break;
            };

            if next_tok as usize == self.tokenizer.pad_id() {
                return (output_bytes, true);
            }

            let next_tok_tens = Tensor::<2, Int>::from_data([[next_tok]], &self.device);
            idxs = Tensor::cat(vec![idxs, next_tok_tens], 1);

            let new_bytes = self.tokenizer.indices_to_bytes(&[next_tok]);
            on_tok_complete(&new_bytes);
            output_bytes.extend(new_bytes);
        }

        (output_bytes, false)
    }

    fn sample(&self, logits: Tensor<2, Float>, sampling_config: &SamplingConfig) -> Option<u32> {
        if !sampling_config.temperature.is_finite() || sampling_config.temperature <= 0.0 {
            return None;
        }

        // Apply top_p.
        let softmaxed = softmax(logits.clone(), 1);
        let next_token_probs = softmaxed.squeeze::<1>();
        let token_probability_pairs = Self::compute_descending_probability_list(next_token_probs);

        let vocab_size = logits.dims()[1];
        let mut excluded = vec![false; vocab_size];
        let mut cumulative = 0.0;

        for &(tok_id, probability) in &token_probability_pairs {
            excluded[tok_id as usize] = cumulative >= sampling_config.top_p;
            cumulative += probability;
        }

        let mask =
            Tensor::<2, Bool>::from_data(TensorData::new(excluded, [1, vocab_size]), &self.device);

        let top_p_filtered = logits.mask_fill(mask, f64::NEG_INFINITY);

        // Apply temperature
        let temperature_applied = top_p_filtered.div_scalar(sampling_config.temperature);

        // Apply final softmax
        let final_probs = softmax(temperature_applied, 1).squeeze::<1>();
        let mut candidates = Self::compute_descending_probability_list(final_probs)
            .into_iter()
            .filter(|(_, prob)| prob.is_finite() && *prob > 0.0)
            .peekable();
        let fallback = candidates.peek()?.0;

        // Actually sample
        let l = rand::random_range(0.0..=1.0);
        let mut cumulative_prob = 0.0;

        for (tok_id, prob) in candidates {
            cumulative_prob += prob;

            if cumulative_prob >= l {
                return Some(tok_id);
            }
        }

        Some(fallback)
    }

    // From an already softmaxed logit tensor, produce a sorted list of token IDs with their associated probabilities, with the most likely
    // tokens first.
    fn compute_descending_probability_list(probs: Tensor<1>) -> Vec<(u32, f64)> {
        let data: Vec<f32> = probs.to_data().try_to_vec().unwrap();
        let mut token_probability_pairs: Vec<(u32, f64)> = data
            .into_iter()
            .enumerate()
            .map(|(i, v)| (i as u32, v as f64))
            .collect();

        token_probability_pairs.sort_by(|(_, a), (_, b)| b.total_cmp(a));
        token_probability_pairs
    }

    /// Train the model using the supplied datasets and checkpoint settings.
    /// Autoregressive datasets contain text; mask datasets contain text and a
    /// boolean list with one label per UTF-8 byte. Available only with
    /// the `train` feature.
    #[cfg(feature = "train")]
    pub fn train(&mut self, config: TrainingConfig) {
        assert!(
            config.gradient_accumulation > 0,
            "gradient accumulation must be positive"
        );
        assert!(
            config.autoregressive || config.loss_after_char.is_none(),
            "loss_after_char requires autoregressive training"
        );
        self.inner = self.inner.clone().fork(&self.device).train();
        let create_loader = |source: std::path::PathBuf, epoch_size| {
            if config.autoregressive {
                create_autoregressive_dataloader(
                    self.device.clone(),
                    config.batch_size,
                    self.tokenizer.clone(),
                    self.config.max_seq_len,
                    epoch_size,
                    source,
                    config.loss_after_char,
                )
            } else {
                create_masking_dataloader(
                    self.device.clone(),
                    config.batch_size,
                    self.tokenizer.clone(),
                    self.config.max_seq_len,
                    epoch_size,
                    source,
                )
            }
        };
        let train_loader = create_loader(config.train_dataset.clone(), config.checkpoint_period);
        let validate_loader =
            create_loader(config.validate_dataset.clone(), config.validation_duration);

        let optim = AdamConfig::new()
            .with_beta_1(config.optim_beta_1 as f32)
            .with_beta_2(config.optim_beta_2 as f32)
            .with_epsilon(config.optim_epsilon as f32)
            .with_weight_decay(Some(WeightDecayConfig::new(
                config.optim_weight_decay as f32,
            )))
            .init();

        let lr_scheduler = LinearLrSchedulerConfig::new(
            config.learning_rate / 1000.0,
            config.learning_rate,
            config.lr_warmup_duration,
        )
        .init()
        .unwrap();

        let training = SupervisedTraining::new("./checkpoints", train_loader, validate_loader)
            .metric_train_numeric(LossMetric::new())
            .metric_valid_numeric(LossMetric::new())
            .metric_train_numeric(LearningRateMetric::new())
            .grads_accumulation(config.gradient_accumulation)
            .num_epochs(config.checkpoints)
            .summary();

        let training = if self.inner.lora_config.is_some() {
            let directory = "./checkpoints/checkpoint";
            training.with_custom_checkpointers(
                LoraCheckpointer::new(directory, self.config.transformer_blocks),
                FileCheckpointer::new(directory, "optim"),
                FileCheckpointer::new(directory, "scheduler"),
            )
        } else {
            training.with_default_checkpointers()
        };
        let result = training.launch(Learner::new(self.inner.clone(), optim, lr_scheduler));
        self.inner = result.model.valid();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burn::module::{ModuleMapper, Param, ParamId};
    use burn::tensor::Tolerance;

    fn small_model(device: &Device) -> ModelInner {
        ModelInner {
            embedding: EmbeddingConfig::new(8, 4).init(device),
            pos_embedding: EmbeddingConfig::new(4, 4).init(device),
            transformer: TransformerEncoderConfig::new(4, 8, 2, 1)
                .with_dropout(0.0)
                .with_norm_first(true)
                .init(device),
            resizer: LinearConfig::new(4, 8).init(device),
            lora_config: None,
            pad_idx: 0,
        }
    }

    fn mask_model(max_seq_len: usize) -> Model {
        Model::new_cpu(
            ModelConfig {
                embedding_dimensions: 4,
                transformer_blocks: 1,
                attention_heads: 2,
                hidden_size: 8,
                max_seq_len,
            },
            false,
        )
    }

    fn sampling_fixture(end_bias: f32) -> Model {
        let mut model = mask_model(3);
        let mut bias = vec![0.0f32; model.tokenizer.vocab_size()];
        bias[model.tokenizer.text_to_indices("x")[0] as usize] = 90.0;
        bias[model.tokenizer.pad_id()] = end_bias;
        bias[model.tokenizer.text_to_indices("a")[0] as usize] = 30.0;
        model.inner.resizer.weight = model.inner.resizer.weight.map(|t| t.zeros_like());
        model.inner.resizer.bias = model
            .inner
            .resizer
            .bias
            .map(|param| param.map(|_| Tensor::from_floats(bias.as_slice(), &model.device)));

        model
    }

    fn edit_config(edit: char, max_consecutive_edits: usize) -> SamplingConfig {
        SamplingConfig {
            top_p: 0.01,
            temperature: 1.0,
            mode: SamplingMode::LimitEditChars {
                edit_only: vec![edit],
                max_consecutive_edits: std::num::NonZeroUsize::new(max_consecutive_edits),
            },
        }
    }

    #[test]
    fn structured_rewrite_masks_before_top_p_and_stops_only_after_the_source() {
        let model = sampling_fixture(60.0);
        let config = edit_config(',', 0);
        assert_eq!(model.rewrite("a,\n", "a,", &config).unwrap(), b"a");
        assert_eq!(model.rewrite("", "", &config).unwrap(), b"");
        // An endless series of allowed edits must not become a partial replacement.
        assert_eq!(model.rewrite("a\n", "a", &edit_config('x', 0)), None);
    }

    #[test]
    fn sampling_does_not_pick_masked_tokens() {
        let model = sampling_fixture(60.0);
        let logits = Tensor::from_floats([[f32::NEG_INFINITY, 0.0]], &model.device);
        let mut config = edit_config(',', 0);
        assert_eq!(model.sample(logits.clone(), &config), Some(1));
        config.top_p = 0.0;
        assert_eq!(model.sample(logits, &config), None);
        assert_eq!(model.rewrite("a", "a", &config), None);
    }

    #[test]
    fn dry_penalizes_repetition_without_constraining_rewrites() {
        let mut model = sampling_fixture(60.0);
        let config = SamplingConfig {
            top_p: 0.01,
            temperature: 1.0,
            mode: SamplingMode::Dry {
                dry_allowed_length: 1,
                dry_multiplier: 100.0,
                dry_base: 2.0,
            },
        };
        assert_eq!(model.completion("a", &config, |_| {}, 1), b"x");
        // Penalize the favored "x" token that followed an earlier "!".
        assert_eq!(model.completion("!x!", &config, |_| {}, 1), b"");
    }

    #[test]
    fn unrestricted_sampling_lasts_one_token_and_can_repeat() {
        let mut model = sampling_fixture(60.0);
        assert_eq!(
            model.completion("z", &edit_config('a', 2), |_| {}, 7),
            b"aaxaaxa"
        );
    }

    #[test]
    fn unrestricted_sampling_allows_early_end_of_sequence() {
        let model = sampling_fixture(120.0);
        assert_eq!(
            model.rewrite("a\n", "a", &edit_config('x', 2)).unwrap(),
            b"xx"
        );
    }

    #[test]
    fn checked_mask_rejects_oversized_input() {
        let model = mask_model(1);
        assert!(model.try_mask("hello world").is_none());
        assert_eq!(model.try_mask(""), Some(Vec::new()));
    }

    #[test]
    fn mask_uses_each_token_row_and_utf8_byte_count() {
        let mut model = mask_model(16);
        let text = "é😀a";
        let inputs = model.tokenizer.text_to_tensor(text, model.device.clone());
        let logits = model.inner.forward_infer(
            inputs,
            &mut model.inner.transformer.new_autoregressive_cache(),
            false,
        );
        let (_, lengths) = model.tokenizer.text_to_indices_and_byte_lengths(text);
        let rows = logits
            .slice_dim(1, 0..tokenizer::MAX_TOKEN_BYTES)
            .into_data()
            .try_to_vec::<f32>()
            .unwrap();
        let expected: Vec<bool> = rows
            .chunks_exact(tokenizer::MAX_TOKEN_BYTES)
            .zip(&lengths)
            .flat_map(|(row, &length)| row[..length].iter().map(|&x| x > 0.0))
            .collect();
        assert_eq!(expected.len(), text.len());
        assert_eq!(model.mask(text), expected);
        model.inner.resizer.weight = model.inner.resizer.weight.map(|t| t.zeros_like());
        model.inner.resizer.bias = model.inner.resizer.bias.map(|bias| {
            bias.map(|t| {
                let values = Tensor::<1>::from_floats([-1.0, 0.0, 1.0], &model.device);
                t.zeros_like()
                    .slice_assign(std::array::from_fn::<_, 1, _>(|_| 0..3), values)
            })
        });
        let expected: Vec<bool> = lengths
            .into_iter()
            .flat_map(|length| (0..length).map(|index| index == 2))
            .collect();
        assert_eq!(model.mask(text), expected);
        assert!(model.mask("").is_empty());
    }

    #[test]
    #[should_panic(expected = "text exceeds token capacity")]
    fn mask_rejects_too_many_tokens() {
        mask_model(1).mask("hello world");
    }

    #[test]
    fn next_token_logits_match_the_last_row_of_full_inference() {
        let device = Device::flex();
        let model = small_model(&device);
        let tokens = Tensor::<2, Int>::from_data([[1, 2, 3, 4]], &device);
        let mut full_cache = model.transformer.new_autoregressive_cache();
        let mut next_cache = model.transformer.new_autoregressive_cache();

        for len in 1..=tokens.dims()[1] {
            let input = tokens.clone().slice_dim(1, 0..len);
            let expected = model
                .forward_infer(input.clone(), &mut full_cache, true)
                .slice_dim(0, len - 1);
            let actual = model.forward_next_token(input, &mut next_cache);
            actual
                .into_data()
                .assert_approx_eq::<f32>(&expected.into_data(), Tolerance::default());
        }
    }

    #[test]
    fn non_autoregressive_attention_uses_future_tokens() {
        let device = Device::flex();
        let model = small_model(&device);
        let a = Tensor::<2, Int>::from_data([[1, 2]], &device);
        let b = Tensor::<2, Int>::from_data([[1, 3]], &device);
        let output = |input, autoregressive| {
            model
                .forward_infer(
                    input,
                    &mut model.transformer.new_autoregressive_cache(),
                    autoregressive,
                )
                .slice_dim(0, 0..1)
        };
        let causal_a = output(a.clone(), true);
        let causal_b = output(b.clone(), true);
        causal_a
            .into_data()
            .assert_approx_eq::<f32>(&causal_b.into_data(), Tolerance::default());
        let difference = (output(a, false) - output(b, false))
            .abs()
            .sum()
            .into_scalar::<f32>();
        assert!(difference > 1e-6);
    }

    #[cfg(feature = "train")]
    #[test]
    fn mask_training_ignores_padding_and_backpropagates() {
        let device = Device::flex().autodiff();
        let mut model = small_model(&device);
        model.resizer = LinearConfig::new(4, tokenizer::MAX_TOKEN_BYTES).init(&device);
        let inputs = Tensor::<2, Int>::from_data([[1, 2, 0]], &device);
        let mut labels = vec![0i32; 3 * tokenizer::MAX_TOKEN_BYTES];
        labels[0] = 1;
        let targets_a = Tensor::<2, Int>::from_data(
            TensorData::new(labels.clone(), [1, labels.len()]),
            &device,
        );
        labels.resize(4 * tokenizer::MAX_TOKEN_BYTES, 1);
        labels[2 * tokenizer::MAX_TOKEN_BYTES] = 1;
        let targets_b = Tensor::<2, Int>::from_data(
            TensorData::new(labels.clone(), [1, labels.len()]),
            &device,
        );
        let batch = |inputs, targets, indices: &[i64]| model_inner::BatchItem {
            inputs,
            autoregressive_targets: Tensor::empty([0, 0], &device),
            mask_targets: targets,
            loss_indices: indices.to_vec(),
        };
        let loss_a = model.forward_train_mask(batch(
            inputs.clone(),
            targets_a.clone(),
            &[0, tokenizer::MAX_TOKEN_BYTES as i64],
        ));
        let different_padding = Tensor::<2, Int>::from_data([[1, 2, 0, 0]], &device);
        let loss_b = model.forward_train_mask(batch(
            different_padding,
            targets_b,
            &[0, tokenizer::MAX_TOKEN_BYTES as i64],
        ));
        let empty_loss = model.forward_train_mask(batch(inputs, targets_a, &[]));
        assert_eq!(empty_loss.into_scalar::<f32>(), 0.0);
        assert!((loss_a.clone().into_scalar::<f32>() - loss_b.into_scalar::<f32>()).abs() < 1e-6);
        let grads = loss_a.backward();
        assert!(model.resizer.weight.val().grad(&grads).is_some());
    }

    fn projections(model: &ModelInner) -> Vec<&Param<Tensor<2>>> {
        model
            .transformer
            .layers
            .iter()
            .flat_map(|layer| {
                [
                    &layer.mha.query.weight,
                    &layer.mha.key.weight,
                    &layer.mha.value.weight,
                    &layer.mha.output.weight,
                    &layer.pwff.linear_inner.weight,
                    &layer.pwff.linear_outer.weight,
                ]
            })
            .chain(std::iter::once(&model.resizer.weight))
            .collect()
    }

    /// Set only LoRA up-projection factors to nonzero values for inference tests.
    struct NonzeroFactors(Vec<ParamId>);

    impl ModuleMapper for NonzeroFactors {
        fn map_float<const D: usize>(&mut self, param: Param<Tensor<D>>) -> Param<Tensor<D>> {
            if self.0.contains(&param.id) {
                param.map(|tensor| tensor.ones_like() * 0.1)
            } else {
                param
            }
        }
    }

    fn with_nonzero_lora(base: ModelInner) -> ModelInner {
        let model = lora::attach(
            base,
            LoraConfig {
                rank: 2,
                alpha: 2.0,
            },
        );
        let factors = projections(&model)
            .iter()
            .map(|weight| weight.adapter().unwrap().b.id)
            .collect();
        model.map(&mut NonzeroFactors(factors))
    }

    #[test]
    fn merged_lora_matches_inference_and_preserves_original_adapters() {
        let device = Device::flex();
        let model = with_nonzero_lora(small_model(&device));
        let merged = model.clone().valid().materialize();
        assert!(
            projections(&merged)
                .iter()
                .all(|weight| weight.adapter().is_none())
        );
        assert!(
            projections(&model)
                .iter()
                .all(|weight| weight.adapter().is_some())
        );
        for weight in projections(&model) {
            assert!(
                weight
                    .adapter()
                    .unwrap()
                    .delta()
                    .abs()
                    .sum()
                    .into_scalar::<f32>()
                    > 0.0
            );
        }

        let mut original_cache = model.transformer.new_autoregressive_cache();
        let mut merged_cache = merged.transformer.new_autoregressive_cache();
        for tokens in [vec![1, 2], vec![1, 2, 3]] {
            let input = Tensor::<1, Int>::from_data(tokens.as_slice(), &device).unsqueeze::<2>();
            let expected = model.forward_infer(input.clone(), &mut original_cache, true);
            merged
                .forward_infer(input, &mut merged_cache, true)
                .into_data()
                .assert_approx_eq::<f32>(&expected.into_data(), Tolerance::default());
        }
    }

    #[test]
    fn unloading_after_materialization_restores_base_output() {
        let device = Device::flex();
        let base = small_model(&device);
        let model = with_nonzero_lora(base.clone());
        let _merged = model.clone().valid().materialize();
        let restored = lora::remove(model);
        assert!(
            projections(&restored)
                .iter()
                .all(|weight| weight.adapter().is_none())
        );
        let input = Tensor::<2, Int>::from_data([[1, 2]], &device);
        let expected = base.forward_infer(
            input.clone(),
            &mut base.transformer.new_autoregressive_cache(),
            true,
        );
        restored
            .forward_infer(
                input,
                &mut restored.transformer.new_autoregressive_cache(),
                true,
            )
            .into_data()
            .assert_approx_eq::<f32>(&expected.into_data(), Tolerance::default());
    }
}
