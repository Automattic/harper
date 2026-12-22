use super::markers::supports_text_markers;
use super::rich_detect::inspect_rich_tree;
use super::*;

const SLACK_BUNDLE_ID: &str = "com.tinyspeck.slackmacgap";
const DISCORD_BUNDLE_ID: &str = "com.hnc.Discord";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandlerKind {
    CaretKeys,
    DiscordFallback,
    Default,
}

fn select_handler_kind(
    bundle_id: &str,
    supports_markers: impl FnOnce() -> bool,
    is_rich_tree: impl FnOnce() -> bool,
) -> HandlerKind {
    match bundle_id {
        SLACK_BUNDLE_ID => HandlerKind::CaretKeys,
        DISCORD_BUNDLE_ID => {
            if supports_markers() {
                HandlerKind::CaretKeys
            } else {
                HandlerKind::DiscordFallback
            }
        }
        _ => {
            if supports_markers() && is_rich_tree() {
                HandlerKind::CaretKeys
            } else {
                HandlerKind::Default
            }
        }
    }
}

/// Routes edits by app bundle ID and AX rich-editor capability probes.
///
/// Slack, Discord, and marker-capable rich editors (Chromium/Electron) use
/// `CaretKeysTextHandler`, while plain native text fields stay on `DefaultTextHandler`.
/// A handler error must never trigger a second edit.
pub struct RoutingTextHandler {
    caret_keys: CaretKeysTextHandler,
    discord_fallback: DiscordTextHandler,
    default: DefaultTextHandler,
}

impl Default for RoutingTextHandler {
    fn default() -> Self {
        Self {
            caret_keys: CaretKeysTextHandler,
            discord_fallback: DiscordTextHandler,
            default: DefaultTextHandler,
        }
    }
}

impl RoutingTextHandler {
    fn handler_for_write(&self, target: &TextTarget) -> &dyn TextHandler {
        match select_handler_kind(
            &target.bundle_id,
            || supports_text_markers(&target.element),
            || inspect_rich_tree(&target.element).is_rich(),
        ) {
            HandlerKind::CaretKeys => &self.caret_keys,
            HandlerKind::DiscordFallback => &self.discord_fallback,
            HandlerKind::Default => &self.default,
        }
    }
}

impl TextHandler for RoutingTextHandler {
    fn read_text(&self, target: &TextTarget) -> TextResult<String> {
        self.default.read_text(target)
    }

    fn write_text(
        &self,
        target: &TextTarget,
        snapshot: &str,
        span: Span<char>,
        suggestion: &Suggestion,
    ) -> TextResult<()> {
        self.handler_for_write(target)
            .write_text(target, snapshot, span, suggestion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_slack_directly_to_caret_keys() {
        let kind = select_handler_kind(SLACK_BUNDLE_ID, || false, || false);
        assert_eq!(kind, HandlerKind::CaretKeys);
    }

    #[test]
    fn routes_discord_to_caret_keys_when_markers_supported() {
        assert_eq!(
            select_handler_kind(DISCORD_BUNDLE_ID, || true, || false),
            HandlerKind::CaretKeys
        );
        assert_eq!(
            select_handler_kind(DISCORD_BUNDLE_ID, || false, || false),
            HandlerKind::DiscordFallback
        );
    }

    #[test]
    fn routes_chromium_rich_editor_to_caret_keys_and_native_plain_to_default() {
        assert_eq!(
            select_handler_kind("com.google.Chrome", || true, || true),
            HandlerKind::CaretKeys
        );
        assert_eq!(
            select_handler_kind("com.apple.TextEdit", || true, || false),
            HandlerKind::Default
        );
        assert_eq!(
            select_handler_kind("com.apple.Notes", || false, || true),
            HandlerKind::Default
        );
    }
}
