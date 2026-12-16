use burn::Tensor;
use burn::tensor::{Float, Int};

use super::SamplingMode;
use super::tokenizer::Tokenizer;

mod dry;
mod limit_edit;

/// Modifies logits while sampling to encourage or enforce a specific model behavior.
pub trait SamplingModifier {
    /// Return modified logits for the full prompt and the generated tokens so far.
    /// Each call after the first adds one selected token to the end of `inputs`.
    fn modify_logits(
        &mut self,
        inputs: Tensor<2, Int>,
        logits: Tensor<2, Float>,
    ) -> Tensor<2, Float>;
}

pub fn for_mode<'a>(
    mode: &'a SamplingMode,
    source: &str,
    tokenizer: &'a Tokenizer,
) -> Box<dyn SamplingModifier + 'a> {
    match mode {
        SamplingMode::Dry {
            dry_allowed_length,
            dry_multiplier,
            dry_base,
        } => Box::new(dry::DrySamplingModifier {
            allowed_length: *dry_allowed_length,
            multiplier: *dry_multiplier,
            base: *dry_base,
        }),
        SamplingMode::LimitEditChars {
            edit_only,
            max_consecutive_edits,
        } => Box::new(limit_edit::LimitEditModifier::new(
            source,
            edit_only,
            *max_consecutive_edits,
            tokenizer,
        )),
    }
}
