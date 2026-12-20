use harper_core::linting::Lint;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const POST_EDIT_INVALIDATION_TIMEOUT: Duration = Duration::from_secs(2);

struct PendingPostEdit {
    pre_edit_text: String,
    invalidated_at: Instant,
}

#[derive(Default)]
pub struct DebounceState {
    last_observed_text: Option<String>,
    last_text_change: Option<Instant>,
    last_linted_text: Option<String>,
    last_lints: BTreeMap<String, Vec<Lint>>,
    invalidated: bool,
    pending_post_edit: Option<PendingPostEdit>,
}

impl DebounceState {
    /// Clears cached lints and forces the next `status` call to re-lint immediately.
    pub fn invalidate(&mut self) {
        self.last_observed_text = None;
        self.last_text_change = None;
        self.last_linted_text = None;
        self.last_lints.clear();
        self.invalidated = true;
        self.pending_post_edit = None;
    }

    /// Clears cached lints after a suggestion edit and arms an immediate re-lint once the editor
    /// text changes from `pre_edit_text`.
    ///
    /// Async input-based edits (such as macOS `CGEvent` keystrokes) may not have landed on the
    /// very next 16 ms poll. Keeping the invalidation armed while polls still observe
    /// `pre_edit_text` avoids consuming it prematurely and waiting a full `debounce_ms` once the
    /// updated text appears.
    pub fn invalidate_after_edit(&mut self, pre_edit_text: &str) {
        self.invalidate_after_edit_at(pre_edit_text, Instant::now());
    }

    fn invalidate_after_edit_at(&mut self, pre_edit_text: &str, now: Instant) {
        self.last_observed_text = None;
        self.last_text_change = None;
        self.last_linted_text = None;
        self.last_lints.clear();
        self.invalidated = false;
        self.pending_post_edit = Some(PendingPostEdit {
            pre_edit_text: pre_edit_text.to_string(),
            invalidated_at: now,
        });
    }

    pub fn status(&mut self, text: &str, debounce_ms: u64) -> DebounceStatus {
        self.status_at(text, debounce_ms, Instant::now())
    }

    fn status_at(&mut self, text: &str, debounce_ms: u64, now: Instant) -> DebounceStatus {
        if debounce_ms == 0 {
            self.invalidated = false;
            self.pending_post_edit = None;
            return DebounceStatus::Ready;
        }

        if let Some(pending) = &self.pending_post_edit {
            let text_changed = text != pending.pre_edit_text;
            let expired = now.saturating_duration_since(pending.invalidated_at)
                >= POST_EDIT_INVALIDATION_TIMEOUT;

            if text_changed || expired {
                self.pending_post_edit = None;
                self.last_observed_text = Some(text.to_string());
                self.last_text_change = Some(now);
                self.last_linted_text = None;
                return DebounceStatus::Ready;
            }

            return DebounceStatus::Cached(self.last_lints.clone());
        }

        if self.invalidated {
            self.invalidated = false;
            self.last_observed_text = Some(text.to_string());
            self.last_text_change = Some(now);
            self.last_linted_text = None;
            return DebounceStatus::Ready;
        }

        if self.last_observed_text.as_deref() != Some(text) {
            self.last_observed_text = Some(text.to_string());
            self.last_text_change = Some(now);
            self.last_linted_text = None;

            return DebounceStatus::Cached(self.last_lints.clone());
        }

        if self.last_linted_text.as_deref() == Some(text) {
            return DebounceStatus::Cached(self.last_lints.clone());
        }

        let Some(last_text_change) = self.last_text_change else {
            self.last_text_change = Some(now);
            return DebounceStatus::Cached(self.last_lints.clone());
        };

        if now.saturating_duration_since(last_text_change) < Duration::from_millis(debounce_ms) {
            return DebounceStatus::Cached(self.last_lints.clone());
        }

        DebounceStatus::Ready
    }

