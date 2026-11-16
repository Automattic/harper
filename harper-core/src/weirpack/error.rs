use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Weir error: {0}")]
    Weir(#[from] crate::weir::Error),
    #[error("Missing manifest file '{0}'.")]
    MissingManifest(&'static str),
    #[error("Manifest field '{0}' is missing.")]
    MissingManifestField(&'static str),
    #[error("Manifest field '{0}' must be a string.")]
    InvalidManifestFieldType(&'static str),
    #[error("Duplicate manifest file '{0}'.")]
    DuplicateManifest(&'static str),
    #[error("Invalid rule filename '{0}'.")]
    InvalidRuleFileName(String),
    /// A model or LoRA resource has no matching weights or JSON file during conversion.
    #[error("Missing paired model resource '{0}'.")]
    MissingModelResource(String),
    /// An archive contains more than one resource with the same path.
    #[error("Duplicate model resource '{0}'.")]
    DuplicateModelResource(String),
    /// A manifest inference configuration refers to a model or LoRA absent from the manager.
    #[error("Inference configuration '{0}' refers to an unavailable model or LoRA.")]
    InvalidModelConfigReference(String),
    #[error("The Rune dictionary is not valid.")]
    InvalidDictionaryFormat,
}
