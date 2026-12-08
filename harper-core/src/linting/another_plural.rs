use harper_brill::UPOS;
use hashbrown::HashSet;

use crate::{
    CharStringExt, Lint, Token, TokenStringExt,
    expr::{Expr, SequenceExpr},
    irregular_nouns::IrregularNouns,
    linting::{
        ExprLinter, LintKind, Suggestion,
        expr_linter::{Chunk, followed_by_hyphen, followed_by_word},
    },
    regular_nouns::get_singulars,
    spell::Dictionary,
};

/// Homographs like `walks` or `drinks` can be plural nouns or third-person verbs; skip when
/// what follows looks like a verb phrase, not a noun phrase.
fn plural_head_likely_verb(head: &Token, src: &[char], ctx: Option<(&[Token], &[Token])>) -> bool {
    if !head.kind.is_plural_noun() || !head.kind.is_verb_third_person_singular_present_form() {
        return false;
    }

    if followed_by_word(ctx, |next| {
        next.get_ch(src).eq_any_ignore_ascii_case_str(&[
            "about", "at", "by", "for", "from", "in", "into", "of", "on", "onto", "to", "with",
        ])
    }) {
        return false;
    }

    if followed_by_word(ctx, |next| {
        next.kind.is_adverb()
            || next.kind.is_determiner()
            || next.kind.is_upos(UPOS::ADV)
            || next.kind.is_upos(UPOS::DET)
    }) {
        return true;
    }

    followed_by_adjective_predicate_without_noun(ctx)
}

fn followed_by_adjective_predicate_without_noun(ctx: Option<(&[Token], &[Token])>) -> bool {
    let Some((_, after)) = ctx else {
        return false;
    };

    let mut tokens = after.iter().skip_while(|t| t.kind.is_whitespace());
    let Some(adj_token) = tokens.next() else {
        return false;
    };

    if !adj_token.kind.is_adjective() && !adj_token.kind.is_upos(UPOS::ADJ) {
        return false;
    }

    !tokens
        .take(4)
        .any(|token| token.kind.is_noun() || token.kind.is_upos(UPOS::NOUN))
}

pub struct AnotherPlural<D: Dictionary + 'static> {
    expr: SequenceExpr,
    dict: D,
}

impl<D: Dictionary + 'static> AnotherPlural<D> {
    pub fn new(dict: D) -> Self {
        Self {
            expr: SequenceExpr::aco("another")
                .t_ws()
                .then(|t: &Token, _s: &[char]| {
                    t.kind.is_plural_noun() && !t.kind.is_singular_noun()
                }),
            dict,
        }
    }

    fn singular_forms(&self, plural: &[char]) -> Vec<Vec<char>> {
        let mut forms = Vec::new();
        let mut seen = HashSet::new();

        let mut push_unique = |form: Vec<char>| {
            let key: String = form.iter().collect();
            if seen.insert(key) {
                forms.push(form);
            }
        };

        if let Some(singular) = IrregularNouns::curated().get_singular_for_plural_chars(plural) {
            push_unique(singular.chars().collect());
        }

        for singular in get_singulars(&self.dict, plural) {
            push_unique(singular);
        }

        forms
    }
}

