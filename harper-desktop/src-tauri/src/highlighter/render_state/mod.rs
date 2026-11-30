mod draw_highlight;
mod popup_layout;
mod render_lint_card;
mod tips;

use std::time::Instant;

use egui_commonmark::CommonMarkCache;
use harper_core::{Document, linting::LintKind};

use self::{
    draw_highlight::draw_highlight,
    popup_layout::{PopupLayout, approach},
    render_lint_card::{
        FIRST_ROW_OFFSET, LintCardAction, TipLayout, popup_layout_for_lint, render_lint_card,
        row_count, sidebar_target,
    },
};
use super::{AddToDictionary, DisableRule, IgnoreLint, OpenSettings};
use crate::{
    lint_kind_color::lint_kind_color,
    rect::{ActionableLint, Rect},
};

/// A lint marker, popup, or empty overlay region found during cursor hit-testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Lint(usize),
    Popup,
    None,
}

/// Stores highlighter-specific drawing state and renders it into an egui frame.
///
/// `Window` owns the native window and GPU plumbing; `RenderState` owns the content we want to draw
/// into that plumbing. This keeps future highlight rectangles, styling, and animation state out of
/// the platform/rendering infrastructure.
pub struct RenderState {
    /// Last successful accessibility read, retained when a later read fails.
    last_lints: Option<Vec<ActionableLint>>,

    /// Index of the lint whose suggestion popup is currently visible.
    highlighted_lint: Option<usize>,

    /// Index of the suggestion row that the user hovered last in the visible popup.
    shown_suggestion: Option<usize>,

    /// The tip chosen when this popup opened. `None` is a retained decision not to show a tip,
    /// not a request to reroll on the next frame; `highlighted_lint` identifies the session.
    current_tip: Option<&'static str>,

    /// Text measured with the owning window's egui fonts before drawing.
    tip_layout: Option<TipLayout>,

    /// Actual card bounds from the owning window, translated into screen coordinates.
    rendered_popup: Option<PopupLayout>,

    /// The flyout card's drawn offset from the list card's top, in points.
    current_sidebar_position: f32,

    /// When `render` last ran, used to move the sidebar at a speed that follows real time.
    last_render: Option<Instant>,

    /// Cache for markdown-rendered lint messages so popup redraws do not repeatedly rebuild markdown
    /// resources from scratch.
    markdown_cache: CommonMarkCache,

    /// Called when the user dismisses a lint so app-level ignored-lint state can be updated.
    ignore_lint: IgnoreLint,

    /// Called when the user adds a spelling lint's source text to the local dictionary.
    add_to_dictionary: AddToDictionary,

    /// Called when the user disables the rule that produced the selected lint.
    disable_rule: DisableRule,

    open_settings: OpenSettings,
}

impl RenderState {
    /// Creates render state through `set_lints` so initial lint data gets the same stale-popup guard
    /// used by later accessibility refreshes.
    pub fn new(
        rects: Vec<ActionableLint>,
        ignore_lint: IgnoreLint,
        add_to_dictionary: AddToDictionary,
        disable_rule: DisableRule,
        open_settings: OpenSettings,
    ) -> Self {
        let mut state = Self {
            last_lints: None,
            highlighted_lint: None,
            shown_suggestion: None,
            current_tip: None,
            tip_layout: None,
            rendered_popup: None,
            current_sidebar_position: FIRST_ROW_OFFSET,
            last_render: None,
            markdown_cache: CommonMarkCache::default(),
            ignore_lint,
            add_to_dictionary,
            disable_rule,
            open_settings,
        };
        state.set_lints(rects);
        state
    }

    /// Saves successful accessibility reads while retaining the previous lints after a failed read.
    ///
    /// Preserves the tip through geometry-only refreshes, but closes the popup if its index no
    /// longer refers to the same rule, span, and source text. Forget the shown suggestion when the
    /// refreshed lint has fewer rows. Conservatively closing on source changes prevents a popup
    /// (and its tip) from silently moving to another occurrence after an edit or lint reordering.
    ///
    /// Returns whether the display needs repainting. Compare data rather than callbacks: even an
    /// identical display must receive fresh suggestion actions targeting the latest OS element.
    pub fn set_lints(&mut self, lints: Vec<ActionableLint>) -> bool {
        let changed = !same_lint_display(self.lints(), &lints);
        if changed {
            self.invalidate_popup_bounds();
        }
        let popup_before = (self.highlighted_lint, self.shown_suggestion);
        let same_lint = self.highlighted_lint.is_some_and(|index| {
            self.lints()
                .get(index)
                .zip(lints.get(index))
                .is_some_and(|(old, new)| {
                    old.rule_name == new.rule_name
                        && old.lint.span == new.lint.span
                        && old.source_text == new.source_text
                })
        });
        if !same_lint {
            self.close_popup();
        }
        self.last_lints = Some(lints);

        let row_count = self
            .highlighted_lint
            .and_then(|index| self.lints().get(index))
            .map(|positioned_lint| row_count(&positioned_lint.lint));
        self.shown_suggestion = self
            .shown_suggestion
            .filter(|index| row_count.is_some_and(|row_count| *index < row_count));

        changed || popup_before != (self.highlighted_lint, self.shown_suggestion)
    }

