use std::io::{Read, Write};

use hashbrown::HashMap;
use paste::paste;
use serde_json::Value;

use super::Error;
use crate::InferenceConfig;

#[derive(Debug, Clone, Default)]
pub struct WeirpackManifest {
    data: HashMap<String, Value>,
}

macro_rules! gen_fns {
    ($field:ident) => {
        paste! {
            #[doc = concat!("Get the ", stringify!($field), " field from the manifest.")]
            pub fn $field(&self) -> Result<&str, Error>{
                self.required_str(stringify!($field))
            }

            #[doc = concat!("Set the ", stringify!($field), " field in the manifest.")]
            pub fn [< set_ $field >](&mut self, value: impl Into<String>) {
                self.set_field(stringify!($field), Value::String(value.into()));
            }
        }
    };
}

impl WeirpackManifest {
    /// Create a new, empty manifest.
    /// Note that an empty manifest is an invalid manifest.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load a manifest from some bytes.
    pub fn from_reader(reader: impl Read) -> Result<Self, Error> {
        let data: HashMap<String, Value> = serde_json::from_reader(reader)?;
        let manifest = Self { data };
        manifest.validate_required()?;
        Ok(manifest)
    }

    /// Write a manifest to some bytes.
    pub fn write_to(&self, writer: impl Write) -> Result<(), Error> {
        self.validate_required()?;
        serde_json::to_writer_pretty(writer, &self.data)?;
        Ok(())
    }

    /// Get an arbitrary field from the manifest.
    pub fn get_field(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }

    /// Set an arbitrary field from the manifest.
    pub fn set_field(&mut self, key: impl Into<String>, value: Value) {
        self.data.insert(key.into(), value);
    }

    /// Get the named inference configurations, or an empty map if the field is absent.
    /// Returns a JSON error if the stored field is not a valid configuration map.
    /// Model references are stored without checking or loading models.
    pub fn model_configs(&self) -> Result<foldhash::HashMap<String, InferenceConfig>, Error> {
        self.get_field("model_configs")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map(Option::unwrap_or_default)
            .map_err(Error::from)
    }

    /// Store named inference configurations without checking or loading models.
    /// Returns a JSON error if the configurations cannot be serialized.
    pub fn set_model_configs(
        &mut self,
        configs: foldhash::HashMap<String, InferenceConfig>,
    ) -> Result<(), Error> {
        self.set_field("model_configs", serde_json::to_value(configs)?);
        Ok(())
    }

    gen_fns!(author);
    gen_fns!(version);
    gen_fns!(description);
    gen_fns!(license);

    fn required_str(&self, key: &'static str) -> Result<&str, Error> {
        match self.data.get(key) {
            Some(Value::String(value)) => Ok(value),
            Some(_) => Err(Error::InvalidManifestFieldType(key)),
            None => Err(Error::MissingManifestField(key)),
        }
    }

