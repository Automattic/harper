use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SamplingConfig {
    pub top_p: f64,
    pub temperature: f64,
    pub mode: SamplingMode,
}

/// Selects one rule to apply to the logits before top-p and temperature sampling.
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SamplingMode {
    /// Penalize tokens that repeat a sequence.
    Dry {
        dry_allowed_length: usize,
        dry_multiplier: f64,
        dry_base: f64,
    },
    /// Preserve the sequence of non-editable characters on constrained steps.
    LimitEditChars {
        /// Characters that may be inserted or removed.
        edit_only: Vec<char>,
        /// Allow one unrestricted token, including early termination, after this many
        /// consecutive edit-only tokens. Omit to keep every step constrained.
        #[serde(skip_serializing_if = "Option::is_none")]
        max_consecutive_edits: Option<NonZeroUsize>,
    },
}