impl<D: Dictionary + 'static> ExprLinter for AnotherPlural<D> {
    type Unit = Chunk;

    fn match_to_lint_with_context(
        &self,
        toks: &[Token],
        src: &[char],
        ctx: Option<(&[Token], &[Token])>,
    ) -> Option<Lint> {
        if followed_by_hyphen(ctx) {
            return None;
        }

        let plural_tok = toks.iter().rev().find(|t| t.kind.is_word())?;
        let plural = plural_tok.get_ch(src);

        if plural.eq_str("people") || plural_head_likely_verb(plural_tok, src, ctx) {
            return None;
        }

        let span = toks.span()?;
        let mut other_phrase: Vec<char> = "other ".chars().collect();
        other_phrase.extend(plural);
        let mut suggestions = vec![Suggestion::replace_with_match_case(
            other_phrase,
            span.get_content(src),
        )];

        for singular in self.singular_forms(plural) {
            let mut another_singular: Vec<char> = "another ".chars().collect();
            another_singular.extend(&singular);
            suggestions.push(Suggestion::replace_with_match_case(
                another_singular,
                span.get_content(src),
            ));
        }

        Some(Lint {
            span,
            lint_kind: LintKind::Agreement,
            suggestions,
            message: "`another` is singular, but the following noun is plural.".to_owned(),
            ..Default::default()
        })
    }

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn description(&self) -> &str {
        "Flags `another` used with a plural noun (for example, `another axes` or `another things`)."
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        linting::tests::{
            assert_good_and_bad_suggestions, assert_no_lints, assert_suggestion_result,
        },
        spell::FstDictionary,
    };

    use super::AnotherPlural;

    fn linter() -> AnotherPlural<std::sync::Arc<FstDictionary>> {
        AnotherPlural::new(FstDictionary::curated())
    }

    #[test]
    fn flags_another_axes_issue_5038() {
        assert_good_and_bad_suggestions(
            "We need another axes for the chart.",
            linter(),
            &[
                "We need other axes for the chart.",
                "We need another axis for the chart.",
            ],
            &[],
        );
    }

    #[test]
    fn suggests_another_axis_for_another_axes() {
        assert_suggestion_result("Pick another axes.", linter(), "Pick another axis.");
    }

    #[test]
    fn flags_another_axes_mid_sentence() {
        assert_good_and_bad_suggestions(
            "The presenter kept misusing another axes in the demo.",
            linter(),
            &[
                "The presenter kept misusing other axes in the demo.",
                "The presenter kept misusing another axis in the demo.",
            ],
            &[],
        );
    }

    #[test]
    fn flags_another_things_former_weir_case() {
        assert_good_and_bad_suggestions(
            "Another things to fix in the Mask editor",
            linter(),
            &[
                "Other things to fix in the Mask editor",
                "Another thing to fix in the Mask editor",
            ],
            &[],
        );
    }

    #[test]
    fn allows_another_axis() {
        assert_no_lints("We need another axis for the chart.", linter());
    }

    #[test]
    fn allows_other_axes() {
        assert_no_lints("We need other axes for the chart.", linter());
    }

    #[test]
    fn allows_another_person() {
        assert_no_lints("Invite another person to review.", linter());
    }

    #[test]
    fn flags_another_children() {
        assert_suggestion_result(
            "Another children joined the group.",
            linter(),
            "Other children joined the group.",
        );
    }

    #[test]
    fn flags_another_wolves() {
        assert_suggestion_result(
            "They saw another wolves nearby.",
            linter(),
            "They saw other wolves nearby.",
        );
    }

    #[test]
    fn allows_another_child() {
        assert_no_lints("Another child joined the group.", linter());
    }

    #[test]
    fn flags_another_databases() {
        assert_suggestion_result(
            "We migrated another databases last week.",
            linter(),
            "We migrated other databases last week.",
        );
    }

    #[test]
    fn flags_another_errors() {
        assert_suggestion_result(
            "There is another errors in the log.",
            linter(),
            "There is other errors in the log.",
        );
    }

    #[test]
    fn allows_hyphenated_plural_after_another() {
        assert_no_lints("Another state-of-the-art device arrived.", linter());
    }

    #[test]
    fn allows_plural_singular_overlap_nouns() {
        assert_no_lints("Another aircraft landed.", linter());
        assert_no_lints("Another fish escaped.", linter());
        assert_no_lints("Invite another people to join.", linter());
        assert_no_lints("Another sheep appeared on the horizon.", linter());
    }

    #[test]
    fn allows_plural_noun_third_person_verb_overlap() {
        assert_no_lints("Another walks down the street.", linter());
        assert_no_lints("Another drinks the coffee.", linter());
        assert_no_lints("Another eyes the prize.", linter());
        assert_no_lints("Another looks suspicious.", linter());
    }
}
