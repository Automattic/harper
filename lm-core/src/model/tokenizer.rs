use burn::Tensor;
use burn::prelude::Device;
use burn::tensor::Int;
use tiktoken_rs::{CoreBPE, r50k_base};

use super::tensor_utils::int_seq_to_tensor;

/// Maximum byte length of an ordinary token in the r50k_base vocabulary.
pub const MAX_TOKEN_BYTES: usize = 128;

#[derive(Clone)]
pub struct Tokenizer {
    bpe: CoreBPE,
}

impl Tokenizer {
    pub fn new() -> Self {
        Self {
            bpe: r50k_base().unwrap(),
        }
    }

    pub fn vocab_size(&self) -> usize {
        50_257
    }

    pub fn text_to_indices(&self, text: &str) -> Vec<u32> {
        self.bpe.encode_ordinary(text)
    }

    /// Return token IDs and the byte length of each token. Tokens can contain
    /// incomplete UTF-8 sequences, so their bytes must not be decoded as strings.
    pub fn text_to_indices_and_byte_lengths(&self, text: &str) -> (Vec<u32>, Vec<usize>) {
        let indices = self.text_to_indices(text);
        let lengths = indices
            .iter()
            .map(|&id| self.indices_to_bytes(&[id]).len())
            .collect();
        (indices, lengths)
    }

    /// Emits a [1, SEQ_LEN] tensor.
    pub fn text_to_tensor(&self, text: &str, device: Device) -> Tensor<2, Int> {
        let indices = self.text_to_indices(text);
        int_seq_to_tensor(indices, device)
    }

    pub fn indices_to_bytes(&self, indices: &[u32]) -> Vec<u8> {
        self.bpe.decode_bytes(indices).unwrap()
    }

    pub fn pad_id(&self) -> usize {
        50_256
    }
}
