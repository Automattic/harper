use crate::{
    CharStringExt, Lint, Token,
    expr::{Expr, SequenceExpr},
    linting::{ExprLinter, LintKind, Suggestion, expr_linter::Chunk},
};

static ACCESS_VERBS: &[&str] = &[
    "allow",
    "allowed",
    "allowing",
    "allows",
    "denied",
    "denies",
    "deny",
    "denying",
    "gain",
    "gained",
    "gaining",
    "gains",
    "gave",
    "get",
    "gets",
    "getting",
    "give",
    "given",
    "gives",
    "giving",
    "got",
    "gotten",
    "grant",
    "granted",
    "granting",
    "grants",
    "had",
    "has",
    "have",
    "having",
    "lose",
    "loses",
    "losing",
    "lost",
    "obtain",
    "obtained",
    "obtaining",
    "obtains",
    "provide",
    "provided",
    "provides",
    "providing",
    "request",
    "requested",
    "requesting",
    "requests",
    "secure",
    "secured",
    "secures",
    "securing",
    "seek",
    "seeking",
    "seeks",
    "sought",
];

static FALSE_POSITIVE_WORDS: &[&str] = &[
    "address",
    "addresses",
    "all",
    "branch",
    "branches",
    "dawn",
    "dusk",
    "index",
    "indices",
    "least",
    "line",
    "lines",
    "midnight",
    "night",
    "noon",
    "offset",
    "offsets",
    "once",
    "port",
    "ports",
    "position",
    "positions",
    "present",
    "runtime",
    "scale",
    "site",
    "sites",
    "speed",
    "station",
    "stations",
    "store",
    "stores",
    "will",
];

static TEMPORAL_DETERMINERS: &[&str] = &[
    "a", "all", "an", "any", "each", "every", "one", "that", "the", "these", "this", "those",
];

static TEMPORAL_NOUNS: &[&str] = &[
    "moment", "moments", "point", "points", "stage", "stages", "time", "times",
];

static TEMPORAL_MODIFIERS: &[&str] = &["earlier", "last", "later", "next", "same"];

/// Corrects "get access at <resource>" to "get access to <resource>", while avoiding
/// false positives like "get access at all", "get access at least", URLs, or time expressions.
pub struct GetAccessAt {
    expr: SequenceExpr,
}

impl Default for GetAccessAt {
    fn default() -> Self {
        let access_verbs = SequenceExpr::word_set(ACCESS_VERBS);

        let optional_modifiers = SequenceExpr::default().then_determiner().t_ws();

        let optional_adjectives = SequenceExpr::default().then_one_or_more_adjectives().t_ws();

        Self {
            expr: access_verbs
                .t_ws()
                .then_optional(optional_modifiers)
                .then_optional(optional_adjectives)
                .then_word_seq(&["access", "at"]),
        }
    }
}

