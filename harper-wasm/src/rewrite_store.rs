use std::num::NonZeroUsize;

use harper_core::linting::{Lint, Suggestion};
use lru::LruCache;

/// An inference configuration and exact source text. Offsets are deliberately excluded.
type RewriteKey = (String, String);

/// Bounded deferred work owned by a linter. Completed text stays in ModelManager's
/// existing cache, so there is only one copy of each cached rewrite.
/// Failed keys are suppressed until eviction or a model configuration change.
pub struct RewriteStore {
    pending: LruCache<RewriteKey, ()>,
    failed: LruCache<RewriteKey, ()>,
}

impl RewriteStore {
    pub fn new() -> Self {
        let capacity = NonZeroUsize::new(128).unwrap();
        Self {
            pending: LruCache::new(capacity),
            failed: LruCache::new(capacity),
        }
    }

    /// Resolve cached suggestions and enqueue misses without running inference.
    /// The oldest pending key is dropped when the queue reaches its limit.
    pub fn resolve(
        &mut self,
        lint: &mut Lint,
        source: &[char],
        mut cached: impl FnMut(&str, &str) -> Option<String>,
    ) {
        if !lint
            .suggestions
            .iter()
            .any(|suggestion| matches!(suggestion, Suggestion::ReplaceWithAutoregressiveResult(_)))
        {
            return;
        }
        let text = lint.get_str(source);
        for suggestion in &mut lint.suggestions {
            let Suggestion::ReplaceWithAutoregressiveResult(config) = suggestion else {
                continue;
            };
            if let Some(rewrite) = cached(config, &text) {
                *suggestion =
                    Suggestion::ReplaceWith(rewrite.chars().skip_while(|c| *c == '\n').collect());
            } else {
                let key = (config.clone(), text.clone());
                if !self.pending.contains(&key) && !self.failed.contains(&key) {
                    self.pending.put(key, ());
                }
            }
        }
    }

    /// Run at most one synchronous inference call. The callback must cache its result.
    /// Returns whether more work remains. Failed requests are not retried immediately.
    pub fn run_one(&mut self, generate: impl FnOnce(&str, &str) -> Option<String>) -> bool {
        if let Some((key, ())) = self.pending.pop_lru()
            && generate(&key.0, &key.1).is_none()
        {
            self.failed.put(key, ());
        }
        !self.pending.is_empty()
    }

    /// Discard queued work and failures after a successful model configuration change.
    pub fn clear(&mut self) {
        self.pending.clear();
        self.failed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::RewriteStore;
    use harper_core::Span;
    use harper_core::linting::{Lint, Suggestion};

    fn lint(config: &str, start: usize, end: usize) -> Lint {
        Lint {
            span: Span::new(start, end),
            suggestions: vec![Suggestion::ReplaceWithAutoregressiveResult(
                config.to_owned(),
            )],
            ..Default::default()
        }
    }

    fn queue(store: &mut RewriteStore, config: &str, text: &str) {
        let source: Vec<_> = text.chars().collect();
        store.resolve(&mut lint(config, 0, source.len()), &source, |_, _| None);
    }

    #[test]
    fn empty_queue_does_not_generate() {
        assert!(!RewriteStore::new().run_one(|_, _| panic!("no work")));
    }

    #[test]
    fn miss_stays_pending_until_next_lint() {
        let mut store = RewriteStore::new();
        let mut original = lint("fix", 0, 3);
        let source = ['b', 'a', 'd'];
        store.resolve(&mut original, &source, |_, _| None);
        let mut result = None;
        assert!(!store.run_one(|config, text| {
            assert_eq!((config, text), ("fix", "bad"));
            result = Some("\ngood".to_owned());
            result.clone()
        }));
        assert!(matches!(
            original.suggestions[0],
            Suggestion::ReplaceWithAutoregressiveResult(_)
        ));
        let mut next = original.clone();
        store.resolve(&mut next, &source, |_, _| result.clone());
        assert_eq!(
            next.suggestions,
            vec![Suggestion::ReplaceWith("good".chars().collect())]
        );
    }

    #[test]
    fn repeated_requests_are_deduplicated() {
        let mut store = RewriteStore::new();
        queue(&mut store, "fix", "bad");
        queue(&mut store, "fix", "bad");
        assert!(!store.run_one(|_, _| Some("good".into())));
    }

    #[test]
    fn configurations_and_exact_text_have_separate_keys() {
        let mut store = RewriteStore::new();
        for (config, text) in [("a", "bad"), ("b", "bad"), ("a", "Bad")] {
            queue(&mut store, config, text);
        }
        assert!(store.run_one(|c, t| {
            assert_eq!((c, t), ("a", "bad"));
            Some("ok".into())
        }));
        assert!(store.run_one(|c, t| {
            assert_eq!((c, t), ("b", "bad"));
            Some("ok".into())
        }));
        assert!(!store.run_one(|c, t| {
            assert_eq!((c, t), ("a", "Bad"));
            Some("ok".into())
        }));
    }

    #[test]
    fn cached_text_matches_at_different_unicode_offsets() {
        let mut store = RewriteStore::new();
        let source: Vec<_> = "😀 bad".chars().collect();
        let mut lint = lint("fix", 2, 5);
        store.resolve(&mut lint, &source, |c, t| {
            assert_eq!((c, t), ("fix", "bad"));
            Some("good".into())
        });
        assert!(matches!(lint.suggestions[0], Suggestion::ReplaceWith(_)));
        assert!(!store.run_one(|_, _| panic!("cache hit")));
    }

    #[test]
    fn failures_do_not_loop_and_clear_allows_retry() {
        let mut store = RewriteStore::new();
        queue(&mut store, "missing", "bad");
        assert!(!store.run_one(|_, _| None));
        queue(&mut store, "missing", "bad");
        assert!(!store.run_one(|_, _| panic!("failed key")));
        store.clear();
        queue(&mut store, "missing", "bad");
        assert_eq!(store.pending.len(), 1);
    }

    #[test]
    fn clear_discards_pending_work() {
        let mut store = RewriteStore::new();
        queue(&mut store, "fix", "bad");
        store.clear();
        assert!(!store.run_one(|_, _| panic!("stale work")));
    }

    #[test]
    fn pending_queue_drops_oldest_work_at_capacity() {
        let mut store = RewriteStore::new();
        for index in 0..129 {
            queue(&mut store, "fix", &index.to_string());
        }
        assert_eq!(store.pending.len(), 128);
        assert!(store.run_one(|_, text| {
            assert_eq!(text, "1");
            Some("ok".into())
        }));
    }

    #[test]
    fn failed_key_storage_is_bounded() {
        let mut store = RewriteStore::new();
        for index in 0..129 {
            queue(&mut store, "fix", &index.to_string());
            assert!(!store.run_one(|_, _| None));
        }
        assert_eq!(store.failed.len(), 128);
        queue(&mut store, "fix", "0");
        assert_eq!(store.pending.len(), 1);
    }

    #[test]
    fn ordinary_suggestions_do_not_query_models() {
        let mut store = RewriteStore::new();
        let mut lint = Lint {
            suggestions: vec![Suggestion::Remove],
            ..Default::default()
        };
        store.resolve(&mut lint, &[], |_, _| panic!("ordinary suggestion"));
        assert_eq!(lint.suggestions, vec![Suggestion::Remove]);
    }
}
