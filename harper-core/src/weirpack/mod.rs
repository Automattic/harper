//! See [our main documentation](https://writewithharper.com/docs/weir#Weirpacks) on Weir and the Weirpack format.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, RwLock};

use hashbrown::HashMap;
use lm_core::{LoraConfig, ModelConfig};
use serde::de::DeserializeOwned;
use zip::write::FileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::ModelManager;
use crate::linting::LintGroup;
use crate::spell::MutableDictionary;
use crate::weir::{TestResult, WeirLinter};

mod error;
mod manifest;

pub use error::Error;
pub use manifest::WeirpackManifest;

/// A Weirpack, which carries within itself one or more rules to be used for grammar checking.
/// These rules are written in Weir.
#[derive(Debug, Clone, Default)]
pub struct Weirpack {
    pub rules: HashMap<String, String>,
    /// The `dictionary.dict` file, if it exists.
    pub dictionary: Option<String>,
    /// The `annotations.json` file, if it exists.
    pub annotations: Option<String>,
    pub manifest: WeirpackManifest,
    /// Raw `.bpk` and `.json` files directly inside `models/` and `loras/`, keyed by archive path.
    /// Pairing and configuration checks occur during model manager conversion.
    pub model_resources: HashMap<String, Vec<u8>>,
}

impl Weirpack {
    /// Create an empty Weirpack.
    pub fn new(manifest: WeirpackManifest) -> Self {
        Self {
            rules: HashMap::new(),
            annotations: None,
            dictionary: None,
            manifest,
            model_resources: HashMap::new(),
        }
    }

    /// Add a rule to this Weirpack. Does not compile to test the rule.
    pub fn add_rule(&mut self, name: impl Into<String>, rule: impl Into<String>) -> Option<String> {
        self.rules.insert(name.into(), rule.into())
    }

    /// Remove a rule from this Weirpack.
    pub fn remove_rule(&mut self, name: &str) -> Option<String> {
        self.rules.remove(name)
    }

    /// Run all the tests within all the Weir rules in this Weirpack.
    pub fn run_tests(&self) -> Result<HashMap<String, Vec<TestResult>>, Error> {
        self.run_tests_with_model_manager(Arc::new(RwLock::new(self.to_model_manager()?)))
    }

    /// Run all rule tests using the supplied manager for model-based detection.
    /// Does not load or copy this pack's model resources.
    pub fn run_tests_with_model_manager(
        &self,
        manager: Arc<RwLock<ModelManager>>,
    ) -> Result<HashMap<String, Vec<TestResult>>, Error> {
        let mut failures = HashMap::new();

        for (name, rule) in &self.rules {
            let mut linter = WeirLinter::with_model_manager(rule, manager.clone())?;
            let failing_tests = linter.run_tests();
            if !failing_tests.is_empty() {
                failures.insert(name.to_string(), failing_tests);
            }
        }

        Ok(failures)
    }

    /// Parse and optimize the Weir rules in the pack, converting the set into a single [`LintGroup`].
    /// Does not run tests.
    pub fn to_lint_group(&self) -> Result<LintGroup, Error> {
        let manager = Arc::new(RwLock::new(self.to_model_manager()?));
        self.to_lint_group_with_model_manager(manager)
    }

    /// Compile rules with a shared manager used for model-based detection.
    pub fn to_lint_group_with_model_manager(
        &self,
        manager: Arc<RwLock<ModelManager>>,
    ) -> Result<LintGroup, Error> {
        let mut group = LintGroup::default();

        for (name, rule) in &self.rules {
            let linter = WeirLinter::with_model_manager(rule, manager.clone())?;
            match linter.into_sentence_linter() {
                Ok(linter) => group.add_sentence_expr_linter(name, linter),
                Err(linter) => group.add_chunk_expr_linter(
                    name,
                    linter
                        .into_chunk_linter()
                        .unwrap_or_else(|_| unreachable!()),
                ),
            };
            group.config.set_rule_enabled(name, true);
        }

        Ok(group)
    }

    /// Load paired model and LoRA resources, then register manifest inference configurations.
    /// Names are filename stems without extensions, in separate model and LoRA namespaces.
    /// Returns an error for missing paired files, invalid JSON, or unavailable model references.
    /// An empty pack produces an empty manager. Invalid weights can panic in the model loader.
    /// Clones this pack, including its weight buffers, before conversion.
    pub fn to_model_manager(&self) -> Result<ModelManager, Error> {
        self.clone().to_model_manager_consume_weights()
    }

