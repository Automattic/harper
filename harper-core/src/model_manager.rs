use std::num::NonZeroUsize;

use foldhash::{HashMap, HashMapExt};
use lm_core::{LoraConfig, Model, ModelConfig, SamplingConfig};
use lru::LruCache;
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
    rewrites: LruCache<(String, String), String>,
}

impl ModelManager {
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
            loras: HashMap::new(),
            configs: HashMap::new(),
            rewrites: LruCache::new(NonZeroUsize::new(1024).unwrap()),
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
        self.rewrites.clear();

        true
    }

    pub fn load_model(&mut self, name: String, weights: Vec<u8>, config: ModelConfig) {
        let mut model = Model::new_cpu(config, false);
        model.load_from_weights(weights);

        if self.models.insert(name, model).is_some() {
            self.rewrites.clear();
        }
    }

    pub fn load_lora(&mut self, name: String, weights: Vec<u8>, config: LoraConfig) {
        if self.loras.insert(name, Lora { weights, config }).is_some() {
            self.rewrites.clear();
        }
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

        if self.configs.insert(name, config).is_some() {
            self.rewrites.clear();
        }

        true
    }

    /// Look up a completed rewrite without running inference.
    /// Configuration names and source text must match exactly.
    pub fn cached_replacement(&mut self, config: &str, context: &str) -> Option<String> {
        self.rewrites
            .get(&(config.to_owned(), context.to_owned()))
            .cloned()
    }

    /// Reuses a cached rewrite for the same configuration name and exact input text.
    pub fn generate_replacement(
        &mut self,
        inference_config_name: &str,
        context: &str,
    ) -> Option<String> {
        let config = self.configs.get(inference_config_name)?;
        let key = (inference_config_name.to_owned(), context.to_owned());
        if let Some(rewrite) = self.rewrites.get(&key) {
            return Some(rewrite.clone());
        }

        let mut model: Model = self.models.get(&config.base_model).unwrap().to_owned();

        if let Some(lora_name) = &config.lora {
            let lora = self.loras.get(lora_name).unwrap();

            model.load_lora_from_weights(lora.weights.clone(), lora.config.clone());
        }

        let rewrite = String::from_utf8_lossy_owned(model.completion(
            context,
            &config.sampling_config,
            |_| {},
            usize::MAX,
        ));

        if config.lora.is_some() {
            model.unload_lora();
        }

        self.rewrites.put(key, rewrite.clone());
        Some(rewrite)
    }

    /// Turn all suggestions in a lint into suggestions that no longer require access to a model.
    /// Returns true if the operation succeeded and false otherwise.
    pub fn materialize_suggestions(&mut self, lint: &mut Lint, source: &[char]) -> bool {
        let mut suggestions = Vec::with_capacity(lint.suggestions.len());

        for suggestion in lint.suggestions.iter() {
            if let Suggestion::ReplaceWithAutoregressiveResult(config) = suggestion {
                let replacement = self.generate_replacement(config, &lint.get_str(source));

                if let Some(replacement) = replacement {
                    suggestions.push(Suggestion::ReplaceWith(
                        replacement.chars().skip_while(|c| *c == '\n').collect(),
                    ));
                } else {
                    return false;
                }
            } else {
                suggestions.push(suggestion.clone());
            }
        }

        lint.suggestions = suggestions;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::ModelManager;

    #[test]
    fn cached_lookup_does_not_generate_and_requires_exact_keys() {
        let mut manager = ModelManager::new();
        assert_eq!(manager.cached_replacement("fix", "bad"), None);
        manager
            .rewrites
            .put(("fix".into(), "bad".into()), "good".into());
        assert_eq!(
            manager.cached_replacement("fix", "bad"),
            Some("good".into())
        );
        assert_eq!(manager.cached_replacement("other", "bad"), None);
        assert_eq!(manager.cached_replacement("fix", "Bad"), None);
    }

    #[test]
    fn successful_merge_invalidates_cached_rewrites() {
        let mut manager = ModelManager::new();
        manager
            .rewrites
            .put(("fix".into(), "bad".into()), "good".into());
        assert!(manager.merge(ModelManager::new()));
        assert_eq!(manager.cached_replacement("fix", "bad"), None);
    }
}
