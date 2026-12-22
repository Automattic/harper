use super::super::accessibility_text::cf_type_to_string;
use accessibility::attribute::AXUIElementAttributes;
use accessibility::ui_element::AXUIElement;
use accessibility::{TreeVisitor, TreeWalker, TreeWalkerFlow};
use accessibility_sys::{AXUIElementCopyAttributeValue, kAXErrorSuccess};
use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use harper_core::Span;
use std::cell::{Cell, RefCell};
use std::ptr;

const AX_DOM_CLASS_LIST: &str = "AXDOMClassList";
const AX_BLOCK_QUOTE_LEVEL: &str = "AXBlockQuoteLevel";
const MAX_INSPECT_NODES: usize = 512;

const RICH_DOM_CLASSES: &[&str] = &[
    "ql-editor",
    "ProseMirror",
    "DraftEditor-root",
    "public-DraftEditor-content",
    "slate-editor",
    "tiptap",
    "CodeMirror",
    "cm-content",
    "monaco-editor",
    "mce-content-body",
];

const RICH_ROLES: &[&str] = &[
    "AXStrongStyleGroup",
    "AXEmphasisStyleGroup",
    "AXCodeStyleGroup",
    "AXDeleteStyleGroup",
    "AXLink",
    "AXImage",
    "AXList",
    "AXListMarker",
    "AXHeading",
    "AXBlockQuote",
];

/// Signals collected by a read-only, flash-free AX-tree inspection of an editor.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RichTreeSignals {
    pub has_rich_dom_class: bool,
    pub has_rich_role: bool,
    pub has_blockquote: bool,
    pub has_multi_static_text_group: bool,
    pub has_mention_node: bool,
}

impl RichTreeSignals {
    /// Returns true if any signal indicates a rich-text / DOM-backed editor rather than a
    /// plain native text field.
    pub fn is_rich(&self) -> bool {
        self.has_rich_dom_class
            || self.has_rich_role
            || self.has_blockquote
            || self.has_multi_static_text_group
            || self.has_mention_node
    }
}

/// Returns true when a DOM class name belongs to a known rich-text web editor framework.
pub fn is_rich_dom_class(class_name: &str) -> bool {
    RICH_DOM_CLASSES
        .iter()
        .any(|known| class_name.eq_ignore_ascii_case(known))
}

/// Returns true when an AX role or subrole represents inline/block rich formatting.
pub fn is_rich_role(role: &str, subrole: Option<&str>) -> bool {
    RICH_ROLES.contains(&role) || subrole.is_some_and(|s| RICH_ROLES.contains(&s))
}

/// Returns true when an `AXStaticText` node's text looks like an `@`-prefixed mention chip
/// (F9 mention guard).
pub fn is_mention_node_text(node_text: &str) -> bool {
    let Some(rest) = node_text.strip_prefix('@') else {
        return false;
    };
    rest.chars().next().is_some_and(|ch| !ch.is_whitespace())
}

/// Returns true when `span` in `full_text` overlaps any `@`-prefixed mention node from the
/// editor's `AXStaticText` leaves.
///
/// Mentions in Slack/Quill read as plain `@Name` in both `AXValue` and the marker string
/// (unlike emoji, which use `U+FFFC`), appearing in the AX tree as a dedicated `AXStaticText`
/// node. Guarding those spans prevents Harper from rewriting teammate display names.
pub fn span_overlaps_mention_nodes(
    full_text: &str,
    span: Span<char>,
    static_text_nodes: &[String],
) -> bool {
    let full_chars: Vec<char> = full_text.chars().collect();
    if span.start > span.end || span.end > full_chars.len() {
        return false;
    }

    let mut cursor = 0usize;
    for node_text in static_text_nodes {
        let node_chars: Vec<char> = node_text.chars().collect();
        let Some(node_start) = find_char_subslice(&full_chars, &node_chars, cursor) else {
            continue;
        };
        let node_end = node_start + node_chars.len();
        cursor = node_end;

        if !is_mention_node_text(node_text) {
            continue;
        }

        let overlaps = if span.start == span.end {
            span.start > node_start && span.start < node_end
        } else {
            span.start < node_end && span.end > node_start
        };
        if overlaps {
            return true;
        }
    }

    false
}

/// Inspects `element`'s AX subtree without modifying focus or selection (zero flash).
pub fn inspect_rich_tree(element: &AXUIElement) -> RichTreeSignals {
    let visitor = RichTreeVisitor {
        signals: RefCell::new(RichTreeSignals::default()),
        visited: Cell::new(0),
    };
    TreeWalker::new().walk(element, &visitor);
    visitor.signals.into_inner()
}