    /// Build a manager by moving weight buffers out of this pack without copying them.
    /// Validates resource pairs and JSON before removing weights. On success, all paired
    /// `.bpk` resources are removed; other pack contents are preserved.
    /// A later error can leave weights removed. Invalid weights can panic in the model loader.
    pub fn to_model_manager_consume_weights(&mut self) -> Result<ModelManager, Error> {
        let models = self.paired_resources::<ModelConfig>("models")?;
        let loras = self.paired_resources::<LoraConfig>("loras")?;
        let configs = self.manifest.model_configs()?;
        let mut manager = ModelManager::new();

        for (name, config) in models {
            let weights = self
                .model_resources
                .remove(&format!("models/{name}.bpk"))
                .unwrap();
            manager.load_model(name, weights, config);
        }
        for (name, config) in loras {
            let weights = self
                .model_resources
                .remove(&format!("loras/{name}.bpk"))
                .unwrap();
            manager.load_lora(name, weights, config);
        }
        for (name, config) in configs {
            if !manager.load_config(name.clone(), config) {
                return Err(Error::InvalidModelConfigReference(name));
            }
        }
        Ok(manager)
    }

    /// Validate resource pairs and return owned names and configurations without copying weights.
    fn paired_resources<C: DeserializeOwned>(
        &self,
        directory: &str,
    ) -> Result<Vec<(String, C)>, Error> {
        let mut paths: Vec<_> = self
            .model_resources
            .keys()
            .filter(|path| resource_parts(path).is_some_and(|(dir, _, _)| dir == directory))
            .collect();
        paths.sort();

        paths.iter().try_for_each(|path| {
            let (dir, name, extension) = resource_parts(path).unwrap();
            let partner = format!(
                "{dir}/{name}.{}",
                if extension == "bpk" { "json" } else { "bpk" }
            );
            if self.model_resources.contains_key(&partner) {
                Ok(())
            } else {
                Err(Error::MissingModelResource(partner))
            }
        })?;

        paths
            .into_iter()
            .filter_map(|path| {
                let (dir, name, extension) = resource_parts(path).unwrap();
                (extension == "bpk").then(|| {
                    let config = serde_json::from_slice(
                        &self.model_resources[&format!("{dir}/{name}.json")],
                    )?;
                    Ok((name.to_owned(), config))
                })
            })
            .collect()
    }

