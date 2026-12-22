mod default;
mod discord;
mod mail;
mod router;

use super::{LintCallback, accessibility_text::RectCollector};
use accessibility::{TreeWalker, ui_element::AXUIElement};
use default::DefaultTextHandler;
use discord::DiscordTextHandler;
use harper_core::{Span, linting::Suggestion};
use mail::MailTextHandler;
pub use router::RoutingTextHandler;
use std::sync::Arc;

type TextResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Collects lints for the focused element by walking the accessibility tree
/// with the shared [`RectCollector`].
fn collect_tree_lints(
    handler: &'static dyn TextHandler,
    pid: i32,
    bundle_id: &str,
    focused: &AXUIElement,
    lint_text: &mut LintCallback<'_>,
) -> Option<Vec<crate::rect::ActionableLint>> {
    let collector = RectCollector::new(lint_text, pid, bundle_id, handler);
    TreeWalker::new().walk(focused, &collector);
    collector.unwrap_rects()
}

/// Editor captured at lint time; popup callbacks keep this target even if focus moves.
#[derive(Clone)]
pub struct TextTarget {
    pub pid: i32,
    pub bundle_id: Arc<str>,
    pub element: AXUIElement,
}

/// App-specific text access, lint geometry, and suggestion application.
pub trait TextHandler: Send + Sync {
    /// Read the editor snapshot to lint.
    fn read_text(&self, target: &TextTarget) -> TextResult<String>;
    /// Apply a suggestion at character offsets in the original snapshot (not UTF-16 offsets).
    fn write_text(
        &self,
        target: &TextTarget,
        snapshot: &str,
        span: Span<char>,
        suggestion: &Suggestion,
    ) -> TextResult<()>;
    /// Collect the highlight rectangles Harper should show for the focused
    /// element.
    ///
    /// Return `None` to keep the previous highlights during a failed read
    /// or a pending edit. Implementations either delegate to [`collect_tree_lints`]
    /// or provide app-specific logic.
    fn collect_lints(
        &self,
        pid: i32,
        bundle_id: &str,
        focused: &AXUIElement,
        lint_text: &mut LintCallback<'_>,
    ) -> Option<Vec<crate::rect::ActionableLint>>;
}