/// Collects non-empty `AXStaticText` leaf values under `element` in tree order.
pub fn collect_static_text_values(element: &AXUIElement) -> Vec<String> {
    let collector = StaticTextValueCollector {
        values: RefCell::new(Vec::new()),
        visited: Cell::new(0),
    };
    TreeWalker::new().walk(element, &collector);
    collector.values.into_inner()
}

struct RichTreeVisitor {
    signals: RefCell<RichTreeSignals>,
    visited: Cell<usize>,
}

impl TreeVisitor for RichTreeVisitor {
    fn enter_element(&self, element: &AXUIElement) -> TreeWalkerFlow {
        let count = self.visited.get();
        if count >= MAX_INSPECT_NODES {
            return TreeWalkerFlow::Exit;
        }
        self.visited.set(count + 1);

        let mut signals = self.signals.borrow_mut();

        if !signals.has_rich_dom_class
            && dom_class_list(element)
                .iter()
                .any(|cls| is_rich_dom_class(cls))
        {
            signals.has_rich_dom_class = true;
        }

        let role = element.role().ok().map(|r| r.to_string());
        let subrole = element.subrole().ok().map(|s| s.to_string());

        if !signals.has_rich_role
            && let Some(role_str) = role.as_deref()
            && is_rich_role(role_str, subrole.as_deref())
        {
            signals.has_rich_role = true;
        }

        if !signals.has_blockquote && blockquote_level(element) > 0 {
            signals.has_blockquote = true;
        }

        if !signals.has_multi_static_text_group
            && role.as_deref() == Some("AXGroup")
            && count_direct_static_text_children(element) > 1
        {
            signals.has_multi_static_text_group = true;
        }

        if !signals.has_mention_node
            && role.as_deref() == Some("AXStaticText")
            && let Ok(value) = element.value()
            && let Some(text) = cf_type_to_string(&value)
            && is_mention_node_text(&text)
        {
            signals.has_mention_node = true;
        }

        if signals.is_rich() {
            TreeWalkerFlow::Exit
        } else {
            TreeWalkerFlow::Continue
        }
    }

    fn exit_element(&self, _element: &AXUIElement) {}
}

struct StaticTextValueCollector {
    values: RefCell<Vec<String>>,
    visited: Cell<usize>,
}

impl TreeVisitor for StaticTextValueCollector {
    fn enter_element(&self, element: &AXUIElement) -> TreeWalkerFlow {
        let count = self.visited.get();
        if count >= MAX_INSPECT_NODES {
            return TreeWalkerFlow::Exit;
        }
        self.visited.set(count + 1);

        if let Ok(role) = element.role()
            && role == "AXStaticText"
            && let Ok(value) = element.value()
            && let Some(text) = cf_type_to_string(&value)
            && !text.is_empty()
        {
            self.values.borrow_mut().push(text);
        }

        TreeWalkerFlow::Continue
    }

    fn exit_element(&self, _element: &AXUIElement) {}
}

fn copy_ax_attr(element: &AXUIElement, name: &str) -> Option<CFType> {
    let attr = CFString::new(name);
    let mut out = ptr::null();
    // SAFETY: `element` and `attr` are valid retained CF objects, and `out` is a writable
    // out-pointer for the returned `CFTypeRef`.
    let err = unsafe {
        AXUIElementCopyAttributeValue(
            element.as_concrete_TypeRef(),
            attr.as_concrete_TypeRef(),
            &raw mut out,
        )
    };
    if err != kAXErrorSuccess || out.is_null() {
        return None;
    }
    // SAFETY: `AXUIElementCopyAttributeValue` succeeded and returned a non-null retained object
    // following the Core Foundation Create Rule.
    Some(unsafe { CFType::wrap_under_create_rule(out) })
}

fn dom_class_list(element: &AXUIElement) -> Vec<String> {
    let Some(val) = copy_ax_attr(element, AX_DOM_CLASS_LIST) else {
        return Vec::new();
    };
    if !val.instance_of::<CFArray>() {
        return Vec::new();
    }
    // SAFETY: `val.instance_of::<CFArray>()` was verified above, and `wrap_under_get_rule`
    // retains the reference without taking ownership from `val`.
    let arr: CFArray<CFType> = unsafe { CFArray::wrap_under_get_rule(val.as_CFTypeRef().cast()) };
    arr.iter()
        .filter_map(|item| cf_type_to_string(&item))
        .collect()
}

fn blockquote_level(element: &AXUIElement) -> i64 {
    let Some(val) = copy_ax_attr(element, AX_BLOCK_QUOTE_LEVEL) else {
        return 0;
    };
    if !val.instance_of::<CFNumber>() {
        return 0;
    }
    // SAFETY: `val.instance_of::<CFNumber>()` was verified above, and `wrap_under_get_rule`
    // retains the reference without taking ownership from `val`.
    let num = unsafe { CFNumber::wrap_under_get_rule(val.as_CFTypeRef().cast()) };
    num.to_i64().unwrap_or(0)
}