    /// Load a Weirpack from bytes.
    pub fn from_reader(mut reader: impl Read) -> Result<Self, Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Self::from_bytes(&bytes)
    }

    /// Write the Weirpack to bytes.
    pub fn write_to(&self, mut writer: impl Write) -> Result<(), Error> {
        let bytes = self.to_bytes()?;
        writer.write_all(&bytes)?;
        Ok(())
    }

    /// Loads the dictionary that may or may not be contained within the Weirpack.
    ///
    /// The dictionary is in the Rune format and thus is composed of two files, `annotations.json`
    /// and `dictionary.dict`.
    ///
    /// Returns `None` if the relevant files are not present in the Weirpack.
    pub fn load_dictionary(&self) -> Result<Option<MutableDictionary>, Error> {
        if let Some(dict) = &self.dictionary
            && let Some(annot) = &self.annotations
        {
            Ok(Some(
                MutableDictionary::from_rune_files(dict, annot)
                    .map_err(|_| Error::InvalidDictionaryFormat)?,
            ))
        } else {
            Ok(None)
        }
    }

    /// Load a Weirpack from bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = ZipArchive::new(cursor)?;

        let mut manifest = None;
        let mut rules = HashMap::new();
        let mut dictionary = None;
        let mut annotations = None;
        let mut model_resources = HashMap::new();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            if file.is_dir() {
                continue;
            }

            let name = file.name()?.to_string();
            if name == "manifest.json" {
                if manifest.is_some() {
                    return Err(Error::DuplicateManifest("manifest.json"));
                }
                let manifest_data = WeirpackManifest::from_reader(&mut file)?;
                manifest = Some(manifest_data);
                continue;
            }

            if resource_parts(&name).is_some() {
                if model_resources.contains_key(&name) {
                    return Err(Error::DuplicateModelResource(name));
                }
                let mut contents = Vec::new();
                file.read_to_end(&mut contents)?;
                model_resources.insert(name, contents);
            } else if name.ends_with(".weir") {
                let path = Path::new(&name);
                let file_name = path
                    .file_name()
                    .and_then(|segment| segment.to_str())
                    .ok_or_else(|| Error::InvalidRuleFileName(name.clone()))?;
                let rule_name = Path::new(file_name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .ok_or_else(|| Error::InvalidRuleFileName(name.clone()))?;

                let mut contents = String::new();
                file.read_to_string(&mut contents)?;
                rules.insert(rule_name.to_string(), contents);
            } else if name == "dictionary.dict" {
                let mut contents = String::new();
                file.read_to_string(&mut contents)?;
                dictionary = Some(contents);
            } else if name == "annotations.json" {
                let mut contents = String::new();
                file.read_to_string(&mut contents)?;
                annotations = Some(contents);
            }
        }

        let manifest = manifest.ok_or(Error::MissingManifest("manifest.json"))?;

        Ok(Self {
            rules,
            manifest,
            annotations,
            dictionary,
            model_resources,
        })
    }

    /// Write a Weirpack into bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = FileOptions::<()>::default().compression_method(CompressionMethod::Deflated);

        let mut manifest_bytes = Vec::new();
        self.manifest.write_to(&mut manifest_bytes)?;
        zip.start_file("manifest.json", options)?;
        zip.write_all(&manifest_bytes)?;

        if let Some(annot) = &self.annotations {
            zip.start_file("annotations.json", options)?;
            zip.write_all(annot.as_bytes())?;
        }

        if let Some(dict) = &self.dictionary {
            zip.start_file("dictionary.dict", options)?;
            zip.write_all(dict.as_bytes())?;
        }

        let mut rule_names: Vec<_> = self.rules.keys().collect();
        rule_names.sort();

        for rule_name in rule_names {
            let file_name = format!("{rule_name}.weir");
            zip.start_file(file_name, options)?;
            if let Some(rule) = self.rules.get(rule_name) {
                zip.write_all(rule.as_bytes())?;
            }
        }

        let mut resource_paths: Vec<_> = self.model_resources.keys().collect();
        resource_paths.sort();
        for path in resource_paths {
            if resource_parts(path).is_some() {
                zip.start_file(path, options)?;
                zip.write_all(&self.model_resources[path])?;
            }
        }

        let cursor = zip.finish()?;
        Ok(cursor.into_inner())
    }
}

/// Recognize a resource directly inside an archive-root model directory.
fn resource_parts(path: &str) -> Option<(&str, &str, &str)> {
    let (directory, filename) = path.split_once('/')?;
    if !matches!(directory, "models" | "loras") || filename.contains('/') {
        return None;
    }
    let (name, extension) = filename.rsplit_once('.')?;
    (!name.is_empty() && matches!(extension, "bpk" | "json"))
        .then_some((directory, name, extension))
}

#[cfg(test)]
mod tests {
    use super::{Weirpack, WeirpackManifest};

    fn empty_pack() -> Weirpack {
        let mut manifest = WeirpackManifest::new();
        manifest.set_author("Test Author");
        manifest.set_version("1.0.0");
        manifest.set_description("Model resources");
        manifest.set_license("MIT");
        Weirpack::new(manifest)
    }

    fn inference_config() -> serde_json::Value {
        serde_json::json!({
            "base_model": "base",
            "lora": "adapter",
            "autoregressive": true,
            "sampling_config": {
                "top_p": 0.01,
                "temperature": 0.65,
                "mode": {
                    "type": "dry",
                    "dry_allowed_length": 200,
                    "dry_multiplier": 2.0,
                    "dry_base": 2.0
                }
            }
        })
    }

    #[test]
    fn empty_pack_converts_without_manifest_configs() {
        assert!(empty_pack().to_model_manager().is_ok());
    }

    #[test]
    fn consuming_conversion_preserves_non_weight_contents() {
        let mut pack = empty_pack();
        pack.add_rule("Example", "expr main banana");
        pack.dictionary = Some("banana".into());
        pack.annotations = Some("{}".into());
        pack.model_resources
            .insert("loras/adapter.bpk".into(), vec![1, 2]);
        pack.model_resources.insert(
            "loras/adapter.json".into(),
            br#"{"rank":2,"alpha":2.0}"#.to_vec(),
        );
        let mut expected = pack.clone();
        expected.model_resources.remove("loras/adapter.bpk");

        pack.to_model_manager_consume_weights().unwrap();

        assert_eq!(pack.to_bytes().unwrap(), expected.to_bytes().unwrap());
    }

