//! Advance native edits between event-loop turns. Waiting inside an egui click
//! callback can prevent macOS from completing Harper's own focus handoff.
//! All AX handles stay on their capturing thread; no keyboard event is retried.

use super::*;
use crate::mac_broker::focused_window_pid::focused_window_pid;
use core_foundation::{
    base::{CFTypeID, CFTypeRef},
    boolean::CFBoolean,
};
use core_graphics::{
    event::{CGEvent, CGEventFlags},
    event_source::{CGEventSource, CGEventSourceStateID},
};
use objc2_app_kit::NSRunningApplication;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

// These public ApplicationServices functions are not bound by accessibility-sys.
unsafe extern "C" {
    fn AXTextMarkerRangeGetTypeID() -> CFTypeID;
    fn AXTextMarkerRangeCopyStartMarker(range: CFTypeRef) -> CFTypeRef;
    fn AXTextMarkerRangeCopyEndMarker(range: CFTypeRef) -> CFTypeRef;
}

thread_local! {
    static QUEUE: RefCell<EditQueue> = RefCell::new(EditQueue::default());
}

#[derive(Default)]
struct EditQueue {
    pending: Option<PendingEdit>,
    outcome: Option<Result<(), String>>,
}

struct PendingEdit {
    target: TextTarget,
    window: AXUIElement,
    kind: EditorKind,
    snapshot: String,
    range: Range<usize>,
    replacement: String,
    expected: String,
    stage: Stage,
    deadline: Instant,
}

enum Stage {
    Activate,
    Focus,
    Select,
    Input(Selection),
    Verify,
}

impl Stage {
    fn label(&self) -> &'static str {
        match self {
            Self::Activate => "Mail activation",
            Self::Focus => "Mail activation confirmation",
            Self::Select => "Mail editor focus",
            Self::Input(_) => "Mail selection confirmation",
            Self::Verify => "Mail replacement confirmation",
        }
    }
}

struct Selection {
    name: &'static str,
    value: CFType,
    units: Range<usize>,
}

