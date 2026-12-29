use super::*;
use crate::mac_broker::focused_window_pid::focused_window_pid;
use core_graphics::{
    event::{CGEvent, CGEventFlags},
    event_source::{CGEventSource, CGEventSourceStateID},
};
use harper_core::linting::Lint;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
fn wait_for(mut condition: impl FnMut() -> TextResult<bool>) -> TextResult<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(result) = pending_edit::poll() {
            result.map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
        }
        if condition()? {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("test update timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn apply(
    target: &TextTarget,
    snapshot: &str,
    span: Span<char>,
    suggestion: &Suggestion,
) -> TextResult<()> {
    MailTextHandler.write_text(target, snapshot, span, suggestion)?;
    wait_for(|| Ok(!pending_edit::is_pending()))
}
fn undo_redo(target: &TextTarget, before: &str, after: &str) -> TextResult<()> {
    // Command-Z and Command-Shift-Z only; no Send action or shortcut.
    for (flags, expected) in [
        (CGEventFlags::CGEventFlagCommand, before),
        (
            CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagShift,
            after,
        ),
    ] {
        let source = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(source.clone(), 6, down).unwrap();
            event.set_flags(flags);
            event.post_to_pid(target.pid);
        }
        wait_for(|| Ok(MailTextHandler.read_text(target)? == expected))?;
    }
    Ok(())
}

fn replacement(text: &str) -> Suggestion {
    Suggestion::ReplaceWith(text.chars().collect())
}

#[test]
fn ascii_range() {
    assert_eq!(text_range("a teh word", 2..5), Some((2..5, 2..5)));
}

#[test]
fn emoji_before_range() {
    assert_eq!(text_range("😀 teh", 2..5), Some((5..8, 3..6)));
}

#[test]
fn emoji_inside_range() {
    assert_eq!(text_range("a😀b", 1..2), Some((1..5, 1..3)));
}

#[test]
fn combining_marks_are_scalar_offsets() {
    assert_eq!(text_range("e\u{301} teh", 3..6), Some((4..7, 3..6)));
}

#[test]
fn joined_emoji_offsets() {
    let prefix = "👩‍💻 ";
    let text = format!("{prefix}teh");
    assert_eq!(
        text_range(&text, prefix.chars().count()..text.chars().count()),
        Some((prefix.len()..text.len(), 6..9))
    );
}

#[test]
fn paragraph_and_object_offsets_are_not_normalized() {
    assert_eq!(text_range("a\n\u{fffc}\r\nteh", 5..8), Some((7..10, 5..8)));
}

#[test]
fn empty_ranges_include_end_of_document() {
    assert_eq!(text_range("", 0..0), Some((0..0, 0..0)));
    assert_eq!(text_range("😀", 1..1), Some((4..4, 2..2)));
}

#[test]
fn invalid_ranges_are_rejected() {
    assert!(text_range("abc", Range { start: 2, end: 1 }).is_none());
    assert!(text_range("abc", 0..4).is_none());
    assert!(text_range("abc", 4..4).is_none());
}

#[test]
fn utf16_boundaries_do_not_split_surrogates() {
    assert_eq!(utf16_boundary("a😀b", 0), Some(0));
    assert_eq!(utf16_boundary("a😀b", 1), Some(1));
    assert_eq!(utf16_boundary("a😀b", 2), None);
    assert_eq!(utf16_boundary("a😀b", 3), Some(5));
    assert_eq!(utf16_boundary("a😀b", 4), Some(6));
    assert_eq!(utf16_boundary("a😀b", 5), None);
}

#[test]
fn replace_preserves_surrounding_unicode() {
    assert_eq!(
        edit("😀 teh", "😀 teh", Span::new(2, 5), &replacement("the")),
        Some((2..5, "the".into(), "😀 the".into()))
    );
}

#[test]
fn insertion_selects_nothing_at_span_end() {
    let suggestion = Suggestion::InsertAfter("!".chars().collect());
    assert_eq!(
        edit("😀 word", "😀 word", Span::new(2, 6), &suggestion),
        Some((6..6, "!".into(), "😀 word!".into()))
    );
}

#[test]
fn remove_selects_only_the_requested_span() {
    assert_eq!(
        edit("a teh b", "a teh b", Span::new(2, 6), &Suggestion::Remove),
        Some((2..6, "".into(), "a b".into()))
    );
}

#[test]
fn stale_edit_is_rejected_even_with_unchanged_selected_text() {
    assert!(edit("a teh", "b teh", Span::new(2, 5), &replacement("the")).is_none());
}

#[test]
fn invalid_edit_is_rejected_before_applying_suggestion() {
    assert!(edit("abc", "abc", Span::new(0, 4), &Suggestion::Remove).is_none());
}

#[test]
fn empty_body_insertion() {
    assert_eq!(
        edit("", "", Span::empty(0), &replacement("text")),
        Some((0..0, "text".into(), "text".into()))
    );
}

