use foldhash::HashMap;
use lm_core::{LoraConfig, Model, ModelConfig, SamplingConfig};
use serde::{Deserialize, Serialize};

struct Lora {
    weights: Vec<u8>,
    config: LoraConfig,
}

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

    pub fn load_model(&mut self, name: String, weights: Vec<u8>, config: ModelConfig) {
        let model = Model::new_cpu(config, prepare_for_training);
        model.load_from_weights(&mut weights);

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

        if let Some(lora) = config.lora {
            if !self.loras.contains_key(&lora) {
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

        let model = self.models.get(&config.base_model).unwrap();

        if let Some(lora_name) = config.lora {
            let lora = self.loras.get(&config.lora).unwrap();

            model.load_lora_from_weights(&mut lora.weights.clone(), lora.config.clone());
        }

        let full_completion = String::from_utf8_lossy_owned(model.completion(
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
}