fn count_direct_static_text_children(element: &AXUIElement) -> usize {
    let Ok(children) = element.children() else {
        return 0;
    };
    children
        .iter()
        .filter(|child| child.role().ok().is_some_and(|r| r == "AXStaticText"))
        .count()
}

fn find_char_subslice(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        return None;
    }
    let end = haystack.len() - needle.len();
    (from..=end).find(|&i| haystack[i..i + needle.len()] == *needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_rich_dom_classes() {
        assert!(is_rich_dom_class("ql-editor"));
        assert!(is_rich_dom_class("ProseMirror"));
        assert!(is_rich_dom_class("prosemirror"));
        assert!(is_rich_dom_class("slate-editor"));
        assert!(!is_rich_dom_class("plain-input"));
        assert!(!is_rich_dom_class(""));
    }

    #[test]
    fn classifies_rich_roles_and_subroles() {
        assert!(is_rich_role("AXStrongStyleGroup", None));
        assert!(is_rich_role("AXEmphasisStyleGroup", None));
        assert!(is_rich_role("AXCodeStyleGroup", None));
        assert!(is_rich_role("AXDeleteStyleGroup", None));
        assert!(is_rich_role("AXLink", None));
        assert!(is_rich_role("AXImage", None));
        assert!(is_rich_role("AXList", None));
        assert!(is_rich_role("AXGroup", Some("AXCodeStyleGroup")));
        assert!(!is_rich_role("AXGroup", None));
        assert!(!is_rich_role("AXTextArea", None));
        assert!(!is_rich_role("AXStaticText", None));
    }

    #[test]
    fn rich_tree_signals_is_rich_logic() {
        let plain = RichTreeSignals::default();
        assert!(!plain.is_rich());

        assert!(
            RichTreeSignals {
                has_rich_dom_class: true,
                ..Default::default()
            }
            .is_rich()
        );
        assert!(
            RichTreeSignals {
                has_rich_role: true,
                ..Default::default()
            }
            .is_rich()
        );
        assert!(
            RichTreeSignals {
                has_blockquote: true,
                ..Default::default()
            }
            .is_rich()
        );
        assert!(
            RichTreeSignals {
                has_multi_static_text_group: true,
                ..Default::default()
            }
            .is_rich()
        );
        assert!(
            RichTreeSignals {
                has_mention_node: true,
                ..Default::default()
            }
            .is_rich()
        );
    }

    #[test]
    fn mention_node_detection_rules() {
        assert!(is_mention_node_text("@Konstantin"));
        assert!(is_mention_node_text("@channel"));
        assert!(!is_mention_node_text("@"));
        assert!(!is_mention_node_text("@ space"));
        assert!(!is_mention_node_text("email@example.com"));
        assert!(!is_mention_node_text("Konstantin"));
    }

    #[test]
    fn f9_mention_guard_blocks_edits_overlapping_mention_node() {
        let full = "Hey @Konstantin teh doc is ready";
        let nodes = vec![
            "Hey ".to_string(),
            "@Konstantin".to_string(),
            " teh doc is ready".to_string(),
        ];

        // Editing "Konstantin" inside "@Konstantin" (5..15) is blocked.
        assert!(span_overlaps_mention_nodes(full, Span::new(5, 15), &nodes));
        // Editing the entire "@Konstantin" (4..15) is blocked.
        assert!(span_overlaps_mention_nodes(full, Span::new(4, 15), &nodes));
        // Editing "teh" after the mention (16..19) is allowed.
        assert!(!span_overlaps_mention_nodes(
            full,
            Span::new(16, 19),
            &nodes
        ));
        // Editing "Hey" before the mention (0..3) is allowed.
        assert!(!span_overlaps_mention_nodes(full, Span::new(0, 3), &nodes));
    }

    #[test]
    fn f9_mention_guard_allows_email_and_non_mention_text() {
        let full = "Write to email@example.com about teh bug";
        let nodes = vec!["Write to email@example.com about teh bug".to_string()];
        assert!(!span_overlaps_mention_nodes(
            full,
            Span::new(15, 22),
            &nodes
        ));
        assert!(!span_overlaps_mention_nodes(
            full,
            Span::new(33, 36),
            &nodes
        ));
    }

    #[test]
    fn f9_mention_guard_handles_insert_after_boundary_vs_inside() {
        let full = "Hi @Alice!";
        let nodes = vec!["Hi ".to_string(), "@Alice".to_string(), "!".to_string()];
        // Inserting strictly inside "@Alice" (3..9) at 5..5 is blocked.
        assert!(span_overlaps_mention_nodes(full, Span::new(5, 5), &nodes));
        // Inserting right after "@Alice" at 9..9 is allowed.
        assert!(!span_overlaps_mention_nodes(full, Span::new(9, 9), &nodes));
    }
}