    fn lints(&self) -> &[ActionableLint] {
        self.last_lints.as_deref().unwrap_or_default()
    }

    /// Updates which lint owns the suggestion popup without exposing render-state internals.
    ///
    /// Window/input code decides what the user interacted with, while `RenderState` owns the popup
    /// selection. Filtering invalid indexes here keeps stale cursor state from selecting a lint that
    /// disappeared after the latest accessibility read.
    ///
    /// Like the Chrome extension, each new selection starts again from the first suggestion row
    /// and makes one tip decision. Clicking the already-open lint does not reroll its tip.
    pub fn set_highlighted_lint(&mut self, highlighted_lint: Option<usize>) {
        self.open_popup(highlighted_lint, || {
            tips::choose_tip(&mut fastrand::Rng::new())
        });
    }

    /// Applies a popup transition, invoking the supplied selector only for a new valid session.
    fn open_popup(
        &mut self,
        highlighted_lint: Option<usize>,
        choose_tip: impl FnOnce() -> Option<&'static str>,
    ) {
        let highlighted_lint = highlighted_lint.filter(|index| *index < self.lints().len());
        if highlighted_lint.is_none() {
            self.close_popup();
            return;
        }
        if self.highlighted_lint != highlighted_lint {
            self.current_tip = choose_tip();
            self.tip_layout = None;
        }
        self.invalidate_popup_bounds();
        self.highlighted_lint = highlighted_lint;
        self.shown_suggestion = None;
        self.current_sidebar_position = FIRST_ROW_OFFSET;
        self.last_render = None;
    }

    /// Clears all popup-session state, including a selected tip, for every close path.
    pub fn close_popup(&mut self) {
        self.invalidate_popup_bounds();
        self.highlighted_lint = None;
        self.shown_suggestion = None;
        self.current_tip = None;
        self.tip_layout = None;
        self.current_sidebar_position = FIRST_ROW_OFFSET;
    }

    /// Checks if a given position touches a hit target.
    pub fn hit_target_at_pos(&self, pos: egui::Pos2) -> HitTarget {
        if self
            .popup_layout()
            .is_some_and(|layout| layout.contains(pos))
        {
            return HitTarget::Popup;
        }

        self.lints()
            .iter()
            .position(|positioned_lint| {
                rect_bounds(&positioned_lint.rect.with_friendly_padding()).contains(pos)
            })
            .map_or(HitTarget::None, HitTarget::Lint)
    }

    /// Invalidates native hit regions before changed geometry is painted.
    pub fn invalidate_popup_bounds(&mut self) {
        self.rendered_popup = None;
    }

    /// Returns the visible card bounds from the most recent owner frame, not maximum layout sizes.
    pub fn popup_layout(&self) -> Option<PopupLayout> {
        self.rendered_popup
    }

