use std::io::Cursor;

use foldhash::{HashMap, HashMapExt};
use lm_core::{LoraConfig, Model, ModelConfig, SamplingConfig};
use serde::{Deserialize, Serialize};

use crate::linting::{Lint, Suggestion};

struct Lora {
    weights: Vec<u8>,
    config: LoraConfig,
}

/// A base model reference, optional LoRA reference, and sampling settings for inference.
/// Serialization stores the references as strings without checking or loading models.
#[derive(Debug, Serialize, Deserialize)]
pub struct InferenceConfig {
    base_model: String,
    lora: Option<String>,
    sampling_config: SamplingConfig,
}

pub struct ModelManager {
    models: HashMap<String, Model>,
    loras: HashMap<String, Lora>,
    configs: HashMap<String, InferenceConfig>,
}

impl ModelManager {
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
            loras: HashMap::new(),
            configs: HashMap::new(),
        }
    }

    /// Merge an owned `Self` into `self`.
    /// Returns `false` if there are items with conflicting names that halt merging.
    pub fn merge(&mut self, other: ModelManager) -> bool {
        for key in other.models.keys() {
            if self.models.contains_key(key) {
                return false;
            }
        }

        for key in other.loras.keys() {
            if self.loras.contains_key(key) {
                return false;
            }
        }

        for key in other.configs.keys() {
            if self.configs.contains_key(key) {
                return false;
            }
        }

        self.models.extend(other.models);
        self.loras.extend(other.loras);
        self.configs.extend(other.configs);

        true
    }

    pub fn load_model(&mut self, name: String, weights: Vec<u8>, config: ModelConfig) {
        let mut model = Model::new_cpu(config, false);
        model.load_from_weights(&mut Cursor::new(weights));

        self.models.insert(name, model);
    }

    pub fn load_lora(&mut self, name: String, weights: Vec<u8>, config: LoraConfig) {
        self.loras.insert(name, Lora { weights, config });
    }

    /// Loads an inference configuration. Will return true if the operation succeeded.
    /// Will not succeed if the LoRAs or base model named in the configuration do not exist in the manager
    /// already.
    pub fn load_config(&mut self, name: String, config: InferenceConfig) -> bool {
        if !self.models.contains_key(&config.base_model) {
            return false;
        }

        if let Some(lora) = &config.lora {
            if !self.loras.contains_key(lora) {
                return false;
            }
        }

        self.configs.insert(name, config);

        true
    }

    pub fn generate_replacement(
        &self,
        inference_config_name: &str,
        context: &str,
    ) -> Option<String> {
        let config = self.configs.get(inference_config_name)?;

        let mut model: Model = self.models.get(&config.base_model).unwrap().to_owned();

        if let Some(lora_name) = &config.lora {
            let lora = self.loras.get(lora_name).unwrap();

            model.load_lora_from_weights(
                &mut Cursor::new(lora.weights.clone()),
                lora.config.clone(),
            );
        }

        let mut full_completion = String::from_utf8_lossy_owned(model.completion(
            context,
            &config.sampling_config,
            |_| {},
            usize::MAX,
        ));
        let rewrite = full_completion.split_off(context.len());

        if config.lora.is_some() {
            model.unload_lora();
        }

        Some(rewrite)
    }

    /// Turn all suggestions in a lint into suggestions that no longer require access to a model.
    /// Returns true if the operation succeeded and false otherwise.
    pub fn materialize_suggestions(&self, lint: &mut Lint, source: &[char]) -> bool {
        let mut suggestions = Vec::with_capacity(lint.suggestions.len());

        for suggestion in lint.suggestions.iter() {
            if let Suggestion::ReplaceWithAutoregressiveResult(config) = suggestion {
                let replacement = self.generate_replacement(config, &lint.get_str(source));

                if let Some(replacement) = replacement {
                    suggestions.push(Suggestion::ReplaceWith(replacement.chars().collect()));
                } else {
                    return false;
                }
            }
        }

        lint.suggestions = suggestions;
        true
    }
}