    #[test]
    fn consuming_conversion_validates_all_pairs_before_removing_weights() {
        let mut pack = empty_pack();
        pack.model_resources
            .insert("models/base.bpk".into(), vec![1, 2]);
        pack.model_resources.insert(
            "models/base.json".into(),
            br#"{"embedding_dimensions":4,"transformer_blocks":1,"attention_heads":2,"hidden_size":8,"max_seq_len":4}"#.to_vec(),
        );
        pack.model_resources
            .insert("loras/adapter.bpk".into(), vec![3, 4]);
        let resources = pack.model_resources.clone();

        assert!(matches!(
            pack.to_model_manager_consume_weights(),
            Err(super::Error::MissingModelResource(_))
        ));
        assert_eq!(pack.model_resources, resources);
    }

    #[test]
    fn supplied_manager_runs_tests_and_is_released_afterward() {
        let mut pack = empty_pack();
        pack.add_rule(
            "Example",
            "expr main banana\nlet message \"Use apple.\"\nlet description \"Test.\"\nlet becomes \"apple\"\ntest \"banana\" \"apple\"",
        );
        let manager = std::sync::Arc::new(std::sync::RwLock::new(crate::ModelManager::new()));
        assert!(
            pack.run_tests_with_model_manager(manager.clone())
                .unwrap()
                .is_empty()
        );
        assert_eq!(std::sync::Arc::strong_count(&manager), 1);
        pack.add_rule(
            "Failure",
            "expr main banana\nlet message \"Use apple.\"\nlet description \"Test.\"\nlet becomes \"apple\"\ntest \"banana\" \"pear\"",
        );
        assert_eq!(
            pack.run_tests_with_model_manager(manager.clone()).unwrap()["Failure"].len(),
            1
        );
        assert_eq!(std::sync::Arc::strong_count(&manager), 1);
    }

    #[test]
    fn incomplete_pairs_survive_archive_loading_but_fail_conversion() {
        for directory in ["models", "loras"] {
            for (present, missing) in [("bpk", "json"), ("json", "bpk")] {
                let mut pack = empty_pack();
                pack.model_resources
                    .insert(format!("{directory}/example.{present}"), vec![]);
                let parsed = Weirpack::from_bytes(&pack.to_bytes().unwrap()).unwrap();
                assert_eq!(parsed.model_resources, pack.model_resources);
                assert!(matches!(
                    parsed.to_model_manager(),
                    Err(super::Error::MissingModelResource(path))
                        if path == format!("{directory}/example.{missing}")
                ));
            }
        }
    }

    #[test]
    fn resource_bytes_survive_round_trip() {
        let mut pack = empty_pack();
        for directory in ["models", "loras"] {
            pack.model_resources
                .insert(format!("{directory}/example.bpk"), vec![0, 255, 17]);
            pack.model_resources
                .insert(format!("{directory}/example.json"), b"{}".to_vec());
        }
        let parsed = Weirpack::from_bytes(&pack.to_bytes().unwrap()).unwrap();
        assert_eq!(parsed.model_resources, pack.model_resources);
    }