    /// Draws highlights and the active popup from the same state used by hit-testing so visible
    /// regions and clickable regions do not drift apart.
    ///
    /// Each monitor has its own window. `screen_rects` holds the bounds of every window, in the
    /// screen coordinates that lints and hit-testing use, and `window` is the index of the one being
    /// drawn. Lints are moved into that window's coordinates, and only one window draws the popup.
    ///
    /// Only the popup's owning window advances the sidebar animation and requests further frames.
    /// Once it reaches its target, an unchanged popup needs no ongoing repaint.
    pub fn render(&mut self, ui: &mut egui::Ui, screen_rects: &[egui::Rect], window: usize) {
        let window_rect = screen_rects[window];
        for positioned_lint in self.lints() {
            draw_highlight(
                ui,
                &to_window_space(&positioned_lint.rect, window_rect),
                &positioned_lint.lint,
            );
        }

        if let Some(index) = self.highlighted_lint
            && let Some(positioned_lint) = self.lints().get(index)
            && popup_window(screen_rects, &positioned_lint.rect) == Some(window)
        {
            // Only this window's fonts and DPI may determine popup measurements.
            self.tip_layout = self
                .current_tip
                .map(|tip| TipLayout::new(ui.painter(), tip));
            let target = sidebar_target(&self.lints()[index].lint, self.shown_suggestion);
            let now = Instant::now();
            let dt = self
                .last_render
                .map_or(0.0, |last| (now - last).as_secs_f32());
            self.last_render = Some(now);
            self.current_sidebar_position = approach(self.current_sidebar_position, target, dt);

            let positioned_lint = &self.lints()[index];
            let rect = to_window_space(&positioned_lint.rect, window_rect);
            let layout = popup_layout_for_lint(
                &rect,
                egui::Rect::from_min_size(egui::Pos2::ZERO, window_rect.size()),
                &positioned_lint.lint,
                self.current_sidebar_position,
                self.tip_layout.as_ref().map_or(0.0, TipLayout::height),
            );
            let lint = positioned_lint.lint.clone();
            let source_text = positioned_lint.source_text.clone();
            let popup_before = (self.highlighted_lint, self.shown_suggestion);

            let (action, rendered) = render_lint_card(
                ui,
                layout,
                &lint,
                &source_text,
                self.shown_suggestion,
                self.tip_layout.as_ref(),
                &mut self.markdown_cache,
            );
            // Save before actions: closing must not resurrect the just-painted bounds.
            self.rendered_popup = Some(PopupLayout {
                list: rendered.list.translate(window_rect.min.to_vec2()),
                flyout: rendered.flyout.translate(window_rect.min.to_vec2()),
            });
            match action {
                Some(LintCardAction::Close) => self.close_popup(),
                Some(LintCardAction::OpenSettings) => {
                    (self.open_settings)();
                    self.close_popup();
                }
                Some(LintCardAction::HoverSuggestion(suggestion)) => {
                    self.shown_suggestion = Some(suggestion);
                }
                Some(LintCardAction::ApplySuggestion(suggestion)) => {
                    if let Some(actionable_lint) = self
                        .last_lints
                        .as_mut()
                        .and_then(|lints| lints.get_mut(index))
                    {
                        actionable_lint.apply_suggestion(suggestion);
                    }

                    self.close_popup();
                }
                Some(LintCardAction::IgnoreLint) => {
                    if let Some((lint, source_text)) =
                        self.lints().get(index).map(|actionable_lint| {
                            (
                                actionable_lint.lint.clone(),
                                actionable_lint.source_text.clone(),
                            )
                        })
                    {
                        let document = Document::new_markdown_default_curated(&source_text);
                        (self.ignore_lint)(&lint, &document);
                    }

                    self.close_popup();
                }
                Some(LintCardAction::AddToDictionary) => {
                    if let Some((lint, source_text)) =
                        self.lints().get(index).map(|actionable_lint| {
                            (
                                actionable_lint.lint.clone(),
                                actionable_lint.source_text.clone(),
                            )
                        })
                    {
                        let document = Document::new_markdown_default_curated(&source_text);
                        let word = lint.get_str(document.get_source());
                        (self.add_to_dictionary)(&word);
                    }

                    self.close_popup();
                }
                Some(LintCardAction::DisableRule) => {
                    if let Some(rule_name) = self
                        .lints()
                        .get(index)
                        .map(|actionable_lint| actionable_lint.rule_name.clone())
                    {
                        (self.disable_rule)(&rule_name);
                    }

                    self.close_popup();
                }
                None => {}
            }

            // Actions happen after painting. Draw their result (including a cleared popup) on the
            // next frame, and keep the custom flyout animation alive only until it reaches target.
            let animating = self.highlighted_lint.is_some_and(|index| {
                self.current_sidebar_position
                    != sidebar_target(&self.lints()[index].lint, self.shown_suggestion)
            });
            if animating || popup_before != (self.highlighted_lint, self.shown_suggestion) {
                ui.ctx().request_repaint();
            }
        }
    }
}

/// Compares the ordered, display-relevant lint data without comparing OS suggestion callbacks.
/// Source text and rule identity also affect popup validity even when rectangles have not moved.
fn same_lint_display(old: &[ActionableLint], new: &[ActionableLint]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.rect == new.rect
                && old.lint == new.lint
                && old.rule_name == new.rule_name
                && old.source_text == new.source_text
        })
}

/// Converts accessibility rectangles into egui rectangles so rendering and hit-testing use the same
/// screen-space geometry.
fn rect_bounds(rect: &Rect) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(rect.x as f32, rect.y as f32),
        egui::vec2(rect.width as f32, rect.height as f32),
    )
}

/// Moves a screen-space rectangle into the coordinates of the window at `window_rect`, whose
/// top-left corner egui draws at the origin.
fn to_window_space(rect: &Rect, window_rect: egui::Rect) -> Rect {
    Rect::new(
        rect.x - window_rect.min.x as f64,
        rect.y - window_rect.min.y as f64,
        rect.width,
        rect.height,
    )
}