pub fn queue(
    target: &TextTarget,
    snapshot: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> TextResult<()> {
    if is_pending() {
        return Err("A Mail edit is already in progress.".into());
    }
    let kind = editor_kind(target)?;
    let current = MailTextHandler.read_text(target)?;
    let (range, replacement, expected) = edit(snapshot, &current, span, suggestion)
        .ok_or("Mail text changed. Select a current suggestion.")?;
    if expected == snapshot {
        return Ok(());
    }
    if !supports_native_input(kind, &replacement) {
        return Err("Mail cannot apply this replacement safely. Edit the text directly.".into());
    }
    let pending = PendingEdit {
        target: target.clone(),
        window: target.element.window()?,
        kind,
        snapshot: snapshot.to_owned(),
        range,
        replacement,
        expected,
        stage: Stage::Activate,
        deadline: Instant::now() + Duration::from_secs(1),
    };
    QUEUE.with(|queue| queue.borrow_mut().pending = Some(pending));
    Ok(())
}

pub fn is_pending() -> bool {
    QUEUE.with(|queue| queue.borrow().pending.is_some())
}

pub fn report_error(error: String) {
    QUEUE.with(|queue| queue.borrow_mut().outcome = Some(Err(error)));
}

pub fn poll() -> Option<Result<(), String>> {
    QUEUE.with(|queue| {
        let mut queue = queue.borrow_mut();
        if let Some(outcome) = queue.outcome.take() {
            return Some(outcome);
        }
        let pending = queue.pending.take()?;
        let stage = pending.stage.label();
        match pending.advance() {
            Ok(Some(pending)) => {
                queue.pending = Some(pending);
                None
            }
            Ok(None) => Some(Ok(())),
            Err(error) => Some(Err(format!("{stage}: {error}"))),
        }
    })
}

impl PendingEdit {
    fn advance(mut self) -> TextResult<Option<Self>> {
        let app = AXUIElement::application(self.target.pid);
        let element = &self.target.element;
        let next = match &self.stage {
            Stage::Activate => {
                if app.focused_window()? != self.window || editor_kind(&self.target)? != self.kind {
                    return Err("The composition window changed.".into());
                }
                let front = focused_window_pid()?;
                if front != self.target.pid {
                    if !is_harper(front) {
                        return Err("Another application has focus.".into());
                    }
                    app.set_frontmost(true)?;
                }
                Some(Stage::Focus)
            }
            Stage::Focus => {
                if focused_window_pid()? != self.target.pid {
                    if !is_harper(focused_window_pid()?) {
                        return Err("Another application has focus.".into());
                    }
                    None
                } else {
                    self.verify_window(&app)?;
                    element.set_attribute(&AXAttribute::focused(), CFBoolean::true_value())?;
                    Some(Stage::Select)
                }
            }
            Stage::Select => {
                self.verify_window(&app)?;
                if !editor_is_focused(&app, element)? {
                    None
                } else {
                    self.verify_snapshot()?;
                    let selection =
                        selection(element, self.kind, &self.snapshot, self.range.clone())?;
                    element.set_attribute(
                        &AXAttribute::new(&CFString::new(selection.name)),
                        selection.value.clone(),
                    )?;
                    Some(Stage::Input(selection))
                }
            }
            Stage::Input(selection) => {
                self.verify_window(&app)?;
                if !editor_is_focused(&app, element)? {
                    return Err("The editor focus changed.".into());
                }
                self.verify_snapshot()?;
                if !selection_matches(element, self.kind, selection)? {
                    None
                } else {
                    post_input(self.target.pid, &self.replacement)?;
                    Some(Stage::Verify)
                }
            }
            Stage::Verify => {
                if MailTextHandler.read_text(&self.target)? == self.expected {
                    return Ok(None);
                }
                None
            }
        };
        if let Some(next) = next {
            self.stage = next;
            self.deadline = Instant::now() + Duration::from_secs(1);
        } else if Instant::now() >= self.deadline {
            return Err(
                "The accessibility update timed out. Check the text before another attempt.".into(),
            );
        }
        Ok(Some(self))
    }

    fn verify_window(&self, app: &AXUIElement) -> TextResult<()> {
        if focused_window_pid()? != self.target.pid || app.focused_window()? != self.window {
            return Err("The composition window lost focus.".into());
        }
        Ok(())
    }

    fn verify_snapshot(&self) -> TextResult<()> {
        if MailTextHandler.read_text(&self.target)? != self.snapshot {
            return Err("Mail text changed. Select a current suggestion.".into());
        }
        Ok(())
    }
}

fn is_harper(pid: i32) -> bool {
    pid == std::process::id() as i32
        || NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| {
            if app
                .bundleIdentifier()
                .is_some_and(|id| id.to_string() == crate::mac_broker::BUNDLE_ID)
            {
                return true;
            }
            // Development builds have no bundle identifier. Match the executable,
            // not a process name, so the parent app can hand focus back safely too.
            let Ok(executable) = std::env::current_exe().and_then(std::fs::canonicalize) else {
                return false;
            };
            app.executableURL()
                .and_then(|url| url.path())
                .is_some_and(|path| {
                    std::fs::canonicalize(path.to_string()).is_ok_and(|path| path == executable)
                })
        })
}

fn selection(
    element: &AXUIElement,
    kind: EditorKind,
    snapshot: &str,
    span: Range<usize>,
) -> TextResult<Selection> {
    let (bytes, units) = text_range(snapshot, span).ok_or("Invalid edit range.")?;
    match kind {
        EditorKind::Body => {
            let start = marker(element, units.start)?;
            let value = marker_range(element, start.clone(), marker(element, units.end)?)?;
            let prefix = marker_range(element, attribute(element, "AXStartTextMarker")?, start)?;
            if range_text(element, &prefix)? != snapshot[..bytes.start]
                || range_text(element, &value)? != snapshot[bytes]
            {
                return Err("The body selection could not be mapped safely.".into());
            }
            Ok(Selection {
                name: "AXSelectedTextMarkerRange",
                value,
                units,
            })
        }
        EditorKind::Subject => {
            let value = cf_range(units.clone())?;
            if cf_type_to_string(&parameter(element, "AXStringForRange", &value)?).as_deref()
                != Some(&snapshot[bytes])
            {
                return Err("The subject selection could not be mapped safely.".into());
            }
            Ok(Selection {
                name: "AXSelectedTextRange",
                value,
                units,
            })
        }
    }
}

