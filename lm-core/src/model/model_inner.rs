use burn::Tensor;
use burn::nn::attention::generate_autoregressive_mask;
#[cfg(feature = "train")]
use burn::nn::loss::CrossEntropyLoss;
use burn::nn::transformer::{
    TransformerEncoder, TransformerEncoderAutoregressiveCache, TransformerEncoderInput,
};
use burn::nn::{Embedding, Linear};
use burn::tensor::{Float, Int};
#[cfg(feature = "train")]
use burn::train::{ClassificationOutput, InferenceStep, TrainOutput, TrainStep};

use burn::module::Module;

use super::LoraConfig;
#[cfg(feature = "train")]
use super::dataloader::BatchItem;
use super::tensor_utils::int_seq_to_tensor;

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

    pub fn forward_infer(
        &self,
        inputs: Tensor<2, Int>,
        cache: &mut TransformerEncoderAutoregressiveCache,
    ) -> Tensor<2, Float> {
        let embedding = self.embed(inputs);

        let device = self.devices().into_iter().next().unwrap();

        let [batch_size, seq_len, _] = embedding.dims();
        let ag_mask = generate_autoregressive_mask(batch_size, seq_len, &device);

        let trans_out = self.transformer.forward_autoregressive_inference(
            TransformerEncoderInput::new(embedding).mask_attn(ag_mask),
            cache,
        );

        let logits = self.resizer.forward(trans_out);
        let [_, _, vocab_size] = logits.dims();

        let logits_reshaped = logits.reshape([batch_size * seq_len, vocab_size]);
        logits_reshaped
    }

    #[cfg(feature = "train")]
    pub fn forward(&self, item: BatchItem) -> ClassificationOutput {
        let embedding = self.embed(item.inputs);

        let device = self.devices().into_iter().next().unwrap();

        let [batch_size, _, _] = embedding.dims();
        let ag_mask = generate_autoregressive_mask(batch_size, self.max_seq_len, &device);

        let trans_out = self
            .transformer
            .forward(TransformerEncoderInput::new(embedding).mask_attn(ag_mask));

        let logits = self.resizer.forward(trans_out);
        let [_, _, vocab_size] = logits.dims();

        // Our cross entropy loss calculation assumes this specific shape, even if it's unintuitive.
        // In essence, we're taking each batch and placing them end to end as if they were one
        // really long sequence.
        let logits_reshaped = logits.reshape([batch_size * self.max_seq_len, vocab_size]);
        let targets_reshaped = item.targets.reshape([batch_size * self.max_seq_len]);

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

        ClassificationOutput::new(loss, logits_reshaped, targets_reshaped)
    }
}

#[cfg(feature = "train")]
impl TrainStep for ModelInner {
    type Input = BatchItem;

    type Output = ClassificationOutput;

    fn step(&self, item: Self::Input) -> TrainOutput<Self::Output> {
        let out = self.forward(item);
        TrainOutput::new(self, out.loss.backward(), out)
    }
}

#[cfg(feature = "train")]
impl InferenceStep for ModelInner {
    type Input = BatchItem;

    type Output = ClassificationOutput;

    fn step(&self, item: Self::Input) -> Self::Output {
        self.forward(item)
    }
}
