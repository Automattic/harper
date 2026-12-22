use harper_core::linting::Lint;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct DebounceState {
    last_observed_text: Option<String>,
    last_text_change: Option<Instant>,
    last_linted_text: Option<String>,
    last_lints: BTreeMap<String, Vec<Lint>>,
    invalidated: bool,
}

impl DebounceState {
    /// Clears cached lints and forces the next `status` call to re-lint immediately.
    pub fn invalidate(&mut self) {
        self.last_observed_text = None;
        self.last_text_change = None;
        self.last_linted_text = None;
        self.last_lints.clear();
        self.invalidated = true;
    }

    pub fn status(&mut self, text: &str, debounce_ms: u64) -> DebounceStatus {
        if debounce_ms == 0 {
            self.invalidated = false;
            return DebounceStatus::Ready;
        }

        let now = Instant::now();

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

        if now.duration_since(last_text_change) < Duration::from_millis(debounce_ms) {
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
}