/// Picks the index of the window that draws the popup for the lint at `lint_rect`: the window that
/// contains the lint's center, or the nearest window when the center is outside all of them.
///
/// Exactly one window lays out and draws both cards within its viewport. When the center is on
/// the edge between two windows, the first one is picked.
fn popup_window(screen_rects: &[egui::Rect], lint_rect: &Rect) -> Option<usize> {
    let center = rect_bounds(lint_rect).center();

    screen_rects
        .iter()
        .map(|screen_rect| screen_rect.distance_sq_to_pos(center))
        .enumerate()
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(index, _)| index)
}

fn lint_kind_color32(lint_kind: LintKind) -> egui::Color32 {
    let color = lint_kind_color(lint_kind);

    egui::Color32::from_rgb(color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use harper_core::{
        Span,
        linting::{Lint, Suggestion},
    };
    use std::{cell::Cell, rc::Rc, time::Duration};

    fn lint_at(x: f64) -> ActionableLint {
        ActionableLint::new(
            Rect::new(x, 100.0, 40.0, 20.0),
            "ExampleRule".to_owned(),
            Lint {
                span: Span::new(0, 3),
                message: "Example message".to_owned(),
                suggestions: vec![
                    Suggestion::Remove,
                    Suggestion::ReplaceWith("the".chars().collect()),
                ],
                ..Lint::default()
            },
            "teh word".to_owned(),
            |_| {},
        )
    }

    fn state(lints: Vec<ActionableLint>) -> RenderState {
        RenderState::new(
            lints,
            Box::new(|_, _| {}),
            Box::new(|_| {}),
            Box::new(|_| {}),
            Box::new(|| {}),
        )
    }

    fn paint_frame(
        state: &mut RenderState,
        context: &egui::Context,
        window: usize,
        events: Vec<egui::Event>,
    ) -> Duration {
        // Advance the custom animation deterministically without sleeping in tests.
        state.last_render = Some(Instant::now() - Duration::from_millis(16));
        let output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    SCREENS[window].size(),
                )),
                events,
                ..Default::default()
            },
            |ui| state.render(ui, &SCREENS, window),
        );
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    fn rendered_cards(context: &egui::Context) -> PopupLayout {
        context.memory(|memory| PopupLayout {
            list: memory
                .area_rect(egui::Id::new("harper-lint-card-list"))
                .unwrap(),
            flyout: memory
                .area_rect(egui::Id::new("harper-lint-card-flyout"))
                .unwrap(),
        })
    }

    #[test]
    fn right_edge_rendered_cards_do_not_overlap() {
        let context = super::super::fonts::context();
        let mut state = state(vec![lint_at(1400.0)]);
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        let cards = rendered_cards(&context);
        assert!(
            !cards.list.intersects(cards.flyout),
            "rendered cards overlap: {cards:?}"
        );
    }

    #[test]
    fn right_edge_suggestion_click_applies_once() {
        let context = super::super::fonts::context();
        let applied = Rc::new(Cell::new(0));
        let count = applied.clone();
        let lint = lint_at(1400.0);
        let mut state = state(vec![ActionableLint::new(
            lint.rect,
            lint.rule_name,
            lint.lint,
            lint.source_text,
            move |_| count.set(count.get() + 1),
        )]);
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        let pos = rendered_cards(&context).list.min + egui::vec2(80.0, 20.0);
        for pressed in [true, false, true, false] {
            paint_frame(
                &mut state,
                &context,
                0,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(
            applied.get(),
            1,
            "visible suggestion must receive the click"
        );
        assert_eq!(state.popup_layout(), None);
    }

    fn paint_on_monitor(
        state: &mut RenderState,
        context: &egui::Context,
        screen: egui::Rect,
        events: Vec<egui::Event>,
    ) {
        state.last_render = Some(Instant::now() - Duration::from_millis(16));
        let _ = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen.size())),
                events,
                ..Default::default()
            },
            |ui| state.render(ui, &[screen], 0),
        );
    }

    #[test]
    fn rendered_cards_fit_monitor_edges_corners_and_small_viewports() {
        for size in [
            egui::vec2(800.0, 600.0),
            egui::vec2(350.0, 240.0),
            egui::vec2(180.0, 160.0),
        ] {
            for origin in [egui::Pos2::ZERO, egui::pos2(-1200.0, -400.0)] {
                let screen = egui::Rect::from_min_size(origin, size);
                for scale in [1.0, 1.5, 2.0] {
                    for (x, y) in [
                        (0.0, 0.0),
                        (0.5, 0.0),
                        (1.0, 0.0),
                        (0.0, 0.5),
                        (1.0, 0.5),
                        (0.0, 1.0),
                        (0.5, 1.0),
                        (1.0, 1.0),
                    ] {
                        for tip in [None, Some(tips::TIPS[2])] {
                            let context = super::super::fonts::context();
                            context.set_pixels_per_point(scale);
                            let mut lint = lint_at((origin.x + x * size.x) as f64);
                            lint.rect.y = (origin.y + y * size.y) as f64;
                            lint.lint.message = "A long **markdown** explanation. ".repeat(40);
                            let mut state = state(vec![lint]);
                            state.open_popup(Some(0), || tip);
                            for frame in 0..12 {
                                let events = if frame == 5 {
                                    vec![egui::Event::PointerMoved(
                                        rendered_cards(&context).list.min + egui::vec2(80.0, 50.0),
                                    )]
                                } else {
                                    Vec::new()
                                };
                                paint_on_monitor(&mut state, &context, screen, events);
                                if frame > 5 {
                                    assert_eq!(state.shown_suggestion, Some(1));
                                }
                                let cards = rendered_cards(&context);
                                let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                                assert!(
                                    viewport.contains_rect(cards.list),
                                    "list out of {viewport:?}: {cards:?}"
                                );
                                assert!(
                                    viewport.contains_rect(cards.flyout),
                                    "flyout out of {viewport:?}: {cards:?}"
                                );
                                assert!(!cards.list.intersects(cards.flyout), "overlap: {cards:?}");
                                let hits = state.popup_layout().unwrap();
                                assert_eq!(hits.list, cards.list.translate(origin.to_vec2()));
                                assert_eq!(hits.flyout, cards.flyout.translate(origin.to_vec2()));
                                assert_eq!(
                                    state.hit_target_at_pos(hits.list.center()),
                                    HitTarget::Popup
                                );
                                assert_eq!(
                                    state.hit_target_at_pos(hits.flyout.center()),
                                    HitTarget::Popup
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn short_monitor_scroll_reaches_footer_and_flyout_action() {
        for flyout in [false, true] {
            let context = super::super::fonts::context();
            let screen =
                egui::Rect::from_min_size(egui::pos2(-400.0, -100.0), egui::vec2(350.0, 240.0));
            let invoked = Rc::new(Cell::new(0));
            let count = invoked.clone();
            let mut lint = lint_at(-100.0);
            lint.rect.y = 50.0;
            lint.lint.message = "Long explanation. ".repeat(100);
            lint.lint.suggestions = vec![Suggestion::Remove; 20];
            let mut state = state(vec![lint]);
            if flyout {
                state.disable_rule = Box::new(move |_| count.set(count.get() + 1));
            } else {
                state.open_settings = Box::new(move || count.set(count.get() + 1));
            }
            state.open_popup(Some(0), || Some(tips::TIPS[0]));
            for _ in 0..10 {
                paint_on_monitor(&mut state, &context, screen, Vec::new());
            }
            let cards = rendered_cards(&context);
            let card = if flyout { cards.flyout } else { cards.list };
            // The tip follows the footer, so omit it for the footer-at-bottom click below.
            if !flyout {
                state.current_tip = None;
            }
            for _ in 0..20 {
                paint_on_monitor(
                    &mut state,
                    &context,
                    screen,
                    vec![
                        egui::Event::PointerMoved(card.center()),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            phase: egui::TouchPhase::Move,
                            delta: egui::vec2(0.0, -1000.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            let cards = rendered_cards(&context);
            let card = if flyout { cards.flyout } else { cards.list };
            let pos = egui::pos2(card.left() + 50.0, card.bottom() - 18.0);
            assert_eq!(
                state.hit_target_at_pos(pos + screen.min.to_vec2()),
                HitTarget::Popup
            );
            for pressed in [true, false] {
                paint_on_monitor(
                    &mut state,
                    &context,
                    screen,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(
                invoked.get(),
                1,
                "scrolled action must be reachable, flyout={flyout}"
            );
            assert_eq!(state.popup_layout(), None);
        }
    }

    #[test]
    fn narrow_monitor_scroll_reaches_close_button() {
        let context = super::super::fonts::context();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(180.0, 160.0));
        let settings = Rc::new(Cell::new(0));
        let count = settings.clone();
        let mut state = state(vec![lint_at(150.0)]);
        state.open_settings = Box::new(move || count.set(count.get() + 1));
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_on_monitor(&mut state, &context, screen, Vec::new());
        }
        let list = rendered_cards(&context).list;
        for _ in 0..20 {
            paint_on_monitor(
                &mut state,
                &context,
                screen,
                vec![
                    egui::Event::PointerMoved(list.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        delta: egui::vec2(-1000.0, -1000.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let pos = rendered_cards(&context).list.right_bottom() - egui::vec2(12.0, 18.0);
        for pressed in [true, false] {
            paint_on_monitor(
                &mut state,
                &context,
                screen,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(
            state.highlighted_lint, None,
            "close button must scroll into view"
        );
        assert_eq!(
            settings.get(),
            0,
            "the settings row must not take the close click"
        );
        assert_eq!(state.popup_layout(), None);
    }

    #[test]
    fn popup_bounds_clear_for_source_replacement_and_monitor_geometry() {
        let context = super::super::fonts::context();
        let other = super::super::fonts::context();
        let mut state = state(vec![lint_at(1400.0), lint_at(-1000.0)]);
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        assert!(state.popup_layout().is_some());
        state.invalidate_popup_bounds();
        assert_eq!(state.popup_layout(), None);
        paint_frame(&mut state, &context, 0, Vec::new());
        assert!(state.popup_layout().is_some());
        state.open_popup(Some(1), || None);
        assert_eq!(state.popup_layout(), None);
        paint_frame(&mut state, &context, 0, Vec::new());
        assert_eq!(
            state.popup_layout(),
            None,
            "old owner must not restore bounds"
        );
        for _ in 0..10 {
            paint_frame(&mut state, &other, 1, Vec::new());
        }
        let cards = rendered_cards(&other);
        assert_eq!(
            state.popup_layout().unwrap().list,
            cards.list.translate(EXTERNAL.min.to_vec2())
        );
        let mut changed = lint_at(-1000.0);
        changed.source_text.push('!');
        state.set_lints(vec![lint_at(1400.0), changed]);
        assert_eq!(state.popup_layout(), None);
        assert_eq!(state.highlighted_lint, None);
    }

    #[test]
    fn native_hit_bounds_follow_visible_cards_and_clear_on_changes() {
        let context = super::super::fonts::context();
        let mut state = state(vec![lint_at(1400.0)]);
        state.open_popup(Some(0), || None);
        assert_eq!(
            state.popup_layout(),
            None,
            "unpainted popup has no hit region"
        );
        for message in [
            "Short".to_owned(),
            "Long explanation. ".repeat(100),
            "Short".to_owned(),
        ] {
            let mut lint = lint_at(1400.0);
            lint.lint.message = message;
            state.set_lints(vec![lint]);
            for _ in 0..10 {
                paint_frame(&mut state, &context, 0, Vec::new());
            }
            let cards = rendered_cards(&context);
            assert_eq!(state.popup_layout(), Some(cards));
            assert_eq!(
                state.hit_target_at_pos(cards.flyout.center()),
                HitTarget::Popup
            );
            assert_eq!(
                state.hit_target_at_pos(cards.flyout.center_bottom() + egui::vec2(0.0, 2.0)),
                HitTarget::None
            );
            let gap = egui::pos2(
                (cards.flyout.right() + cards.list.left()) / 2.0,
                cards.list.center().y,
            );
            assert_eq!(state.hit_target_at_pos(gap), HitTarget::None);
        }
        let old = state.popup_layout().unwrap();
        let mut same = lint_at(1400.0);
        same.lint.message = "Short".to_owned();
        assert!(!state.set_lints(vec![same]));
        assert_eq!(state.popup_layout(), Some(old));
        state.set_lints(vec![lint_at(100.0)]);
        assert_eq!(
            state.popup_layout(),
            None,
            "moved lint must discard old bounds"
        );
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        state.close_popup();
        assert_eq!(state.popup_layout(), None);
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        state.set_lints(Vec::new()); // The native hide path clears lints.
        assert_eq!(state.popup_layout(), None);
    }

    #[test]
    fn other_monitor_does_not_replace_popup_measurements() {
        let owner = super::super::fonts::context();
        let other = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name("Harper Bold".into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        other.set_fonts(fonts);
        let mut state = state(vec![lint_at(1400.0)]);
        state.open_popup(Some(0), || Some(tips::TIPS[0]));
        for _ in 0..10 {
            paint_frame(&mut state, &owner, 0, Vec::new());
        }
        let tip = state.tip_layout.as_ref().unwrap().height();
        let bounds = state.popup_layout();
        paint_frame(&mut state, &other, 1, Vec::new());
        assert_eq!(
            tip,
            state.tip_layout.as_ref().unwrap().height(),
            "only the popup owner may measure its tip"
        );
        assert_eq!(state.popup_layout(), bounds);
    }

    #[test]
    fn popup_hit_takes_priority_over_underlying_lint() {
        let context = super::super::fonts::context();
        let mut underneath = lint_at(1120.0);
        underneath.rect.y = 150.0;
        let mut state = state(vec![lint_at(1400.0), underneath]);
        state.open_popup(Some(0), || None);
        for _ in 0..10 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        let pos = rect_bounds(&state.lints()[1].rect).center();
        assert!(rendered_cards(&context).flyout.contains(pos));
        assert_eq!(state.hit_target_at_pos(pos), HitTarget::Popup);
    }

    #[test]
    fn unchanged_empty_lints_do_not_repaint() {
        let mut state = state(Vec::new());
        assert!(!state.set_lints(Vec::new()));
    }

    #[test]
    fn identical_lints_do_not_repaint_or_close_popup() {
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || Some("Keep this tip"));
        assert!(!state.set_lints(vec![lint_at(100.0)]));
        assert_eq!(state.highlighted_lint, Some(0));
        assert_eq!(state.current_tip, Some("Keep this tip"));
    }

    #[test]
    fn changed_lint_data_repaints() {
        let changes: [fn(&mut ActionableLint); 11] = [
            |lint| lint.rect.x += 1.0,
            |lint| lint.rect.y += 1.0,
            |lint| lint.rect.width += 1.0,
            |lint| lint.rect.height += 1.0,
            |lint| lint.rule_name.push('!'),
            |lint| lint.source_text.push('!'),
            |lint| lint.lint.message.push('!'),
            |lint| lint.lint.span = Span::new(4, 8),
            |lint| lint.lint.lint_kind = LintKind::Spelling,
            |lint| lint.lint.suggestions.clear(),
            |lint| lint.lint.priority = 1,
        ];
        for change in changes {
            let mut state = state(vec![lint_at(100.0)]);
            let mut changed = lint_at(100.0);
            change(&mut changed);
            assert!(state.set_lints(vec![changed]));
        }
    }

    #[test]
    fn adding_removing_and_reordering_lints_repaints() {
        let mut state = state(Vec::new());
        assert!(state.set_lints(vec![lint_at(100.0)]));
        assert!(state.set_lints(vec![lint_at(100.0), lint_at(200.0)]));
        assert!(state.set_lints(vec![lint_at(200.0), lint_at(100.0)]));
        assert!(state.set_lints(vec![lint_at(100.0)]));
        assert!(state.set_lints(Vec::new()));
        assert!(!state.set_lints(Vec::new()));
    }

    #[test]
    fn unchanged_display_still_replaces_suggestion_callback() {
        let applied = Rc::new(Cell::new(false));
        let mut state = state(vec![lint_at(100.0)]);
        let lint = lint_at(100.0);
        let callback_applied = applied.clone();
        let updated = ActionableLint::new(
            lint.rect,
            lint.rule_name,
            lint.lint,
            lint.source_text,
            move |_| callback_applied.set(true),
        );
        assert!(!state.set_lints(vec![updated]));
        state.last_lints.as_mut().unwrap()[0].apply_suggestion(Suggestion::Remove);
        assert!(applied.get());
    }

    #[test]
    fn moving_lint_preserves_popup_but_repaints() {
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        assert!(state.set_lints(vec![lint_at(200.0)]));
        assert_eq!(state.highlighted_lint, Some(0));
    }

    #[test]
    fn changed_source_closes_popup_and_repaints() {
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        let mut changed = lint_at(100.0);
        changed.source_text.push('!');
        assert!(state.set_lints(vec![changed]));
        assert_eq!(state.highlighted_lint, None);
    }

    #[test]
    fn removed_lint_closes_popup_and_repaints() {
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        assert!(state.set_lints(Vec::new()));
        assert_eq!(state.highlighted_lint, None);
    }

    #[test]
    fn removed_suggestion_clears_selected_row_and_repaints() {
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        state.shown_suggestion = Some(1);
        let mut changed = lint_at(100.0);
        changed.lint.suggestions.pop();
        assert!(state.set_lints(vec![changed]));
        assert_eq!(state.highlighted_lint, Some(0));
        assert_eq!(state.shown_suggestion, None);
    }

    #[test]
    fn static_overlay_stops_requesting_frames() {
        let context = egui::Context::default();
        let mut state = state(vec![lint_at(100.0)]);
        for _ in 0..5 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        assert_eq!(
            paint_frame(&mut state, &context, 0, Vec::new()),
            Duration::MAX
        );
    }

    #[test]
    fn sidebar_animation_requests_frames_then_stops() {
        let context = egui::Context::default();
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        for _ in 0..30 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        state.shown_suggestion = Some(1);
        assert_eq!(
            paint_frame(&mut state, &context, 0, Vec::new()),
            Duration::ZERO
        );
        for _ in 0..100 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        assert_eq!(
            state.current_sidebar_position,
            sidebar_target(&state.lints()[0].lint, Some(1))
        );
        assert_eq!(
            paint_frame(&mut state, &context, 0, Vec::new()),
            Duration::MAX
        );
    }

    #[test]
    fn popup_animation_does_not_repaint_other_monitors() {
        let context = egui::Context::default();
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        state.shown_suggestion = Some(1);
        for _ in 0..5 {
            paint_frame(&mut state, &context, 1, Vec::new());
        }
        assert_eq!(state.current_sidebar_position, FIRST_ROW_OFFSET);
        assert_eq!(
            paint_frame(&mut state, &context, 1, Vec::new()),
            Duration::MAX
        );
    }

    #[test]
    fn applying_suggestion_requests_frame_to_clear_popup() {
        let context = egui::Context::default();
        let mut state = state(vec![lint_at(100.0)]);
        state.open_popup(Some(0), || None);
        for _ in 0..30 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        let pos = state.popup_layout().unwrap().list.min + egui::vec2(80.0, 20.0);
        for pressed in [true, false] {
            let delay = paint_frame(
                &mut state,
                &context,
                0,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            assert_eq!(delay, Duration::ZERO);
        }
        assert_eq!(state.highlighted_lint, None);
        for _ in 0..30 {
            paint_frame(&mut state, &context, 0, Vec::new());
        }
        assert_eq!(
            paint_frame(&mut state, &context, 0, Vec::new()),
            Duration::MAX
        );
    }

    /// A built-in display at the origin, with an external display to its left and above it.
    const BUILT_IN: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1512.0, 982.0));
    const EXTERNAL: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(-3008.0, -392.0), egui::pos2(0.0, 1300.0));
    const SCREENS: [egui::Rect; 2] = [BUILT_IN, EXTERNAL];

    #[test]
    fn to_window_space_moves_rect_by_window_origin() {
        let rect = Rect::new(-2900.0, -300.0, 30.0, 12.0);

        assert_eq!(
            to_window_space(&rect, EXTERNAL),
            Rect::new(108.0, 92.0, 30.0, 12.0)
        );
        assert_eq!(to_window_space(&rect, BUILT_IN), rect);
    }

    #[test]
    fn popup_with_tip_uses_window_coordinates_and_preserves_hit_test_size() {
        let rect = Rect::new(-2900.0, -300.0, 30.0, 12.0);
        let lint = harper_core::linting::Lint::default();

        for tip_height in [0.0, 80.0] {
            let screen_layout =
                popup_layout_for_lint(&rect, EXTERNAL, &lint, FIRST_ROW_OFFSET, tip_height);
            let window_layout = popup_layout_for_lint(
                &to_window_space(&rect, EXTERNAL),
                egui::Rect::from_min_size(egui::Pos2::ZERO, EXTERNAL.size()),
                &lint,
                FIRST_ROW_OFFSET,
                tip_height,
            );

            assert_eq!(
                window_layout.list,
                screen_layout.list.translate(-EXTERNAL.min.to_vec2())
            );
            assert_eq!(
                window_layout.flyout,
                screen_layout.flyout.translate(-EXTERNAL.min.to_vec2())
            );
        }
    }

    #[test]
    fn popup_window_contains_lint() {
        let on_built_in = Rect::new(100.0, 100.0, 30.0, 12.0);
        let on_external = Rect::new(-2900.0, -300.0, 30.0, 12.0);

        assert_eq!(popup_window(&SCREENS, &on_built_in), Some(0));
        assert_eq!(popup_window(&SCREENS, &on_external), Some(1));
    }

    #[test]
    fn popup_window_is_nearest_when_lint_center_is_off_screen() {
        let below_built_in = Rect::new(100.0, 975.0, 30.0, 20.0);
        let left_of_external = Rect::new(-3030.0, 100.0, 30.0, 12.0);

        assert_eq!(popup_window(&SCREENS, &below_built_in), Some(0));
        assert_eq!(popup_window(&SCREENS, &left_of_external), Some(1));
        assert_eq!(popup_window(&[BUILT_IN], &left_of_external), Some(0));
    }

    #[test]
    fn popup_window_picks_one_window_for_lint_on_shared_edge() {
        let on_edge = Rect::new(-15.0, 100.0, 30.0, 12.0);

        assert_eq!(popup_window(&SCREENS, &on_edge), Some(0));
        assert_eq!(popup_window(&[EXTERNAL, BUILT_IN], &on_edge), Some(0));
    }
}
