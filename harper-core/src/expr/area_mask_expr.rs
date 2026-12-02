use std::sync::{Arc, RwLock};

use crate::{ModelManager, Span, Token, TokenStringExt};

use super::Expr;

/// Accepts a model config and a model manager to supply it.
/// If the configured model classifies more than 50% of the characters of the provided token slice as masked, the entire token slice is returned.
/// This is useful for classifying sentences, chunks, or entire paragraphs.
pub struct AreaMaskExpr {
    manager: Arc<RwLock<ModelManager>>,
    config_name: String,
}

impl AreaMaskExpr {
    /// Create an area detector using a shared manager and masking configuration.
    pub fn new(manager: Arc<RwLock<ModelManager>>, config_name: String) -> Self {
        Self {
            manager,
            config_name,
        }
    }
}

impl Expr for AreaMaskExpr {
    fn run(&self, cursor: usize, tokens: &[Token], source: &[char]) -> Option<Span<Token>> {
        if cursor != 0 {
            return None;
        }
        let area = tokens.span()?;
        let text = area.get_content(source);
        if text.is_empty() {
            return None;
        }
        let manager = self.manager.read().ok()?;
        let masks = manager.create_mask(&self.config_name, text)?;
        let masked: usize = masks.iter().map(Span::len).sum();
        (masked > text.len() / 2).then(|| Span::new(0, tokens.len()))
    }
}