#[test]
fn clips_all_viewport_edges() {
    let viewport = Rect::new(10.0, 20.0, 100.0, 50.0);
    assert_eq!(
        intersect(Rect::new(0.0, 10.0, 200.0, 100.0), viewport),
        Some(viewport)
    );
    assert_eq!(
        intersect(Rect::new(5.0, 15.0, 15.0, 15.0), viewport),
        Some(Rect::new(10.0, 20.0, 10.0, 10.0))
    );
    assert_eq!(
        intersect(Rect::new(100.0, 60.0, 20.0, 20.0), viewport),
        Some(Rect::new(100.0, 60.0, 10.0, 10.0))
    );
}

#[test]
fn offscreen_and_touching_rectangles_are_empty() {
    let viewport = Rect::new(0.0, 0.0, 100.0, 100.0);
    for rect in [
        Rect::new(0.0, -20.0, 10.0, 10.0),
        Rect::new(0.0, 100.0, 10.0, 10.0),
        Rect::new(100.0, 0.0, 10.0, 10.0),
    ] {
        assert_eq!(intersect(rect, viewport), None);
    }
}

#[test]
fn nonfinite_or_degenerate_rectangles_are_rejected() {
    let viewport = Rect::new(-100.0, -100.0, 200.0, 200.0);
    for rect in [
        Rect::new(f64::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f64::INFINITY, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -1.0),
    ] {
        assert_eq!(intersect(rect, viewport), None);
    }
}

#[test]
fn negative_monitor_coordinates_are_valid() {
    let rect = Rect::new(-500.0, -100.0, 30.0, 14.0);
    assert_eq!(
        intersect(rect, Rect::new(-1000.0, -500.0, 800.0, 800.0)),
        Some(rect)
    );
}
fn focused_target(pid: i32, expected: EditorKind) -> TextResult<TextTarget> {
    let app = AXUIElement::application(pid);
    let focused = crate::mac_broker::ax_element_attribute(&app, "AXFocusedUIElement")?;
    let (element, kind) = focused_editor(&focused).ok_or("Focus the synthetic Mail editor")?;
    assert_eq!(kind, expected);
    Ok(TextTarget {
        pid,
        element,
        bundle_id: MailTextHandler::BUNDLE_ID.into(),
    })
}

fn collect(
    target: &TextTarget,
    lint: &mut crate::mac_broker::LintCallback<'_>,
) -> TextResult<Vec<ActionableLint>> {
    MailTextHandler
        .collect_lints(target.pid, &target.bundle_id, &target.element, lint)
        .ok_or_else(|| "Mail read failed".into())
}
/// Opt-in live regression test. Requires the exact synthetic fixture in the
/// focused Mail compose window. It never opens windows or enumerates messages.
/// Set HARPER_MAIL_TEST_EDITS=1 to also exercise native edits and undo/redo.
#[test]
#[ignore = "requires the separate synthetic subject-test composition"]
fn live_mail_subject() -> TextResult<()> {
    let pid: i32 = std::env::var("HARPER_MAIL_TEST_PID")?.parse()?;
    let target = focused_target(pid, EditorKind::Subject)?;
    let fixture = "Harper Mail test: teh subject";
    if MailTextHandler.read_text(&target)? != fixture {
        return Err("Not the synthetic subject; no edits made".into());
    }
    let start = fixture.find("teh").unwrap();
    let span = Span::new(start, start + 3);
    let lints = BTreeMap::from([(
        "Test".into(),
        vec![Lint {
            span,
            ..Lint::default()
        }],
    )]);
    let rects = collect(&target, &mut |_| lints.clone())?;
    assert!(!rects.is_empty());
    if std::env::var("HARPER_MAIL_TEST_EDITS").as_deref() == Ok("1") {
        assert!(
            MailTextHandler
                .write_text(&target, fixture, span, &replacement("\nnot inserted"))
                .is_err()
        );
        assert_eq!(MailTextHandler.read_text(&target)?, fixture);
        let prefix = "😀 e\u{301} 👩‍💻 ";
        apply(&target, fixture, Span::new(0, 0), &replacement(prefix))?;
        let unicode = format!("{prefix}{fixture}");
        let span = Span::new(
            span.start + prefix.chars().count(),
            span.end + prefix.chars().count(),
        );
        apply(&target, &unicode, span, &replacement("the"))?;
        let corrected = unicode.replace("teh", "the");
        assert_eq!(MailTextHandler.read_text(&target)?, corrected);
        assert!(
            MailTextHandler
                .write_text(&target, &unicode, span, &replacement("the"))
                .is_err()
        );
        undo_redo(&target, &unicode, &corrected)?;
        apply(&target, &corrected, span, &replacement("teh"))?;
        apply(
            &target,
            &unicode,
            Span::new(0, prefix.chars().count()),
            &Suggestion::Remove,
        )?;
        assert_eq!(MailTextHandler.read_text(&target)?, fixture);
    }
    Ok(())
}