    pub fn store_lints(
        &mut self,
        text: &str,
        debounce_ms: u64,
        lints: &BTreeMap<String, Vec<Lint>>,
    ) {
        if debounce_ms == 0 {
            return;
        }

        self.last_linted_text = Some(text.to_string());
        self.last_lints = lints.clone();
    }
}

pub enum DebounceStatus {
    Ready,
    Cached(BTreeMap<String, Vec<Lint>>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalidate_clears_cached_lints_and_triggers_immediate_relint() {
        let mut state = DebounceState::default();
        let mut cached = BTreeMap::new();
        cached.insert("Rule".to_string(), vec![Lint::default()]);

        assert!(matches!(
            state.status("teh", 500),
            DebounceStatus::Cached(_)
        ));
        state.store_lints("teh", 500, &cached);
        assert!(matches!(
            state.status("teh", 500),
            DebounceStatus::Cached(ref lints) if lints.len() == 1
        ));

        state.invalidate();

        assert!(matches!(state.status("the", 500), DebounceStatus::Ready));
        state.store_lints("the", 500, &BTreeMap::new());
        assert!(matches!(
            state.status("the", 500),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));
        // Subsequent edits still debounce normally.
        assert!(matches!(
            state.status("the!", 500),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));
    }

    #[test]
    fn invalidate_after_edit_waits_past_pre_edit_polls_and_relints_on_change() {
        let mut state = DebounceState::default();
        let mut cached = BTreeMap::new();
        cached.insert("Rule".to_string(), vec![Lint::default()]);
        let t0 = Instant::now();

        assert!(matches!(
            state.status_at("teh world", 500, t0),
            DebounceStatus::Cached(_)
        ));
        state.store_lints("teh world", 500, &cached);

        state.invalidate_after_edit_at("teh world", t0);

        // Next 16 ms polls still read the pre-edit text before async CGEvent keystrokes land:
        // stale highlights stay cleared and invalidation is NOT consumed prematurely.
        assert!(matches!(
            state.status_at("teh world", 500, t0 + Duration::from_millis(16)),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));
        assert!(matches!(
            state.status_at("teh world", 500, t0 + Duration::from_millis(32)),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));

        // The moment text changes from `pre_edit_text`, it re-lints immediately without waiting
        // `debounce_ms`.
        assert!(matches!(
            state.status_at("the world", 500, t0 + Duration::from_millis(48)),
            DebounceStatus::Ready
        ));
        state.store_lints("the world", 500, &BTreeMap::new());

        // Subsequent unrelated typing still debounces normally.
        assert!(matches!(
            state.status_at("the world!", 500, t0 + Duration::from_millis(64)),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));
    }

    #[test]
    fn invalidate_after_edit_relints_immediately_for_synchronous_edit() {
        let mut state = DebounceState::default();
        let t0 = Instant::now();

        state.invalidate_after_edit_at("teh", t0);

        assert!(matches!(
            state.status_at("the", 500, t0 + Duration::from_millis(16)),
            DebounceStatus::Ready
        ));
    }

    #[test]
    fn invalidate_after_edit_expires_if_text_never_changes() {
        let mut state = DebounceState::default();
        let t0 = Instant::now();

        state.invalidate_after_edit_at("teh", t0);

        assert!(matches!(
            state.status_at("teh", 500, t0 + Duration::from_millis(500)),
            DebounceStatus::Cached(ref lints) if lints.is_empty()
        ));
        assert!(matches!(
            state.status_at("teh", 500, t0 + POST_EDIT_INVALIDATION_TIMEOUT),
            DebounceStatus::Ready
        ));
    }

    #[test]
    fn invalidate_overrides_pending_post_edit_invalidation() {
        let mut state = DebounceState::default();
        let t0 = Instant::now();

        state.invalidate_after_edit_at("teh", t0);
        state.invalidate();

        // Unconditional invalidate re-lints even when the text did not change.
        assert!(matches!(
            state.status_at("teh", 500, t0 + Duration::from_millis(16)),
            DebounceStatus::Ready
        ));
    }
}
