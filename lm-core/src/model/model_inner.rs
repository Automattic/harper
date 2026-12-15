use burn::Tensor;
use burn::nn::attention::generate_autoregressive_mask;
#[cfg(feature = "train")]
use burn::nn::loss::{BinaryCrossEntropyLossConfig, CrossEntropyLoss};
use burn::nn::transformer::{
    TransformerEncoder, TransformerEncoderAutoregressiveCache, TransformerEncoderInput,
};
use burn::nn::{Embedding, Linear};
use burn::tensor::{Float, Int};
#[cfg(feature = "train")]
use burn::train::metric::{Adaptor, ItemLazy, LossInput};
#[cfg(feature = "train")]
use burn::train::{InferenceStep, TrainOutput, TrainStep};

use burn::module::Module;

use super::LoraConfig;
use super::tensor_utils::int_seq_to_tensor;
#[cfg(feature = "train")]
use super::tokenizer::MAX_TOKEN_BYTES;

/// Input and targets for training. Includes target fields for either autoregressive or masking models.
/// If training an autoregressive model, the mask targets should be empty.
/// If training a masking model, the autoregressive targets should be empty.
/// Inputs have shape `[batch, tokens]`; mask targets have shape `[batch, tokens * MAX_TOKEN_BYTES]`.
#[cfg(feature = "train")]
#[derive(Debug, Clone)]
pub struct BatchItem {
    pub inputs: Tensor<2, Int>,
    pub autoregressive_targets: Tensor<2, Int>,
    pub mask_targets: Tensor<2, Int>,
    pub loss_indices: Vec<i64>,
}

/// The training loss passed to Burn's loss metric.
#[cfg(feature = "train")]
pub struct LossOutput {
    pub loss: Tensor<1, Float>,
}

#[cfg(feature = "train")]
impl Adaptor<LossInput> for LossOutput {
    fn adapt(&self) -> LossInput {
        LossInput::new(self.loss.clone())
    }
}

#[cfg(feature = "train")]
impl ItemLazy for LossOutput {
    fn sync(self) -> Result<Self, burn::tensor::ExecutionError> {
        self.loss.device().flush()?;
        Ok(Self {
            loss: self.loss.without_autodiff(),
        })
    }
}

#[derive(Module, Debug)]
pub struct ModelInner {
    pub embedding: Embedding,
    pub pos_embedding: Embedding,
    pub transformer: TransformerEncoder,
    pub resizer: Linear,
    #[module(skip)]
    pub lora_config: Option<LoraConfig>,
    #[module(skip)]
    pub max_seq_len: usize,
    #[module(skip)]
    pub pad_idx: usize,
}

impl ModelInner {
    /// Embed a sequence of tokens.
    fn embed(&self, tens: Tensor<2, Int>) -> Tensor<3, Float> {
        let norm_embed = self.embedding.forward(tens.clone());
        let [_, seq_len] = tens.dims();

        let pos_embed_row = self.pos_embedding.forward(int_seq_to_tensor(
            (0_u32..seq_len as u32).collect(),
            self.devices().first().unwrap().clone(),
        ));
        let pos_embed = pos_embed_row.repeat_dim(0, norm_embed.dims()[0]);

        norm_embed.add(pos_embed)
    }

    /// Compute flattened token logits. Non-autoregressive inference ignores the cache
    /// and attends to the complete input; autoregressive inference uses the cache.
    pub fn forward_infer(
        &self,
        inputs: Tensor<2, Int>,
        cache: &mut TransformerEncoderAutoregressiveCache,
        autoregressive: bool,
    ) -> Tensor<2, Float> {
        let hidden = self.forward_hidden(inputs, cache, autoregressive);
        let logits = self.resizer.forward(hidden);
        let [batch_size, seq_len, vocab_size] = logits.dims();
        logits.reshape([batch_size * seq_len, vocab_size])
    }

    /// Compute `[batch, vocabulary]` next-token logits for a nonempty input.
    /// Reuses the autoregressive cache, but projects only the last hidden state.
    pub fn forward_next_token(
        &self,
        inputs: Tensor<2, Int>,
        cache: &mut TransformerEncoderAutoregressiveCache,
    ) -> Tensor<2, Float> {
        let last_hidden = self.forward_hidden(inputs, cache, true).select_dim(1, -1);
        self.resizer.forward(last_hidden)
    }

