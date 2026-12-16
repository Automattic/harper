use std::num::NonZeroUsize;

use foldhash::{HashMap, HashMapExt};
use lm_core::{LoraConfig, Model, ModelConfig, SamplingConfig, SamplingMode};
use lru::LruCache;
use serde::{Deserialize, Serialize};

use crate::Span;
use crate::linting::{Lint, Suggestion};

struct Lora {
    weights: Vec<u8>,
    config: LoraConfig,
}

/// A base model reference, optional LoRA reference, and sampling settings for inference.
/// Serialization stores the references as strings without checking or loading models.
/// Only configurations with `autoregressive` enabled can generate replacements.
#[derive(Debug, Serialize, Deserialize)]
pub struct InferenceConfig {
    base_model: String,
    lora: Option<String>,
    sampling_config: SamplingConfig,
    autoregressive: bool,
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
    /// Returns `None` for non-autoregressive configurations or incomplete rewrites.
    pub fn generate_replacement(
        &mut self,
        inference_config_name: &str,
        context: &str,
    ) -> Option<String> {
        let config = self.configs.get(inference_config_name)?;
        if !config.autoregressive {
            return None;
        }
        let key = (inference_config_name.to_owned(), context.to_owned());
        if let Some(rewrite) = self.rewrites.get(&key) {
            return Some(rewrite.clone());
        }

        let mut model: Model = self.models.get(&config.base_model).unwrap().to_owned();

        if let Some(lora_name) = &config.lora {
            let lora = self.loras.get(lora_name).unwrap();

            model.load_lora_from_weights(lora.weights.clone(), lora.config.clone());
        }

        let (leading, prompt, trailing) = rewrite_prompt(context);
        let bytes = model.rewrite(&prompt, context, &config.sampling_config);
        if config.lora.is_some() {
            model.unload_lora();
        }

        let bytes = bytes?;
        let rewrite = match config.sampling_config.mode {
            SamplingMode::LimitEditChars { .. } => {
                // The sampler already accounts for all whitespace in the original context.
                String::from_utf8(bytes).ok()?
            }
            SamplingMode::Dry { .. } => {
                let generated = String::from_utf8_lossy_owned(bytes);
                format!("{leading}{generated}{trailing}")
            }
        };

        self.rewrites.put(key, rewrite.clone());
        Some(rewrite)
    }