    fn validate_required(&self) -> Result<(), Error> {
        self.author()?;
        self.version()?;
        self.description()?;
        self.license()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::WeirpackManifest;

    fn configuration() -> Value {
        json!({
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
        })
    }

    fn manifest() -> WeirpackManifest {
        WeirpackManifest::from_reader(
            br#"{"author":"Ada","version":"1.0.0","description":"Test","license":"MIT","extra":true}"#
                .as_slice(),
        )
        .unwrap()
    }

    #[test]
    fn absent_model_configs_are_empty() {
        let manifest = manifest();
        assert!(manifest.model_configs().unwrap().is_empty());
        let mut bytes = Vec::new();
        manifest.write_to(&mut bytes).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(value.get("model_configs").is_none());
    }

    #[test]
    fn empty_model_configs_round_trip() {
        let mut manifest = manifest();
        manifest.set_model_configs(Default::default()).unwrap();
        let mut bytes = Vec::new();
        manifest.write_to(&mut bytes).unwrap();
        let parsed = WeirpackManifest::from_reader(bytes.as_slice()).unwrap();
        assert!(parsed.model_configs().unwrap().is_empty());
        assert_eq!(parsed.get_field("model_configs"), Some(&json!({})));
    }

    #[test]
    fn multiple_model_configs_round_trip_without_changing_metadata() {
        let mut manifest = manifest();
        let expected = json!({"fix-commas": configuration(), "other": configuration()});
        manifest
            .set_model_configs(serde_json::from_value(expected.clone()).unwrap())
            .unwrap();
        let mut bytes = Vec::new();
        manifest.write_to(&mut bytes).unwrap();
        let parsed = WeirpackManifest::from_reader(bytes.as_slice()).unwrap();
        assert_eq!(
            serde_json::to_value(parsed.model_configs().unwrap()).unwrap(),
            expected
        );
        assert_eq!(parsed.author().unwrap(), "Ada");
        assert_eq!(parsed.version().unwrap(), "1.0.0");
        assert_eq!(parsed.description().unwrap(), "Test");
        assert_eq!(parsed.license().unwrap(), "MIT");
        assert_eq!(parsed.get_field("extra"), Some(&json!(true)));
    }

    #[test]
    fn lora_is_optional() {
        for lora in [None, Some(Value::Null)] {
            let mut config = configuration();
            config.as_object_mut().unwrap().remove("lora");
            if let Some(lora) = lora {
                config["lora"] = lora;
            }
            let mut manifest = manifest();
            manifest.set_field("model_configs", json!({"base-only": config}));
            let configs = serde_json::to_value(manifest.model_configs().unwrap()).unwrap();
            assert!(configs["base-only"]["lora"].is_null());
        }
    }

    #[test]
    fn invalid_model_configs_return_json_errors() {
        for value in [Value::Null, json!([]), json!("invalid"), json!({"bad": {}})] {
            let mut manifest = manifest();
            manifest.set_field("model_configs", value);
            assert!(matches!(
                manifest.model_configs(),
                Err(super::Error::Json(_))
            ));
        }
    }

    #[test]
    fn flat_dry_config_is_rejected() {
        let mut legacy = configuration();
        legacy["sampling_config"] = json!({
            "top_p": 0.01, "temperature": 0.65,
            "dry_allowed_length": 200, "dry_multiplier": 2.0, "dry_base": 2.0
        });
        let mut manifest = manifest();
        manifest.set_field("model_configs", json!({"fix": legacy}));
        assert!(manifest.model_configs().is_err());
    }

    #[test]
    fn sampling_modes_reject_mixed_settings() {
        let dry = configuration()["sampling_config"]["mode"].clone();
        let limit = json!({"type": "limit_edit_chars", "edit_only": [","]});
        let mut dry_with_edits = dry.clone();
        dry_with_edits["edit_only"] = json!([","]);
        let mut limit_with_dry = limit.clone();
        limit_with_dry["dry_multiplier"] = json!(2.0);
        let mut manifest = manifest();
        for mode in [dry_with_edits, limit_with_dry, json!([dry, limit])] {
            let mut config = configuration();
            config["sampling_config"]["mode"] = mode;
            manifest.set_field("model_configs", json!({"fix": config}));
            assert!(manifest.model_configs().is_err());
        }
        let mut config = configuration();
        config["sampling_config"]["dry_multiplier"] = json!(2.0);
        manifest.set_field("model_configs", json!({"fix": config}));
        assert!(manifest.model_configs().is_err());
    }

    #[test]
    fn structured_rewrites_require_an_array_of_characters() {
        let mut config = configuration();
        config["sampling_config"]["mode"] = json!({"type": "limit_edit_chars"});
        let mut manifest = manifest();
        manifest.set_field("model_configs", json!({"fix": config}));
        assert!(manifest.model_configs().is_err());

        for invalid in [Value::Null, json!(","), json!(["ab"]), json!([1])] {
            config["sampling_config"]["mode"]["edit_only"] = invalid;
            manifest.set_field("model_configs", json!({"fix": config}));
            assert!(manifest.model_configs().is_err());
        }

        for edits in [json!([]), json!([",", "…"])] {
            config["sampling_config"]["mode"]["edit_only"] = edits;
            let expected = json!({"fix": config});
            manifest.set_field("model_configs", expected.clone());
            assert_eq!(
                serde_json::to_value(manifest.model_configs().unwrap()).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn max_consecutive_edits_requires_a_positive_integer() {
        let mut config = configuration();
        config["sampling_config"]["mode"] = json!({"type": "limit_edit_chars", "edit_only": [","]});
        let mut manifest = manifest();
        for invalid in [json!(0), json!(-1), json!(1.5), json!("2")] {
            config["sampling_config"]["mode"]["max_consecutive_edits"] = invalid;
            manifest.set_field("model_configs", json!({"fix": config}));
            assert!(manifest.model_configs().is_err());
        }

        config["sampling_config"]["mode"]["max_consecutive_edits"] = json!(2);
        let expected = json!({"fix": config});
        manifest.set_field("model_configs", expected.clone());
        assert_eq!(
            serde_json::to_value(manifest.model_configs().unwrap()).unwrap(),
            expected
        );
    }

    #[test]
    fn invalid_configuration_fields_return_errors() {
        for field in ["base_model", "lora", "sampling_config"] {
            let mut config = configuration();
            config[field] = json!(42);
            let mut manifest = manifest();
            manifest.set_field("model_configs", json!({"invalid": config}));
            assert!(manifest.model_configs().is_err());
        }
        let mut config = configuration();
        config["sampling_config"]["temperature"] = json!("invalid");
        let mut manifest = manifest();
        manifest.set_field("model_configs", json!({"invalid": config}));
        assert!(manifest.model_configs().is_err());
    }

    #[test]
    fn model_configs_are_not_validated_on_read_or_write() {
        let mut manifest = manifest();
        manifest.set_field("model_configs", json!("not a configuration map"));
        let mut bytes = Vec::new();
        manifest.write_to(&mut bytes).unwrap();
        let parsed = WeirpackManifest::from_reader(bytes.as_slice()).unwrap();
        assert!(parsed.model_configs().is_err());
    }
}