    #[test]
    fn paired_models_use_typed_configs_and_extension_free_names() {
        let mut pack = empty_pack();
        pack.model_resources
            .insert("models/base.v1.bpk".into(), vec![1, 2]);
        pack.model_resources.insert(
            "models/base.v1.json".into(),
            serde_json::to_vec(&lm_core::ModelConfig {
                embedding_dimensions: 4,
                transformer_blocks: 1,
                attention_heads: 2,
                hidden_size: 8,
                max_seq_len: 4,
            })
            .unwrap(),
        );
        let pairs = pack
            .paired_resources::<lm_core::ModelConfig>("models")
            .unwrap();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, "base.v1");
        assert_eq!(pairs[0].1.embedding_dimensions, 4);
        assert_eq!(pack.model_resources["models/base.v1.bpk"], [1, 2]);
    }

    #[test]
    fn loras_are_registered_without_applying_weights() {
        let mut pack = empty_pack();
        pack.model_resources
            .insert("loras/adapter.bpk".into(), vec![]);
        pack.model_resources.insert(
            "loras/adapter.json".into(),
            br#"{"rank":2,"alpha":2.0}"#.to_vec(),
        );
        let mut manager = pack.to_model_manager().unwrap();
        let mut duplicate = crate::ModelManager::new();
        duplicate.load_lora(
            "adapter".into(),
            vec![],
            lm_core::LoraConfig {
                rank: 2,
                alpha: 2.0,
            },
        );
        assert!(!manager.merge(duplicate));
    }

    #[test]
    fn resource_pairs_cannot_cross_directories() {
        let mut pack = empty_pack();
        pack.model_resources
            .insert("models/base.bpk".into(), vec![]);
        pack.model_resources
            .insert("loras/base.json".into(), b"{}".to_vec());
        assert!(matches!(
            pack.to_model_manager(),
            Err(super::Error::MissingModelResource(_))
        ));
    }

    #[test]
    fn invalid_resource_json_fails_conversion() {
        for directory in ["models", "loras"] {
            for json in [b"not json".as_slice(), b"{}", b"null"] {
                let mut pack = empty_pack();
                pack.model_resources
                    .insert(format!("{directory}/example.bpk"), vec![]);
                pack.model_resources
                    .insert(format!("{directory}/example.json"), json.to_vec());
                assert!(matches!(
                    pack.to_model_manager(),
                    Err(super::Error::Json(_))
                ));
            }
        }
    }

    #[test]
    fn unavailable_model_reference_returns_config_name() {
        let mut pack = empty_pack();
        pack.manifest.set_field(
            "model_configs",
            serde_json::json!({"fix-commas": inference_config()}),
        );
        assert!(
            matches!(pack.to_model_manager(), Err(super::Error::InvalidModelConfigReference(name)) if name == "fix-commas")
        );
    }

    #[test]
    fn invalid_manifest_configs_fail_conversion() {
        let mut pack = empty_pack();
        pack.manifest
            .set_field("model_configs", serde_json::json!("invalid"));
        assert!(matches!(
            pack.to_model_manager(),
            Err(super::Error::Json(_))
        ));
    }

    #[test]
    fn only_direct_model_resources_are_recognized() {
        for path in [
            "models/base.bpk",
            "models/base.json",
            "loras/adapter.bpk",
            "loras/adapter.json",
        ] {
            assert!(super::resource_parts(path).is_some());
        }
        for path in [
            "base.bpk",
            "/models/base.bpk",
            "models/nested/base.bpk",
            "other/base.json",
            "models/readme.txt",
            "models/.bpk",
        ] {
            assert!(super::resource_parts(path).is_none());
        }
    }

    #[test]
    fn round_trip_weirpack_bytes() {
        let mut manifest = WeirpackManifest::new();
        manifest.set_author("Test Author");
        manifest.set_version("0.1.0");
        manifest.set_description("Test pack");
        manifest.set_license("MIT");
        let model_configs = serde_json::json!({
            "fix-commas": {
                "base_model": "base.bpk",
                "lora": "remove_commas.bpk",
                "autoregressive": true,
                "sampling_config": {
                    "top_p": 0.01,
                    "temperature": 0.65,
                    "mode": {
                        "type": "dry",
                        "dry_allowed_length": 200,
                        "dry_multiplier": 2.0,
                        "dry_base": 2.0
                    }
                }
            }
        });
        manifest
            .set_model_configs(serde_json::from_value(model_configs.clone()).unwrap())
            .unwrap();

        let mut pack = Weirpack::new(manifest);
        pack.add_rule("ExampleRule", "expr main test");

        let bytes = pack.to_bytes().expect("serialize weirpack");
        let parsed = Weirpack::from_bytes(&bytes).expect("deserialize weirpack");

        assert_eq!(parsed.manifest.author().unwrap(), "Test Author");
        assert_eq!(parsed.manifest.version().unwrap(), "0.1.0");
        assert_eq!(parsed.manifest.description().unwrap(), "Test pack");
        assert_eq!(parsed.manifest.license().unwrap(), "MIT");
        assert_eq!(parsed.rules.get("ExampleRule").unwrap(), "expr main test");
        assert_eq!(
            serde_json::to_value(parsed.manifest.model_configs().unwrap()).unwrap(),
            model_configs
        );
    }
}
