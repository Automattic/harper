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

impl MailTextHandler {
    fn body_lints(
        pid: i32,
        body: AXUIElement,
        cache: &mut MailGeometryCache,
        lint: &mut dyn FnMut(&str) -> Lints,
    ) -> TextResult<Vec<ActionableLint>> {
        Self::editor_lints(pid, body, EditorKind::Body, cache, lint)
    }
}

fn wait_for(mut condition: impl FnMut() -> TextResult<bool>) -> TextResult<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(result) = MailTextHandler::poll_edit() {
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
    wait_for(|| Ok(!MailTextHandler::edit_pending()))
}

fn type_suffix(pid: i32, snapshot: &str, suffix: &str) -> Result<String, String> {
    // Create AX handles on this thread. Only PID and synthetic text cross threads.
    let type_text = || -> TextResult<String> {
        let app = AXUIElement::application(pid);
        let body =
            MailTextHandler::composition_body(&app.focused_window()?).ok_or("No test body")?;
        let end = snapshot.encode_utf16().count();
        let caret = marker_range(&body, marker(&body, end)?, marker(&body, end)?)?;
        body.set_attribute(
            &AXAttribute::new(&CFString::new("AXSelectedTextMarkerRange")),
            caret,
        )?;
        suffix
            .chars()
            .try_fold(snapshot.to_owned(), |mut expected, ch| {
                if focused_window_pid()? != pid
                    || !editor_is_focused(&app, &body)?
                    || read_body(&body)? != expected
                {
                    return Err("Test body or focus changed; typing stopped".into());
                }
                let source = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
                for down in [true, false] {
                    let event = CGEvent::new_keyboard_event(source.clone(), 0, down).unwrap();
                    event.set_flags(CGEventFlags::empty());
                    event.set_string(&ch.to_string());
                    event.post_to_pid(pid);
                }
                expected.push(ch);
                wait_for(|| Ok(read_body(&body)? == expected))?;
                std::thread::sleep(Duration::from_millis(40));
                Ok(expected)
            })
    };
    type_text().map_err(|error| error.to_string())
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

fn remap_span(before: &str, after: &str, span: Span<char>) -> Option<Span<char>> {
    span_mapper(before, after)(span)
}

fn replacement(text: &str) -> Suggestion {
    Suggestion::ReplaceWith(text.chars().collect())
}

#[test]
fn compose_requires_both_header_identifiers() {
    let ids = |values: &[&str]| values.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(is_composition_window(&ids(&[
        "Mail.toField",
        "Mail.subjectField"
    ])));
    for fields in [
        vec![],
        vec!["Mail.toField"],
        vec!["Mail.subjectField"],
        vec!["Mail.ccField"],
        vec!["MessageViewer"],
    ] {
        assert!(!is_composition_window(&ids(&fields)));
    }
}

#[test]
fn missing_focus_never_reads_text() {
    assert!(
        MailTextHandler::collect_lints(
            0,
            None,
            &mut MailGeometryCache::default(),
            &mut |_| panic!("no text access without a target")
        )
        .is_empty()
    );
}

#[test]
fn editor_identity_is_stable_and_field_specific() {
    let mut cache = MailGeometryCache::default();
    let element = AXUIElement::application(0);
    let body = cache.editor_id(&element, EditorKind::Body);
    assert_eq!(cache.editor_id(&element.clone(), EditorKind::Body), body);
    assert_ne!(cache.editor_id(&element, EditorKind::Subject), body);
}

#[test]
fn replacement_editors_receive_new_identities() {
    let mut cache = MailGeometryCache::default();
    let first = cache.editor_id(&AXUIElement::application(0), EditorKind::Body);
    assert_ne!(
        cache.editor_id(&AXUIElement::application(1), EditorKind::Body),
        first
    );
}

#[test]
fn clearing_mail_state_invalidates_editor_identity() {
    let mut cache = MailGeometryCache::default();
    let element = AXUIElement::application(0);
    assert!(!cache.clear());
    let first = cache.editor_id(&element, EditorKind::Body);
    assert!(cache.clear());
    assert!(!cache.clear());
    assert_ne!(cache.editor_id(&element, EditorKind::Body), first);
}

#[test]
fn subject_and_body_have_separate_cache_entries() {
    let mut cache = MailGeometryCache::default();
    let body = empty_layout();
    let subject = Layout {
        kind: EditorKind::Subject,
        ..body.clone()
    };
    let rects = cache.rectangles(&body);
    cache.rectangles(&subject);
    assert!(Arc::ptr_eq(&rects, &cache.rectangles(&body)));
    assert_eq!(cache.subject.as_ref().unwrap().0.kind, EditorKind::Subject);
}

#[test]
fn typing_keeps_only_complete_unchanged_paragraphs() {
    assert_eq!(
        unchanged_paragraph_prefix("first\nsecond\nlast", "first\nsecond\nlast typed"),
        13
    );
}

#[test]
fn typing_in_first_paragraph_keeps_no_old_geometry() {
    assert_eq!(
        unchanged_paragraph_prefix("first\nsecond", "firXst\nsecond"),
        0
    );
}

#[test]
fn removing_a_paragraph_boundary_invalidates_that_paragraph() {
    assert_eq!(
        unchanged_paragraph_prefix("first\nsecond\nthird", "first\nsecond third"),
        6
    );
}

#[test]
fn paragraph_offsets_count_unicode_scalars() {
    assert_eq!(
        unchanged_paragraph_prefix("😀 e\u{301}\nlast", "😀 e\u{301}\nlast typed"),
        5
    );
}

#[test]
fn cleared_text_has_no_unchanged_paragraphs() {
    assert_eq!(unchanged_paragraph_prefix("first\nsecond", ""), 0);
}

#[test]
fn growing_body_does_not_move_earlier_lines() {
    let original = Rect::new(10.0, 20.0, 600.0, 300.0);
    assert!(same_text_origin(
        original,
        Rect::new(10.0, 20.0, 600.0, 330.0)
    ));
    assert!(!same_text_origin(
        original,
        Rect::new(10.0, 20.0, 500.0, 300.0)
    ));
    assert!(!same_text_origin(
        original,
        Rect::new(10.0, 10.0, 600.0, 300.0)
    ));
}

#[test]
fn unchanged_spans_keep_their_offsets() {
    assert_eq!(
        remap_span("teh word", "teh word", Span::new(0, 3)),
        Some(Span::new(0, 3))
    );
}

#[test]
fn appending_preserves_earlier_words() {
    assert_eq!(
        remap_span("teh word", "teh words", Span::new(0, 3)),
        Some(Span::new(0, 3))
    );
}

#[test]
fn inserting_before_a_lint_shifts_only_its_offsets() {
    assert_eq!(
        remap_span("a teh word", "a new teh word", Span::new(2, 5)),
        Some(Span::new(6, 9))
    );
}

#[test]
fn deletion_before_a_lint_shifts_it_back() {
    assert_eq!(
        remap_span("a new teh word", "a teh word", Span::new(6, 9)),
        Some(Span::new(2, 5))
    );
}

#[test]
fn unicode_changes_shift_by_scalars_not_utf16_units() {
    assert_eq!(
        remap_span("a teh word", "a 👩‍💻 teh word", Span::new(2, 5)),
        Some(Span::new(6, 9))
    );
}

#[test]
fn editing_the_lint_removes_its_provisional_highlight() {
    assert_eq!(
        remap_span("a teh word", "a the word", Span::new(2, 5)),
        None
    );
}

#[test]
fn edits_touching_lint_boundaries_remove_it() {
    assert_eq!(remap_span("teh word", "tehs word", Span::new(0, 3)), None);
    assert_eq!(
        remap_span("a teh word", "a ste h word", Span::new(2, 5)),
        None
    );
}

#[test]
fn unrelated_repeated_words_are_not_searched_for() {
    assert_eq!(remap_span("teh teh", "the teh", Span::new(0, 3)), None);
    assert_eq!(
        remap_span("teh teh", "the teh", Span::new(4, 7)),
        Some(Span::new(4, 7))
    );
}

#[test]
fn replacing_everything_or_clearing_removes_lints() {
    assert_eq!(remap_span("teh", "correct", Span::new(0, 3)), None);
    assert_eq!(remap_span("teh", "", Span::new(0, 3)), None);
}

#[test]
fn remapping_round_trips_surviving_offsets() {
    let original = Span::new(2, 5);
    let shifted = remap_span("a teh word", "a new teh word", original).unwrap();
    assert_eq!(
        remap_span("a new teh word", "a teh word", shifted),
        Some(original)
    );
}

#[test]
fn out_of_range_provisional_lints_are_rejected() {
    assert_eq!(remap_span("abc", "abcd", Span::new(0, 8)), None);
}

#[test]
fn valid_empty_results_do_not_retain_old_lints() {
    assert!(remap_lints("teh", "the", &Lints::new()).is_empty());
}

#[test]
fn deleting_across_lines_cannot_keep_the_changed_lint() {
    assert_eq!(
        remap_span("first\nteh word\nlast", "first last", Span::new(6, 9)),
        None
    );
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

fn empty_layout() -> Layout {
    Layout {
        body: AXUIElement::application(0),
        kind: EditorKind::Body,
        text: "".into(),
        frame: Rect::new(0.0, 0.0, 100.0, 100.0),
        viewport: Rect::new(0.0, 0.0, 100.0, 100.0),
        layout_count: Some(1),
        lints: BTreeMap::new(),
    }
}

#[test]
fn unchanged_layout_reuses_geometry() {
    let mut cache = MailGeometryCache::default();
    let layout = empty_layout();
    let first = cache.rectangles(&layout);
    assert!(Arc::ptr_eq(&first, &cache.rectangles(&layout)));
}

#[test]
fn geometry_cache_invalidates_on_every_layout_input() {
    let changes: [fn(&mut Layout); 6] = [
        |layout| layout.body = AXUIElement::application(1),
        |layout| layout.text = "new text".into(),
        |layout| layout.frame.y -= 10.0,
        |layout| layout.viewport.height -= 10.0,
        |layout| layout.layout_count = Some(2),
        |layout| {
            layout.lints.insert("ChangedConfig".into(), Vec::new());
        },
    ];
    for change in changes {
        let mut cache = MailGeometryCache::default();
        let mut layout = empty_layout();
        let first = cache.rectangles(&layout);
        change(&mut layout);
        assert!(!Arc::ptr_eq(&first, &cache.rectangles(&layout)));
    }
}

#[test]
fn missing_layout_counter_disables_geometry_reuse() {
    let mut cache = MailGeometryCache::default();
    let layout = Layout {
        layout_count: None,
        ..empty_layout()
    };
    let first = cache.rectangles(&layout);
    assert!(!Arc::ptr_eq(&first, &cache.rectangles(&layout)));
}

#[test]
fn failed_geometry_does_not_retain_old_cache() {
    let mut cache = MailGeometryCache::default();
    let mut layout = empty_layout();
    cache.rectangles(&layout);
    layout.lints.insert(
        "InvalidSpan".into(),
        vec![Lint {
            span: Span::new(0, 5),
            ..Lint::default()
        }],
    );
    assert!(cache.rectangles(&layout).is_empty());
    assert!(cache.entry.is_none());
}

#[test]
fn lost_focus_clears_geometry_cache() {
    let mut cache = MailGeometryCache::default();
    cache.rectangles(&empty_layout());
    assert!(
        MailTextHandler::collect_lints(0, None, &mut cache, &mut |_| panic!(
            "no text access without a target"
        ))
        .is_empty()
    );
    assert!(cache.entry.is_none());
}

/// Opt-in live regression test. Requires the exact synthetic fixture in the
/// focused Mail compose window. It never opens windows or enumerates messages.
/// Set HARPER_MAIL_TEST_EDITS=1 to also exercise native edits and undo/redo.
#[test]
#[ignore = "requires the separate synthetic subject-test composition"]
fn live_mail_subject() -> TextResult<()> {
    let pid: i32 = std::env::var("HARPER_MAIL_TEST_PID")?.parse()?;
    let app = AXUIElement::application(pid);
    let window = app.focused_window()?;
    let element = MailTextHandler::composition_subject(&window).ok_or("No composition subject")?;
    let target = TextTarget {
        pid,
        element,
        bundle_id: MailTextHandler::BUNDLE_ID.into(),
    };
    let fixture = "Harper Mail test: teh subject";
    if MailTextHandler.read_text(&target)? != fixture {
        return Err("Not the synthetic subject; no edits made".into());
    }
    let body = MailTextHandler::composition_body(&window).ok_or("No body")?;
    let body_before = read_body(&body)?;
    let start = fixture.find("teh").unwrap();
    let span = Span::new(start, start + 3);
    let lints = BTreeMap::from([(
        "Test".into(),
        vec![Lint {
            span,
            ..Lint::default()
        }],
    )]);
    let rects = MailTextHandler::editor_lints(
        pid,
        target.element.clone(),
        EditorKind::Subject,
        &mut MailGeometryCache::default(),
        &mut |_| lints.clone(),
    )?;
    assert!(!rects.is_empty());
    if std::env::var("HARPER_MAIL_TEST_EDITS").as_deref() == Ok("1") {
        assert!(
            MailTextHandler
                .write_text(&target, fixture, span, &replacement("\nnot inserted"))
                .is_err()
        );
        let body_target = TextTarget {
            element: body.clone(),
            ..target.clone()
        };
        assert!(
            MailTextHandler
                .write_text(
                    &body_target,
                    &body_before,
                    Span::empty(0),
                    &replacement("\nnot inserted")
                )
                .is_err()
        );
        assert_eq!(MailTextHandler.read_text(&target)?, fixture);
        assert_eq!(read_body(&body)?, body_before);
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
    assert_eq!(read_body(&body)?, body_before);
    Ok(())
}

#[test]
#[ignore = "requires an explicitly prepared Mail composition and Accessibility permission"]
fn live_mail_composition() -> TextResult<()> {
    let pid = std::env::var("HARPER_MAIL_TEST_PID")?.parse()?;
    let app = AXUIElement::application(pid);
    let window = app.focused_window()?;
    let body = MailTextHandler::composition_body(&window).ok_or("not a compose window")?;
    let target = TextTarget {
        pid,
        bundle_id: MailTextHandler::BUNDLE_ID.into(),
        element: body.clone(),
    };
    let fixture = "Harper Mail test 😀 e\u{301}: teh first line.\n".to_owned()
        + &(1..=65).map(|n| format!("Line {n}: This is teh test sentence with enough words to check scrolling and wrapped text.\n")).collect::<String>()
        + "Harper Mail test end: teh last line.";
    // Do not print actual draft contents when a fixture does not match.
    assert!(
        MailTextHandler.read_text(&target)? == fixture,
        "draft must exactly match the synthetic fixture"
    );
    let mut lints = |text: &str| {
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
    let mut cache = MailGeometryCache::default();
    assert!(
        !MailTextHandler::body_lints(pid, body.clone(), &mut cache, &mut |_| curated.clone())?
            .is_empty()
    );
    for value in [0.0, 0.5, 1.0] {
        bar.set_value(CFNumber::from(value).as_CFType())?;
        std::thread::sleep(Duration::from_millis(150));
        let viewport = viewport(&body)?;
        let started = Instant::now();
        let rects = MailTextHandler::body_lints(pid, body.clone(), &mut cache, &mut |text| {
            assert!(text == fixture, "linting must receive the complete body");
            lints(text)
        })?;
        eprintln!(
            "Mail scroll {value}: {} visible lints in {:?}",
            rects.len(),
            started.elapsed()
        );
        assert!(!rects.is_empty());
        let cached = cache.entry.as_ref().unwrap().1.clone();
        let started = Instant::now();
        let repeated = MailTextHandler::body_lints(pid, body.clone(), &mut cache, &mut lints)?;
        eprintln!("Mail unchanged layout: {:?}", started.elapsed());
        assert!(Arc::ptr_eq(&cached, &cache.entry.as_ref().unwrap().1));
        assert_eq!(rects.len(), repeated.len());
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

        // Native input continues while geometry is collected. A full-snapshot
        // equality requirement would repeatedly clear every highlight here.
        let typing_fixture = fixture.clone();
        let writer =
            std::thread::spawn(move || type_suffix(pid, &typing_fixture, "01234567890123456789"));
        let samples = (0..6)
            .map(|_| {
                MailTextHandler::body_lints(pid, body.clone(), &mut cache, &mut lints)
                    .map(|lints| lints.len())
            })
            .collect::<Vec<_>>();
        let typed = writer
            .join()
            .expect("typing thread panicked")
            .map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
        // Restore the exact fixture before asserting, even if a geometry sample failed.
        apply(
            &target,
            &typed,
            Span::new(fixture.chars().count(), typed.chars().count()),
            &Suggestion::Remove,
        )?;
        eprintln!("Mail continuous-typing visible lint counts: {samples:?}");
        assert!(
            samples
                .iter()
                .all(|sample| sample.as_ref().is_ok_and(|count| *count > 0))
        );
        assert_eq!(MailTextHandler.read_text(&target)?, fixture);
    }
    Ok(())
}
