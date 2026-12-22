use crate::color::Color;
use harper_core::linting::{Lint, Suggestion};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Constructs a copy of the Rect, with the given amount of padding around the original.
    pub fn with_padding(&self, n: f64) -> Self {
        Self {
            x: self.x - n,
            y: self.y - n,
            width: self.width + 2.0 * n,
            height: self.height + 2.0 * n,
        }
    }

    /// Similar to [`Self::with_padding`], but preconfigured to a value that is forgiving to the
    /// user.
    pub fn with_friendly_padding(&self) -> Self {
        self.with_padding(2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColoredRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: Color,
}

/// A Harper lint paired with the screen-space rectangle where it should be rendered.
///
/// Harper owns the lint details and accessibility owns the geometry; this type keeps both pieces
/// together without duplicating lint fields into highlighter-specific strings.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedLint {
    pub rect: Rect,
    pub lint: Lint,
}

type ApplySuggestionFn = Box<dyn FnOnce(Suggestion) -> Result<(), String>>;

/// A Harper lint paired with geometry, source context, and an OS-specific suggestion action.
///
/// The highlighter owns rendering and interaction, but the OS broker is the only layer that knows how
/// to mutate the underlying text element. Storing a one-shot callback here keeps those responsibilities
/// connected without teaching rendering code about Accessibility APIs.
pub struct ActionableLint {
    pub rect: Rect,
    pub rule_name: String,
    pub lint: Lint,
    pub source_text: String,
    apply_suggestion: Option<ApplySuggestionFn>,
}

impl PositionedLint {
    pub fn new(rect: Rect, lint: Lint) -> Self {
        Self { rect, lint }
    }
}

/// A suggestion replacement detached from its `ActionableLint` for execution outside the egui
/// render pass.
pub struct PendingSuggestionApply {
    pre_edit_text: String,
    apply: Box<dyn FnOnce() -> Result<(), String>>,
}

impl PendingSuggestionApply {
    pub fn new(
        pre_edit_text: String,
        apply: impl FnOnce() -> Result<(), String> + 'static,
    ) -> Self {
        Self {
            pre_edit_text,
            apply: Box::new(apply),
        }
    }

    pub fn pre_edit_text(&self) -> &str {
        &self.pre_edit_text
    }

    pub fn execute(self) -> Result<(), String> {
        (self.apply)()
    }
}

impl ActionableLint {
    pub fn new(
        rect: Rect,
        rule_name: String,
        lint: Lint,
        source_text: String,
        apply_suggestion: impl FnOnce(Suggestion) -> Result<(), String> + 'static,
    ) -> Self {
        Self {
            rect,
            rule_name,
            lint,
            source_text,
            apply_suggestion: Some(Box::new(apply_suggestion)),
        }
    }

    pub fn take_suggestion_apply(
        &mut self,
        suggestion: Suggestion,
    ) -> Result<PendingSuggestionApply, String> {
        let Some(apply_suggestion) = self.apply_suggestion.take() else {
            return Err("suggestion was already applied".to_string());
        };
        let pre_edit_text = self.source_text.clone();
        Ok(PendingSuggestionApply::new(pre_edit_text, move || {
            apply_suggestion(suggestion)
        }))
    }

    pub fn apply_suggestion(&mut self, suggestion: Suggestion) -> Result<(), String> {
        self.take_suggestion_apply(suggestion)?.execute()
    }
}

impl ColoredRect {
    pub fn new(x: f64, y: f64, width: f64, height: f64, color: Color) -> Self {
        Self {
            x,
            y,
            width,
            height,
            color,
        }
    }
}