    /// Compute hidden states without vocabulary projection, preserving all token positions.
    fn forward_hidden(
        &self,
        inputs: Tensor<2, Int>,
        cache: &mut TransformerEncoderAutoregressiveCache,
        autoregressive: bool,
    ) -> Tensor<3, Float> {
        let embedding = self.embed(inputs);
        let [batch_size, seq_len, _] = embedding.dims();
        let input = TransformerEncoderInput::new(embedding);
        if autoregressive {
            let device = self.devices().into_iter().next().unwrap();
            let mask = generate_autoregressive_mask(batch_size, seq_len, &device);
            self.transformer
                .forward_autoregressive_inference(input.mask_attn(mask), cache)
        } else {
            self.transformer.forward(input)
        }
    }

    /// Compute binary mask loss from each token's first `MAX_TOKEN_BYTES` output logits.
    /// Padding token IDs are ignored by attention. Valid target positions
    /// correspond to the bytes within each token.
    #[cfg(feature = "train")]
    pub fn forward_train_mask(&self, item: BatchItem) -> Tensor<1, Float> {
        let device = self.devices().into_iter().next().unwrap();
        let targets = item.mask_targets;
        let [batch, width] = targets.dims();
        let padding = item.inputs.clone().equal_elem(self.pad_idx as i64);
        let embedding = self.embed(item.inputs);
        let output = self
            .transformer
            .forward(TransformerEncoderInput::new(embedding).mask_pad(padding));
        let logits = self.resizer.forward(output);
        let logits = logits.slice_dim(2, 0..MAX_TOKEN_BYTES);
        if item.loss_indices.is_empty() {
            return logits.sum() * 0.0;
        }
        let indices = Tensor::<1, Int>::from_data(item.loss_indices.as_slice(), &device);
        BinaryCrossEntropyLossConfig::new()
            .with_logits(true)
            .init(&device)
            .forward(
                logits.reshape([batch * width]).select(0, indices.clone()),
                targets.reshape([batch * width]).select(0, indices),
            )
    }

    /// Compute causal next-token classification loss for an autoregressive batch.
    #[cfg(feature = "train")]
    pub fn forward_train_autoregressive(&self, item: BatchItem) -> Tensor<1, Float> {
        let embedding = self.embed(item.inputs);
        let device = self.devices().into_iter().next().unwrap();
        let [batch_size, seq_len, _] = embedding.dims();
        let mask = generate_autoregressive_mask(batch_size, seq_len, &device);
        let output = self
            .transformer
            .forward(TransformerEncoderInput::new(embedding).mask_attn(mask));
        let logits = self.resizer.forward(output);
        let [_, _, vocab_size] = logits.dims();

        // Our cross entropy loss calculation assumes this specific shape, even if it's unintuitive.
        // In essence, we're taking each batch and placing them end to end as if they were one
        // really long sequence.
        let logits_reshaped = logits.reshape([batch_size * self.max_seq_len, vocab_size]);
        let targets_reshaped = item
            .autoregressive_targets
            .reshape([batch_size * self.max_seq_len]);

        let loss = if item.loss_indices.is_empty() {
            // Keep a gradient path for batches with no valid targets.
            logits_reshaped.clone().sum() * 0.0
        } else {
            let indices_to_include_in_loss =
                Tensor::<1, Int>::from_data(item.loss_indices.as_slice(), &device);
            CrossEntropyLoss::new(None, &device).forward(
                logits_reshaped
                    .clone()
                    .select(0, indices_to_include_in_loss.clone()),
                targets_reshaped
                    .clone()
                    .select(0, indices_to_include_in_loss),
            )
        };

        loss
    }

    /// Select the forward operation from the non-empty target tensor.
    #[cfg(feature = "train")]
    fn training_loss(&self, item: BatchItem) -> Tensor<1, Float> {
        if item.autoregressive_targets.dims()[1] != 0 {
            self.forward_train_autoregressive(item)
        } else {
            self.forward_train_mask(item)
        }
    }
}

#[cfg(feature = "train")]
impl TrainStep for ModelInner {
    type Input = BatchItem;

    type Output = LossOutput;

    fn step(&self, item: Self::Input) -> TrainOutput<Self::Output> {
        let loss = self.training_loss(item);
        let grads = loss.backward();
        TrainOutput::new(self, grads, LossOutput { loss })
    }
}

#[cfg(feature = "train")]
impl InferenceStep for ModelInner {
    type Input = BatchItem;

    type Output = LossOutput;

    fn step(&self, item: Self::Input) -> Self::Output {
        LossOutput {
            loss: self.training_loss(item),
        }
    }
}