impl ExprLinter for GetAccessAt {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Flags `get access at` and suggests replacing `at` with `to`."
    }

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        let (_, after) = ctx?;
        let mut following = after.iter().filter(|tok| !tok.kind.is_whitespace());
        let first = following.next()?;
        let second = following.next();

        // A clock time, URL, path, or stranded "at" gives no evidence of a resource.
        if !first.kind.is_word()
            || (first.kind.is_determiner() && !second.is_some_and(|tok| tok.kind.is_word()))
        {
            return None;
        }

        // Uncommon TLDs are tokenized as words separated by a period, which ends the chunk.
        if let [Some('.'), Some(next)] = [src.get(first.span.end), src.get(first.span.end + 1)]
            && next.is_alphanumeric()
        {
            return None;
        }

        let first_chars = first.span.get_content(src);
        if first_chars.eq_any_ignore_ascii_case_str(FALSE_POSITIVE_WORDS) {
            return None;
        }

        if first_chars.eq_any_ignore_ascii_case_str(TEMPORAL_DETERMINERS)
            && let Some(second) = second
        {
            let second_chars = second.span.get_content(src);
            if second_chars.eq_any_ignore_ascii_case_str(TEMPORAL_NOUNS)
                || (second_chars.eq_any_ignore_ascii_case_str(TEMPORAL_MODIFIERS)
                    && following.clone().next().is_some_and(|tok| {
                        tok.span
                            .get_content(src)
                            .eq_any_ignore_ascii_case_str(TEMPORAL_NOUNS)
                    }))
            {
                return None;
            }

            if std::iter::once(second).chain(following).take(3).any(|tok| {
                tok.span
                    .get_content(src)
                    .eq_any_ignore_ascii_case_str(&["level", "levels"])
            }) {
                return None;
            }
        }

        let at_tok = toks.last()?;
        let at_span = at_tok.span;

        Some(Lint {
            span: at_span,
            lint_kind: LintKind::Grammar,
            suggestions: vec![Suggestion::replace_with_match_case_str(
                "to",
                at_span.get_content(src),
            )],
            message: "Did you mean `to` instead of `at` when specifying what is being accessed?"
                .to_owned(),
            priority: 45,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::GetAccessAt;
    use crate::linting::tests::{assert_lint_count, assert_suggestion_result};

    #[test]
    fn test_get_access_at_cpu() {
        assert_suggestion_result(
            "They really need to get access at some CPU time.",
            GetAccessAt::default(),
            "They really need to get access to some CPU time.",
        );
    }

    #[test]
    fn test_get_access_at_models() {
        assert_suggestion_result(
            "In order to get access at models, send a request.",
            GetAccessAt::default(),
            "In order to get access to models, send a request.",
        );
    }

    #[test]
    fn test_got_access_at_database() {
        assert_suggestion_result(
            "I got access at the server database.",
            GetAccessAt::default(),
            "I got access to the server database.",
        );
    }

    #[test]
    fn test_obtain_access_at_repository() {
        assert_suggestion_result(
            "You must obtain access at the repository before cloning it.",
            GetAccessAt::default(),
            "You must obtain access to the repository before cloning it.",
        );
    }

    // --- False Positive Tests ---

    #[test]
    fn ignore_access_at_all() {
        assert_lint_count(
            "I didn't manage to get access at all.",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_least() {
        assert_lint_count(
            "Is it possible to get access at least to the file content?",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_this_time() {
        assert_lint_count(
            "The quickest method to get access at this time is to submit a form.",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_url() {
        assert_lint_count(
            "Get access at https://example.com/login",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_bare_hostname() {
        assert_lint_count("Get access at example.com today", GetAccessAt::default(), 0);
    }

    #[test]
    fn ignore_access_at_www_hostname() {
        assert_lint_count("Get access at www.example.com", GetAccessAt::default(), 0);
    }

    #[test]
    fn ignore_access_at_hostname_with_path() {
        assert_lint_count(
            "Get access at github.com/org/repo",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_hostname_with_uncommon_tld() {
        assert_lint_count("Get access at example.ai", GetAccessAt::default(), 0);
    }

    #[test]
    fn ignore_access_at_subdomain_with_uncommon_tld() {
        assert_lint_count("Get access at docs.example.dev", GetAccessAt::default(), 0);
    }

    #[test]
    fn flags_access_at_word_ending_a_sentence() {
        assert_lint_count(
            "You get access at docs. Then log in.",
            GetAccessAt::default(),
            1,
        );
    }

    #[test]
    fn test_get_access_at_the_original_request() {
        assert_suggestion_result(
            "To get access at the original request within the hooks, use http middleware.",
            GetAccessAt::default(),
            "To get access to the original request within the hooks, use http middleware.",
        );
    }

    #[test]
    fn test_get_access_at_host_system() {
        assert_suggestion_result(
            "Succeeded to get access at host system with login command.",
            GetAccessAt::default(),
            "Succeeded to get access to host system with login command.",
        );
    }

    #[test]
    fn test_gain_access_at() {
        assert_suggestion_result(
            "The attacker managed to gain access at the database.",
            GetAccessAt::default(),
            "The attacker managed to gain access to the database.",
        );
    }

    #[test]
    fn test_have_access_at() {
        assert_suggestion_result(
            "Users have access at the internal network.",
            GetAccessAt::default(),
            "Users have access to the internal network.",
        );
    }

    #[test]
    fn test_with_adjective() {
        assert_suggestion_result(
            "They need to get full access at the database.",
            GetAccessAt::default(),
            "They need to get full access to the database.",
        );
    }

    #[test]
    fn ignores_modified_temporal_adverbials() {
        for text in [
            "We can get free access at the same time.",
            "They can get open access at a later stage.",
            "You can gain limited access at the next stage.",
        ] {
            assert_lint_count(text, GetAccessAt::default(), 0);
        }
    }

    #[test]
    fn ambiguous_adjectives_still_allow_resource_corrections() {
        for (text, corrected) in [
            (
                "We can get free access at the repository.",
                "We can get free access to the repository.",
            ),
            (
                "They can get open access at the database.",
                "They can get open access to the database.",
            ),
            (
                "You can gain limited access at the system.",
                "You can gain limited access to the system.",
            ),
        ] {
            assert_suggestion_result(text, GetAccessAt::default(), corrected);
        }
    }

    #[test]
    fn test_with_possessive_determiner() {
        assert_suggestion_result(
            "They need to get their access at the database.",
            GetAccessAt::default(),
            "They need to get their access to the database.",
        );
    }

    #[test]
    fn test_with_quantifier() {
        assert_suggestion_result(
            "They need to get some access at the database.",
            GetAccessAt::default(),
            "They need to get some access to the database.",
        );
    }

    #[test]
    fn test_ignore_get_access_at_the_level() {
        assert_lint_count(
            "Getting access at the disk level would not normally be called a mount.",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_device_path_level() {
        assert_lint_count(
            "Getting access at the /dev/disk2 level would not normally be called a mount.",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_clock_time() {
        assert_lint_count(
            "Visitors gain access at 9:30 AM.",
            GetAccessAt::default(),
            0,
        );
    }

    #[test]
    fn ignore_access_at_stranded_preposition() {
        assert_lint_count(
            "Which library can I get access at?",
            GetAccessAt::default(),
            0,
        );
    }
}