fn selection_matches(
    element: &AXUIElement,
    kind: EditorKind,
    expected: &Selection,
) -> TextResult<bool> {
    let actual = attribute(element, expected.name)?;
    if actual == expected.value {
        return Ok(true);
    }
    // WebKit may return new marker objects for the same selection after layout.
    // Compare document offsets, not screen bounds or repeated selected strings.
    let units = match kind {
        EditorKind::Body => {
            if actual.type_of() != unsafe { AXTextMarkerRangeGetTypeID() } {
                return Err("Invalid marker selection.".into());
            }
            let index = |copy: unsafe extern "C" fn(CFTypeRef) -> CFTypeRef| -> TextResult<usize> {
                let raw = unsafe { copy(actual.as_CFTypeRef()) };
                if raw.is_null() {
                    return Err("Missing selection marker.".into());
                }
                marker_index(element, &unsafe { CFType::wrap_under_create_rule(raw) })
            };
            index(AXTextMarkerRangeCopyStartMarker)?..index(AXTextMarkerRangeCopyEndMarker)?
        }
        EditorKind::Subject => {
            let mut range = CFRange {
                location: 0,
                length: 0,
            };
            if !is_ax_value(&actual, kAXValueTypeCFRange)
                || !unsafe {
                    AXValueGetValue(
                        actual.as_CFTypeRef().cast_mut().cast(),
                        kAXValueTypeCFRange,
                        (&mut range as *mut CFRange).cast(),
                    )
                }
            {
                return Err("Invalid subject selection.".into());
            }
            let start = usize::try_from(range.location)?;
            start
                ..start
                    .checked_add(usize::try_from(range.length)?)
                    .ok_or("Invalid selection length.")?
        }
    };
    Ok(units == expected.units)
}

fn supports_native_input(kind: EditorKind, replacement: &str) -> bool {
    // A leading newline is interpreted as an editing command: Mail can discard
    // the remaining payload after replacing the selection. Other control keys
    // can move focus. Reject these before changing focus or selection.
    !replacement.starts_with(char::is_control)
        && replacement.chars().all(|ch| {
            !matches!(ch, '\u{2028}' | '\u{2029}')
                && (!ch.is_control() || (kind == EditorKind::Body && ch == '\n'))
        })
}

fn post_input(pid: i32, replacement: &str) -> TextResult<()> {
    let source =
        CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "Keyboard unavailable.")?;
    let key = if replacement.is_empty() { 51 } else { 0 };
    let event = |down| {
        CGEvent::new_keyboard_event(source.clone(), key, down)
            .map_err(|_| "Keyboard event unavailable.")
    };
    let down = event(true)?;
    let up = event(false)?;
    for event in [&down, &up] {
        event.set_flags(CGEventFlags::empty());
        if !replacement.is_empty() {
            event.set_string(replacement);
        }
    }
    down.post_to_pid(pid);
    up.post_to_pid(pid);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_input_accepts_words_unicode_spaces_and_deletion() {
        for kind in [EditorKind::Body, EditorKind::Subject] {
            for text in ["", "the", " ", "😀 e\u{301} 👩‍💻"] {
                assert!(supports_native_input(kind, text));
            }
        }
    }

    #[test]
    fn control_commands_are_rejected_before_selection() {
        for kind in [EditorKind::Body, EditorKind::Subject] {
            for text in [
                "\n",
                "\nremaining text",
                "\rtext",
                "\ttext",
                "a\tword",
                "a\0word",
                "a\u{2028}word",
                "a\u{2029}word",
            ] {
                assert!(!supports_native_input(kind, text));
            }
        }
    }

    #[test]
    fn only_body_accepts_embedded_line_breaks() {
        assert!(supports_native_input(EditorKind::Body, "first\nsecond"));
        assert!(!supports_native_input(EditorKind::Subject, "first\nsecond"));
    }
}
