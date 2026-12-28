use crate::capitalization::NameAtSentenceStart;
use crate::{
    Document, TokenStringExt, spell::Dictionary, title_case::try_make_title_case_with_names,
};

use super::{FlatConfig, Lint, LintKind, Linter, Suggestion};

pub const CAPITALIZE_NAMES: &str = "UseTitleCaseCapitalizingNames";

pub struct UseTitleCase<D: Dictionary + 'static> {
    dict: D,
    names: NameAtSentenceStart,
}

impl<D: Dictionary + 'static> UseTitleCase<D> {
    /// A name such as `npm` or `iPhone` keeps its spelling at the start of a heading.
    pub fn new(dict: D) -> Self {
        Self {
            dict,
            names: NameAtSentenceStart::AsSpelled,
        }
    }

    /// Resolve the two stored flags to one style. Prefer the default style if both flags are on.
    pub fn configure(&mut self, config: &FlatConfig) -> bool {
        let preserve = config.is_rule_enabled("UseTitleCase");
        let capitalize = config.is_rule_enabled(CAPITALIZE_NAMES);
        self.names = if preserve {
            NameAtSentenceStart::AsSpelled
        } else {
            NameAtSentenceStart::Capitalized
        };
        preserve || capitalize
    }

    #[cfg(test)]
    /// A name such as `npm` or `iPhone` takes a capital at the start of a heading.
    pub fn new_capitalizing_names(dict: D) -> Self {
        Self {
            dict,
            names: NameAtSentenceStart::Capitalized,
        }
    }
}

impl<D: Dictionary + 'static> Linter for UseTitleCase<D> {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let mut lints = Vec::new();

        for heading in document.iter_headings() {
            let Some(span) = heading.span() else {
                continue;
            };

            if let Some(title_case) = try_make_title_case_with_names(
                heading,
                document.get_source(),
                &self.dict,
                self.names,
            ) {
                lints.push(Lint {
                    span,
                    lint_kind: LintKind::Capitalization,
                    suggestions: vec![Suggestion::ReplaceWith(title_case)],
                    message: "Try to use title case in headings.".to_owned(),
                    priority: 127,
                });
            }
        }

        lints
    }

    fn description(&self) -> &str {
        "Prompts you to use title case in relevant headings."
    }
}

#[cfg(test)]
mod tests {
    use crate::linting::tests::{assert_markdown_suggestion_result, assert_no_lints};
    use crate::spell::FstDictionary;

    use super::UseTitleCase;

    #[test]
    fn keeps_a_lowercase_name_at_the_start() {
        assert_markdown_suggestion_result(
            "# tmux on the server",
            UseTitleCase::new(FstDictionary::curated()),
            "# tmux on the Server",
        );
    }

    #[test]
    fn raises_a_lowercase_name_at_the_start_when_names_take_a_capital() {
        assert_markdown_suggestion_result(
            "# tmux on the server",
            UseTitleCase::new_capitalizing_names(FstDictionary::curated()),
            "# Tmux on the Server",
        );
        assert_markdown_suggestion_result(
            "# iphone sales and the ipad",
            UseTitleCase::new_capitalizing_names(FstDictionary::curated()),
            "# IPhone Sales and the iPad",
        );
    }

    #[test]
    fn simple_correction() {
        assert_markdown_suggestion_result(
            "# This is a title",
            UseTitleCase::new(FstDictionary::curated()),
            "# This Is a Title",
        );
    }

    #[test]
    fn double_correction() {
        assert_markdown_suggestion_result(
            "# This is a title\n\n## This is a subtitle",
            UseTitleCase::new(FstDictionary::curated()),
            "# This Is a Title\n\n## This Is a Subtitle",
        );
    }

    #[test]
    fn doesnt_lowercase_this_in_github_template_title() {
        assert_no_lints(
            "# How Has This Been Tested?",
            UseTitleCase::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn shoud_uppercase_possessive_determiners() {
        assert_markdown_suggestion_result(
            "# my/our/your/his/her/its/their",
            UseTitleCase::new(FstDictionary::curated()),
            "# My/Our/Your/His/Her/Its/Their",
        );
    }

    #[test]
    fn ignores_leading_number_list_marker_in_heading() {
        assert_no_lints(
            "### 1. To Do a Thing",
            UseTitleCase::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn still_fixes_non_first_small_words_after_leading_number() {
        assert_markdown_suggestion_result(
            "### 1. To do a thing",
            UseTitleCase::new(FstDictionary::curated()),
            "### 1. To Do a Thing",
        );
    }

    #[test]
    fn preserves_camel_case_proper_nouns_in_heading() {
        assert_markdown_suggestion_result(
            "### apple launched icloud",
            UseTitleCase::new(FstDictionary::curated()),
            "### Apple Launched iCloud",
        );
    }

    #[test]
    fn does_not_capitalize_am_in_time_expression() {
        assert_no_lints(
            "# Meeting at 9:05am",
            UseTitleCase::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn does_not_capitalize_pm_in_time_expression() {
        assert_no_lints(
            "# Dinner at 7pm",
            UseTitleCase::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn does_not_capitalize_standalone_x_between_words() {
        assert_no_lints(
            "# Project 1 x Project 2",
            UseTitleCase::new(FstDictionary::curated()),
        );
    }

    #[test]
    fn capitalizes_standalone_x_when_last_word() {
        assert_no_lints("# Project X", UseTitleCase::new(FstDictionary::curated()));
    }
}