    /// Return contiguous masked character spans relative to `source` without caching.
    /// Returns `None` for unavailable or autoregressive configurations, or oversized input.
    /// A character is masked when any of its UTF-8 bytes is masked.
    pub fn create_mask(
        &self,
        inference_config_name: &str,
        source: &[char],
    ) -> Option<Vec<Span<char>>> {
        let config = self.configs.get(inference_config_name)?;
        if config.autoregressive {
            return None;
        }
        let base = self.models.get(&config.base_model)?;

        let non_whitespace = |ch: &char| !ch.is_whitespace();
        let Some(first) = source.iter().position(non_whitespace) else {
            return Some(Vec::new());
        };
        let last = source.iter().rposition(non_whitespace)?;
        let content = &source[first..=last];
        let text: String = content.iter().collect();

        let bytes = if let Some(name) = &config.lora {
            let lora = self.loras.get(name)?;
            let mut model = base.clone();
            model.load_lora_from_weights(lora.weights.clone(), lora.config.clone());
            model.try_mask(&text)?
        } else {
            base.try_mask(&text)?
        };

        let spans = mask_spans(content, &bytes);
        Some(
            spans
                .into_iter()
                .map(|span| span.pushed_by(first))
                .collect(),
        )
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

/// Keep the surrounding whitespace for the replacement. The model expects a
/// trimmed prompt with all line feeds removed and one final line feed appended.
fn rewrite_prompt(context: &str) -> (&str, String, &str) {
    let leading = &context[..context.len() - context.trim_start().len()];
    let trailing = &context[context.trim_end().len()..];
    let prompt = context.trim().replace('\n', "") + "\n";
    (leading, prompt, trailing)
}

fn mask_spans(source: &[char], bytes: &[bool]) -> Vec<Span<char>> {
    let mut spans = Vec::new();
    let mut start = None;
    let mut offset = 0;
    for (index, ch) in source.iter().enumerate() {
        let end = offset + ch.len_utf8();
        let masked = bytes[offset..end].iter().any(|value| *value);
        match (start, masked) {
            (None, true) => start = Some(index),
            (Some(first), false) => {
                spans.push(Span::new(first, index));
                start = None;
            }
            _ => {}
        }
        offset = end;
    }
    if let Some(first) = start {
        spans.push(Span::new(first, source.len()));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::{ModelManager, SamplingMode};

    #[test]
    fn weirpack_conversion_moves_weight_buffers_without_copying() {
        let mut pack = crate::weirpack::Weirpack::default();
        pack.model_resources
            .insert("loras/adapter.bpk".into(), vec![1, 2, 3]);
        pack.model_resources.insert(
            "loras/adapter.json".into(),
            br#"{"rank":2,"alpha":2.0}"#.to_vec(),
        );
        let original = pack.clone();
        let weights_ptr = pack.model_resources["loras/adapter.bpk"].as_ptr();

        let copied = pack.to_model_manager().unwrap();
        assert_eq!(pack.model_resources, original.model_resources);
        assert_ne!(copied.loras["adapter"].weights.as_ptr(), weights_ptr);

        let moved = pack.to_model_manager_consume_weights().unwrap();
        assert_eq!(moved.loras["adapter"].weights.as_ptr(), weights_ptr);
        assert_eq!(moved.loras["adapter"].weights, [1, 2, 3]);
        assert!(!pack.model_resources.contains_key("loras/adapter.bpk"));
        assert_eq!(
            pack.model_resources["loras/adapter.json"],
            original.model_resources["loras/adapter.json"]
        );
    }

    #[test]
    fn rewrite_prompt_separates_whitespace_from_model_input() {
        let (leading, prompt, trailing) = super::rewrite_prompt("\t\u{2003}caf\né \n");
        assert_eq!(leading, "\t\u{2003}");
        assert_eq!(prompt, "café\n");
        assert_eq!(trailing, " \n");
    }

    #[test]
    fn structured_rewrite_preserves_source_whitespace_not_prompt_formatting() {
        let mut manager = mask_manager();
        let config = manager.configs.get_mut("mask").unwrap();
        config.autoregressive = true;
        config.sampling_config.mode = SamplingMode::LimitEditChars {
            edit_only: vec![],
            max_consecutive_edits: None,
        };
        for source in [" \té\nabc😀 ", " \t"] {
            assert_eq!(
                manager.generate_replacement("mask", source).as_deref(),
                Some(source)
            );
            assert_eq!(
                manager.cached_replacement("mask", source).as_deref(),
                Some(source)
            );
        }
    }

    #[test]
    fn byte_masks_become_contiguous_character_spans() {
        use super::mask_spans;
        use crate::Span;
        let chars: Vec<char> = "aé😀 z".chars().collect();
        assert_eq!(
            mask_spans(
                &chars,
                &[false, false, true, false, false, true, false, true, false]
            ),
            vec![Span::new(1, 4)]
        );
        assert!(mask_spans(&[], &[]).is_empty());
        assert_eq!(
            mask_spans(&['a', 'b', 'c'], &[true, false, true]),
            vec![Span::new(0, 1), Span::new(2, 3)]
        );
    }

    #[test]
    fn missing_and_autoregressive_configs_cannot_mask() {
        let mut manager = ModelManager::new();
        assert_eq!(manager.create_mask("missing", &['a']), None);
        let json = r#"{"base_model":"missing","lora":null,"sampling_config":{"top_p":1.0,"temperature":1.0,"mode":{"type":"dry","dry_allowed_length":0,"dry_multiplier":0.0,"dry_base":1.0}},"autoregressive":true}"#;
        manager
            .configs
            .insert("rewrite".into(), serde_json::from_str(json).unwrap());
        assert_eq!(manager.create_mask("rewrite", &['a']), None);
    }

    fn mask_manager() -> ModelManager {
        use lm_core::{Model, ModelConfig};

        let mut manager = ModelManager::new();
        let model = Model::new_cpu(
            ModelConfig {
                embedding_dimensions: 4,
                transformer_blocks: 1,
                attention_heads: 2,
                hidden_size: 8,
                max_seq_len: 128,
            },
            false,
        );
        manager.models.insert("base".into(), model);
        let config = r#"{"base_model":"base","lora":null,"sampling_config":{"top_p":1.0,"temperature":1.0,"mode":{"type":"dry","dry_allowed_length":0,"dry_multiplier":0.0,"dry_base":1.0}},"autoregressive":false}"#;
        manager
            .configs
            .insert("mask".into(), serde_json::from_str(config).unwrap());
        manager
    }

    #[test]
    fn masking_ignores_outer_whitespace_but_keeps_character_offsets() {
        let manager = mask_manager();
        let content = ['é', '😀', ' ', 'z'];
        let padded = ['\u{2003}', ' ', 'é', '😀', ' ', 'z', '\n'];
        let spans = manager.create_mask("mask", &content).unwrap();
        let expected = spans.iter().map(|span| span.pushed_by(2)).collect();

        assert_eq!(manager.create_mask("mask", &padded), Some(expected));
        assert_eq!(manager.create_mask("mask", &[' ', '\n']), Some(Vec::new()));
    }

    #[test]
    fn masking_detector_uses_full_scope_and_source_offsets() {
        use crate::linting::Linter;
        use crate::weir::WeirLinter;
        use crate::{Document, TokenStringExt};
        use std::sync::{Arc, RwLock};

        let manager = Arc::new(RwLock::new(mask_manager()));
        let rule = "let message \"message\"\nlet description \"description\"\nlet becomes \"fix\"\nlet detector \"AreaMask\"\nlet masker \"mask\"\n";
        let document =
            Document::new_plain_english_curated("First é, second part. Another sentence.");
        let source = document.get_source();
        for (scope, units) in [
            ("Chunk", document.iter_chunks().collect::<Vec<_>>()),
            ("Sentence", document.iter_sentences().collect::<Vec<_>>()),
        ] {
            let expected: Vec<_> = units
                .iter()
                .filter_map(|tokens| {
                    let span = tokens.span()?;
                    let text = span.get_content(source);
                    let masks = manager.read().unwrap().create_mask("mask", text)?;
                    (masks.iter().map(|s| s.len()).sum::<usize>() > text.len() / 2).then_some(span)
                })
                .collect();
            let mut linter = WeirLinter::with_model_manager(
                &format!("{rule}let scope \"{scope}\""),
                manager.clone(),
            )
            .unwrap();
            let actual: Vec<_> = linter
                .lint(&document)
                .into_iter()
                .map(|lint| lint.span)
                .collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn mask_config_cannot_rewrite() {
        let json = r#"{"base_model":"missing","lora":null,"sampling_config":{"top_p":1.0,"temperature":1.0,"mode":{"type":"dry","dry_allowed_length":0,"dry_multiplier":0.0,"dry_base":1.0}},"autoregressive":false}"#;
        let config: super::InferenceConfig = serde_json::from_str(json).unwrap();
        let mut manager = ModelManager::new();
        manager.configs.insert("mask".into(), config);
        manager
            .rewrites
            .put(("mask".into(), "text".into()), "cached".into());
        assert_eq!(manager.generate_replacement("mask", "text"), None);
    }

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