#[test]
#[ignore = "requires an explicitly prepared Mail composition and Accessibility permission"]
fn live_mail_composition() -> TextResult<()> {
    let pid = std::env::var("HARPER_MAIL_TEST_PID")?.parse()?;
    let target = focused_target(pid, EditorKind::Body)?;
    let body = target.element.clone();
    let window = body.window()?;
    let fixture = "Harper Mail test 😀 e\u{301}: teh first line.\n".to_owned()
        + &(1..=65).map(|n| format!("Line {n}: This is teh test sentence with enough words to check scrolling and wrapped text.\n")).collect::<String>()
        + "Harper Mail test end: teh last line.";
    // Do not print actual draft contents when a fixture does not match.
    assert!(
        MailTextHandler.read_text(&target)? == fixture,
        "draft must exactly match the synthetic fixture"
    );
    let lints = |text: &str| {
        BTreeMap::from([(
            "MailTest".into(),
            text.match_indices("teh")
                .map(|(byte, _)| Lint {
                    span: Span::new_with_len(text[..byte].chars().count(), 3),
                    ..Lint::default()
                })
                .collect::<Vec<_>>(),
        )])
    };
    let scroll = body.parent()?;
    let bar = scroll
        .children()?
        .iter()
        .find(|child| child.role().is_ok_and(|r| r == "AXScrollBar"))
        .ok_or("no scroll bar")?
        .clone();
    let original_scroll = bar.value()?;
    let first = fixture[..fixture.find("teh").unwrap()].chars().count();
    let last = fixture[..fixture.rfind("teh").unwrap()].chars().count();
    let config = crate::config::Config::new();
    let dictionary = config.create_dictionary();
    let doc = harper_core::Document::new_markdown_default(&fixture, &dictionary);
    let curated = config.create_linter().organized_lints(&doc);
    for (rule, lints) in &curated {
        for lint in lints {
            text_bounds(&body, &fixture, lint.span, viewport(&body)?)
                .map_err(|error| format!("{rule} {:?}: {error}", lint.span))?;
        }
    }
    assert!(!collect(&target, &mut |_| curated.clone())?.is_empty());
    for value in [0.0, 0.5, 1.0] {
        bar.set_value(CFNumber::from(value).as_CFType())?;
        std::thread::sleep(Duration::from_millis(150));
        let viewport = viewport(&body)?;
        let started = Instant::now();
        let rects = collect(&target, &mut |text| {
            assert!(text == fixture, "linting must receive the complete body");
            lints(text)
        })?;
        eprintln!(
            "Mail scroll {value}: {} visible lints in {:?}",
            rects.len(),
            started.elapsed()
        );
        assert!(!rects.is_empty());
        assert!(rects.iter().all(
            |lint| lint.clip_rect == Some(viewport) && intersect(lint.rect, viewport).is_some()
        ));
        let has = |offset| rects.iter().any(|lint| lint.lint.span.start == offset);
        if value == 0.0 {
            assert!(has(first));
            assert!(!has(last));
        }
        if value == 1.0 {
            assert!(!has(first));
            assert!(has(last));
        }
        let lines = text_bounds(
            &body,
            &fixture,
            Span::new(0, fixture.chars().count()),
            viewport,
        )?;
        assert!(lines.len() > 2, "multiline ranges need separate rectangles");
        assert!(
            lines
                .iter()
                .all(|line| line.height < 30.0 && intersect(*line, viewport).is_some())
        );
    }
    bar.set_value(original_scroll)?;
    for child in window.children()?.iter().filter(|child| {
        child.identifier().is_ok_and(|id| {
            ["Mail.toField", "Mail.ccField", "Mail.bccField"]
                .iter()
                .any(|name| id == *name)
        })
    }) {
        let header = TextTarget {
            element: child.clone(),
            ..target.clone()
        };
        assert!(MailTextHandler.read_text(&header).is_err());
        assert!(
            MailTextHandler
                .write_text(&header, "", Span::empty(0), &replacement("forbidden"))
                .is_err()
        );
    }
    if std::env::var("HARPER_MAIL_TEST_EDITS").as_deref() == Ok("1") {
        assert_eq!(focused_window_pid()?, pid, "Mail must already be frontmost");
        for offset in [first, last] {
            let span = Span::new_with_len(offset, 3);
            apply(&target, &fixture, span, &replacement("the"))?;
            let (_, _, expected) = edit(&fixture, &fixture, span, &replacement("the")).unwrap();
            assert!(
                MailTextHandler
                    .write_text(&target, &fixture, span, &replacement("the"))
                    .is_err()
            );
            undo_redo(&target, &fixture, &expected)?;
            apply(&target, &expected, span, &replacement("teh"))?;
        }
        let span = Span::new_with_len(last, 3);
        let addition = " Unicode 😀 insertion longer than twenty UTF-16 units";
        let insert = Suggestion::InsertAfter(addition.chars().collect());
        apply(&target, &fixture, span, &insert)?;
        let (_, _, inserted) = edit(&fixture, &fixture, span, &insert).unwrap();
        apply(
            &target,
            &inserted,
            Span::new_with_len(span.end, addition.chars().count()),
            &Suggestion::Remove,
        )?;
        assert!(
            MailTextHandler.read_text(&target)? == fixture,
            "fixture must be restored"
        );
    }
    Ok(())
}
