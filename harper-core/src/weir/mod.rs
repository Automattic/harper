//! Weir is a programming language for finding errors in natural language.
//! See our [main documentation](https://writewithharper.com/docs/weir) for more details.

mod ast;
mod error;
mod optimize;
mod parsing;

use std::collections::VecDeque;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

pub use error::Error;
use hashbrown::{HashMap, HashSet};
use is_macro::Is;
use parsing::{parse_expr_str, parse_str};
use strum_macros::{AsRefStr, EnumString};

use crate::expr::{AreaMaskExpr, Expr, ExprExt};
use crate::linting::{
    Chunk, ExprLinter, Lint, LintKind, Linter, MAX_SUGGESTION_TRANSFORMATION_DEPTH, Sentence,
    Suggestion,
};
use crate::parsers::Markdown;
use crate::spell::FstDictionary;
use crate::{Document, Lrc, ModelManager, Token, TokenStringExt};

use self::ast::{Ast, AstVariable};

pub fn weir_expr_to_expr(weir_code: &str) -> Result<Box<dyn Expr>, Error> {
    let ast = parse_expr_str(weir_code, true)?;
    ast.to_expr(&HashMap::new())
}

#[derive(Debug, Is, EnumString, AsRefStr)]
enum ReplacementStrategy {
    MatchCase,
    Exact,
    AutoregressiveReplacement,
}

/// Selects the mechanism that detects a Weir rule's matches.
#[derive(Debug, EnumString)]
enum Detector {
    Expr,
    AreaMask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString)]
enum WeirScope {
    Chunk,
    Sentence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    pub expected: String,
    pub got: String,
}

pub struct WeirLinter {
    expr: Lrc<Box<dyn Expr>>,
    description: String,
    message: String,
    strategy: ReplacementStrategy,
    replacements: Vec<String>,
    lint_kind: LintKind,
    priority: u8,
    scope: WeirScope,
    ast: Arc<Ast>,
}

struct ChunkWeirLinter(WeirLinter);

struct SentenceWeirLinter(WeirLinter);

impl WeirLinter {
    pub fn new(weir_code: &str) -> Result<WeirLinter, Error> {
        Self::with_model_manager(weir_code, Arc::new(RwLock::new(ModelManager::new())))
    }

    /// Compile a rule using the shared manager for model-based detection.
    pub fn with_model_manager(
        weir_code: &str,
        manager: Arc<RwLock<ModelManager>>,
    ) -> Result<WeirLinter, Error> {
        let ast = parse_str(weir_code, true)?;

        let main_expr_name = "main";
        let description_name = "description";
        let message_name = "message";
        let lint_kind_name = "kind";
        let replacement_name = "becomes";
        let replacement_strat_name = "strategy";
        let scope_name = "scope";

        let detector = match ast.get_variable_value("detector") {
            Some(value) => Detector::from_str(
                value
                    .as_string()
                    .ok_or(Error::ExpectedDifferentVariableType)?,
            )
            .map_err(|_| Error::InvalidDetector)?,
            None => Detector::Expr,
        };
        let expr: Lrc<Box<dyn Expr>> = match detector {
            Detector::Expr => resolve_exprs(&ast)?
                .get(main_expr_name)
                .ok_or(Error::ExpectedVariableUndefined)?
                .clone(),
            Detector::AreaMask => {
                let name = ast
                    .get_variable_value("masker")
                    .ok_or(Error::ExpectedVariableUndefined)?
                    .as_string()
                    .ok_or(Error::ExpectedDifferentVariableType)?;
                Lrc::new(Box::new(AreaMaskExpr::new(manager, name.to_owned())))
            }
        };

        let description = ast
            .get_variable_value(description_name)
            .ok_or(Error::ExpectedVariableUndefined)?
            .as_string()
            .ok_or(Error::ExpectedDifferentVariableType)?
            .to_owned();

        let message = ast
            .get_variable_value(message_name)
            .ok_or(Error::ExpectedVariableUndefined)?
            .as_string()
            .ok_or(Error::ExpectedDifferentVariableType)?
            .to_owned();

        let replacement_val = ast
            .get_variable_value(replacement_name)
            .ok_or(Error::ExpectedVariableUndefined)?;

        let replacements = match replacement_val {
            AstVariable::String(s) => vec![s.to_owned()],
            AstVariable::Array(arr) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr.iter().map(|v| {
                    v.as_string()
                        .cloned()
                        .ok_or(Error::ExpectedDifferentVariableType)
                }) {
                    let item = item?;
                    out.push(item);
                }
                out
            }
        };

        let replacement_strat_var = ast.get_variable_value(replacement_strat_name);
        let replacement_strat = if let Some(replacement_strat) = replacement_strat_var {
            let str = replacement_strat
                .as_string()
                .ok_or(Error::ExpectedDifferentVariableType)?;
            ReplacementStrategy::from_str(str)
                .ok()
                .ok_or(Error::InvalidReplacementStrategy)?
        } else {
            ReplacementStrategy::MatchCase
        };

        let lint_kind_var = ast.get_variable_value(lint_kind_name);
        let lint_kind = if let Some(lint_kind) = lint_kind_var {
            let str = lint_kind
                .as_string()
                .ok_or(Error::ExpectedDifferentVariableType)?;
            LintKind::from_string_key(str).ok_or(Error::InvalidLintKind)?
        } else {
            LintKind::Miscellaneous
        };

        let scope_var = ast.get_variable_value(scope_name);
        let scope = if let Some(scope) = scope_var {
            let str = scope
                .as_string()
                .ok_or(Error::ExpectedDifferentVariableType)?;
            WeirScope::from_str(str).ok().ok_or(Error::InvalidScope)?
        } else {
            WeirScope::Chunk
        };

        let priority = match ast.get_variable_value("priority") {
            Some(value) => value
                .as_string()
                .ok_or(Error::ExpectedDifferentVariableType)?
                .parse::<u8>()
                .map_err(|_| Error::InvalidPriority)?,
            None => 31,
        };

        let linter = WeirLinter {
            priority,
            strategy: replacement_strat,
            ast,
            expr,
            lint_kind,
            scope,
            description,
            message,
            replacements,
        };

        Ok(linter)
    }

    pub fn into_chunk_linter(self) -> Result<impl ExprLinter<Unit = Chunk>, Self> {
        if self.scope == WeirScope::Chunk {
            Ok(ChunkWeirLinter(self))
        } else {
            Err(self)
        }
    }

    pub fn into_sentence_linter(self) -> Result<impl ExprLinter<Unit = Sentence>, Self> {
        if self.scope == WeirScope::Sentence {
            Ok(SentenceWeirLinter(self))
        } else {
            Err(self)
        }
    }

    fn match_to_lint(&self, matched_tokens: &[Token], source: &[char]) -> Option<Lint> {
        let span = matched_tokens.span()?;
        let orig = span.get_content(source);

        let suggestions: Vec<Suggestion> = match self.strategy {
            ReplacementStrategy::MatchCase => self
                .replacements
                .iter()
                .map(|s| Suggestion::replace_with_match_case(s.chars().collect(), orig))
                .collect(),
            ReplacementStrategy::Exact => self
                .replacements
                .iter()
                .map(|r| Suggestion::ReplaceWith(r.chars().collect()))
                .collect(),
            ReplacementStrategy::AutoregressiveReplacement => self
                .replacements
                .iter()
                .map(|r| Suggestion::ReplaceWithAutoregressiveResult(r.to_string()))
                .collect(),
        };

        // A replacement identical to the matched text means the text is already correct.
        if suggestions
            .iter()
            .any(|s| matches!(s, Suggestion::ReplaceWith(chars) if chars == orig))
        {
            return None;
        }

        Some(Lint {
            span,
            lint_kind: self.lint_kind,
            suggestions,
            message: self.message.to_owned(),
            priority: self.priority,
        })
    }

    /// Counts the total number of tests defined.
    pub fn count_tests(&self) -> usize {
        self.ast.iter_tests().count()
    }

    /// Runs the tests defined in the source code, returning any failing results.
    pub fn run_tests(&mut self) -> Vec<TestResult> {
        fn apply_nth_suggestion(text: &str, lint: &Lint, n: usize) -> Option<String> {
            let suggestion = lint.suggestions.get(n)?;
            let mut text_chars: Vec<char> = text.chars().collect();
            suggestion.apply(lint.span, &mut text_chars);
            Some(text_chars.iter().collect())
        }

        fn transform_to_expected(
            text: &str,
            expected: &str,
            linter: &mut impl Linter,
        ) -> Option<String> {
            let mut queue: VecDeque<(String, usize)> = VecDeque::new();
            let mut seen: HashSet<String> = HashSet::new();

            queue.push_back((text.to_string(), 0));
            seen.insert(text.to_string());

            while let Some((current, depth)) = queue.pop_front() {
                if current == expected {
                    return Some(current);
                }

                if depth >= MAX_SUGGESTION_TRANSFORMATION_DEPTH {
                    continue;
                }

                let doc = Document::new_from_chars(
                    current.chars().collect::<Vec<_>>().into(),
                    &Markdown::default(),
                    &FstDictionary::curated(),
                );
                let lints = linter.lint(&doc);

                if let Some(lint) = lints.first() {
                    for i in 0..lint.suggestions.len() {
                        if let Some(next) = apply_nth_suggestion(&current, lint, i)
                            && seen.insert(next.clone())
                        {
                            queue.push_back((next, depth + 1));
                        }
                    }
                }
            }

            None
        }

        fn transform_nth_str(text: &str, linter: &mut impl Linter, n: usize) -> String {
            let mut text_chars: Vec<char> = text.chars().collect();
            let mut iter_count = 0;

            loop {
                let test = Document::new_from_chars(
                    text_chars.clone().into(),
                    &Markdown::default(),
                    &FstDictionary::curated(),
                );
                let lints = linter.lint(&test);

                if let Some(lint) = lints.first() {
                    if let Some(suggestion) = lint.suggestions.get(n) {
                        suggestion.apply(lint.span, &mut text_chars);
                    } else {
                        break;
                    }
                } else {
                    break;
                }

                iter_count += 1;
                if iter_count == MAX_SUGGESTION_TRANSFORMATION_DEPTH {
                    break;
                }
            }

            text_chars.iter().collect()
        }

        fn lint_count(text: &str, linter: &mut impl Linter) -> usize {
            let document = Document::new_from_chars(
                text.chars().collect::<Vec<_>>().into(),
                &Markdown::default(),
                &FstDictionary::curated(),
            );

            linter.lint(&document).len()
        }

        let mut results = Vec::new();
        let tests: Vec<(String, String)> = self
            .ast
            .iter_tests()
            .map(|(text, expected)| (text.to_string(), expected.to_string()))
            .collect();

        for (text, expected) in tests {
            let matched = transform_to_expected(&text, &expected, self);

            match matched {
                Some(result) => {
                    let remaining_lints = lint_count(&result, self);

                    if remaining_lints != 0 {
                        results.push(TestResult {
                            expected: expected.to_string(),
                            got: result,
                        });
                    }
                }
                None => results.push(TestResult {
                    expected: expected.to_string(),
                    got: transform_nth_str(&text, self, 0),
                }),
            }
        }

        results
    }
}

impl Linter for WeirLinter {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let source = document.get_source();
        let mut lints = Vec::new();
        let units: Box<dyn Iterator<Item = &[Token]> + '_> = match self.scope {
            WeirScope::Chunk => Box::new(document.iter_chunks()),
            WeirScope::Sentence => Box::new(document.iter_sentences()),
        };

        for unit in units {
            lints.extend(
                self.expr
                    .iter_matches(unit, source)
                    .filter_map(|match_span| {
                        self.match_to_lint(&unit[match_span.start..match_span.end], source)
                    }),
            );
        }

        lints
    }

    fn description(&self) -> &str {
        &self.description
    }
}

impl ExprLinter for ChunkWeirLinter {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.0.expr
    }

    fn match_to_lint(&self, matched_tokens: &[Token], source: &[char]) -> Option<Lint> {
        self.0.match_to_lint(matched_tokens, source)
    }

    fn description(&self) -> &str {
        &self.0.description
    }
}

impl ExprLinter for SentenceWeirLinter {
    type Unit = Sentence;

    fn expr(&self) -> &dyn Expr {
        &self.0.expr
    }

    fn match_to_lint(&self, matched_tokens: &[Token], source: &[char]) -> Option<Lint> {
        self.0.match_to_lint(matched_tokens, source)
    }

    fn description(&self) -> &str {
        &self.0.description
    }
}

fn resolve_exprs(ast: &Ast) -> Result<HashMap<String, Lrc<Box<dyn Expr>>>, Error> {
    let mut resolved_exprs = HashMap::new();

    for (name, val) in ast.iter_exprs() {
        let expr = val.to_expr(&resolved_exprs)?;
        resolved_exprs.insert(name.to_owned(), Lrc::new(expr));
    }

    Ok(resolved_exprs)
}

#[cfg(test)]
pub mod tests {
    use quickcheck_macros::quickcheck;

    use crate::Document;
    use crate::linting::{Linter, Suggestion};
    use crate::weir::Error;

    use super::{TestResult, WeirLinter};

    #[track_caller]
    pub fn assert_passes_all(linter: &mut WeirLinter) {
        assert_eq!(Vec::<TestResult>::new(), linter.run_tests());
    }

    #[test]
    fn detector_settings_validate_and_area_mask_needs_no_main() {
        let rule =
            "let message \"message\"\nlet description \"description\"\nlet becomes \"fix\"\n";
        assert!(matches!(
            WeirLinter::new(rule),
            Err(Error::ExpectedVariableUndefined)
        ));
        assert!(matches!(
            WeirLinter::new(&format!("{rule}let detector \"Unknown\"")),
            Err(Error::InvalidDetector)
        ));
        assert!(matches!(
            WeirLinter::new(&format!("{rule}let detector \"AreaMask\"")),
            Err(Error::ExpectedVariableUndefined)
        ));
        assert!(
            WeirLinter::new(&format!(
                "{rule}let detector \"AreaMask\"\nlet masker \"model\"\nlet scope \"Sentence\""
            ))
            .is_ok()
        );
        assert!(WeirLinter::new(&format!("expr main bad\n{rule}let detector \"Expr\"")).is_ok());
    }

    #[test]
    fn simple_right_click_linter() {
        let source = r#"
            expr main <([right, middle, left] $click), ( )>
            let message "Hyphenate this mouse command"
            let description "Hyphenates right-click style mouse commands."
            let kind "Punctuation"
            let becomes "-"

            test "Right click the icon." "Right-click the icon."
            test "Please right click on the link." "Please right-click on the link."
            test "They right clicked the submit button." "They right-clicked the submit button."
            test "Right clicking the item highlights it." "Right-clicking the item highlights it."
            test "Right clicks are tracked in the log." "Right-clicks are tracked in the log."
            test "He RIGHT CLICKED the file." "He RIGHT-CLICKED the file."
            test "Left click the checkbox." "Left-click the checkbox."
            test "Middle click to open in a new tab." "Middle-click to open in a new tab."

            allows "This test contains the correct version of right-click and therefore shouldn't error."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();
        assert_passes_all(&mut linter);
        assert_eq!(9, linter.count_tests());
    }

    #[test]
    fn g_suite() {
        let source = r#"
            expr main [(G [Suite, Suit]), (Google Apps for Work)]
            let message "Use the updated brand."
            let description "`G Suite` or `Google Apps for Work` is now called `Google Workspace`"
            let kind "Miscellaneous"
            let becomes "Google Workspace"
            let strategy "Exact"

            test "We migrated from G Suite last year." "We migrated from Google Workspace last year."
            test "This account is still labeled as Google Apps for Work." "This account is still labeled as Google Workspace."
            test "The pricing page mentions G Suit for legacy plans." "The pricing page mentions Google Workspace for legacy plans."
            test "New customers sign up for Google Workspace." "New customers sign up for Google Workspace."

            allows "This test contains the correct version of Google Workspace and therefore shouldn't error."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(5, linter.count_tests());
    }

    #[test]
    fn array_prefers_longest_match_over_first_match() {
        for main in [
            "[(capitalized off of), (capitalized off)]",
            "[(capitalized off), (capitalized off of)]",
        ] {
            let source = format!(
                r#"
            expr main {main}
            let message "Use the replacement."
            let description "Regression test for overlapping Weir array options."
            let kind "Miscellaneous"
            let becomes "replacement"
            let strategy "Exact"

            test "capitalized off of" "replacement"
            "#
            );

            let mut linter = WeirLinter::new(&source).unwrap();
            assert_passes_all(&mut linter);
        }
    }

    #[test]
    fn g_suite_with_refs() {
        let source = r#"
            expr a (G [Suite, Suit])
            expr b (Google Apps For Work)
            expr incorrect [@a, @b]

            expr main @incorrect
            let message "Use the updated brand."
            let description "`G Suite` or `Google Apps for Work` is now called `Google Workspace`"
            let kind "Miscellaneous"
            let becomes "Google Workspace"
            let strategy "Exact"

            test "We migrated from G Suite last year." "We migrated from Google Workspace last year."
            test "This account is still labeled as Google Apps for Work." "This account is still labeled as Google Workspace."
            test "The pricing page mentions G Suit for legacy plans." "The pricing page mentions Google Workspace for legacy plans."
            test "New customers sign up for Google Workspace." "New customers sign up for Google Workspace."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(4, linter.count_tests());
    }

    #[test]
    fn scope_defaults_to_chunk() {
        let source = r#"
            expr main one**two
            let message "Use three."
            let description "Test chunk-scoped Weir."
            let kind "Miscellaneous"
            let becomes "three"
            let strategy "Exact"

            allows "one, two."
        "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);

        let linter = WeirLinter::new(source).unwrap();
        let linter = match linter.into_sentence_linter() {
            Ok(_) => panic!("default-scoped Weir rule should not convert to sentence linter"),
            Err(linter) => linter,
        };
        assert!(linter.into_chunk_linter().is_ok());
    }

    #[test]
    fn sentence_scope_can_match_across_chunks() {
        let source = r#"
            expr main one**two
            let message "Use three."
            let description "Test sentence-scoped Weir."
            let kind "Miscellaneous"
            let becomes "three"
            let strategy "Exact"
            let scope "Sentence"

            test "one, two." "three."
        "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);

        assert!(
            WeirLinter::new(source)
                .unwrap()
                .into_sentence_linter()
                .is_ok()
        );
    }

    #[test]
    fn invalid_scope_errors() {
        let source = r#"
            expr main one
            let message ""
            let description ""
            let kind "Miscellaneous"
            let becomes ""
            let scope "Paragraph"
        "#;

        let res = WeirLinter::new(source);

        assert_eq!(res.err(), Some(Error::InvalidScope));
    }

    #[test]
    fn fails_on_unresolved_expr() {
        let source = r#"
            expr main @missing
            let message ""
            let description ""
            let kind "Miscellaneous"
            let becomes ""
            let strategy "Exact"
        "#;

        let res = WeirLinter::new(source);

        assert_eq!(
            res.err().unwrap(),
            Error::UnableToResolveExpr("missing".to_string())
        )
    }

    #[test]
    fn number_tokens() {
        let source = r#"
            expr main NUMBER
            let message ""
            let description "Match numeric tokens, not numeral words."
            let kind "Miscellaneous"
            let becomes "value"
            let strategy "Exact"

            test "0" "value"
            test "42" "value"
            test "123456" "value"
            test "3.14" "value"
            test "0.5" "value"
            test "1st" "value"
            test "2nd" "value"
            test "3rd" "value"
            test "4th" "value"
            test "There are 42 items." "There are value items."
            test "(42)" "(value)"
            test "12 34" "value value"

            allows ""
            allows " "
            allows "!"
            allows "number"
            allows "NUMBER"
            allows "one"
            allows "two"
            allows "first"
            allows "I have two apples."
        "#;

        let mut linter = WeirLinter::new(source).unwrap();
        assert_passes_all(&mut linter);
    }

    #[test]
    fn number_composes_with_other_expressions() {
        for (main, input, expected) in [
            ("NUMBER items", "42 items", "replacement"),
            ("[NUMBER, several] items", "42 items", "replacement"),
            ("[NUMBER, several] items", "several items", "replacement"),
            ("<(NUMBER items), NUMBER>", "42 items", "replacement items"),
            ("!NUMBER items", "several items", "replacement"),
            ("!NUMBER items", "42 items", "42 items"),
            ("@numeric items", "42 items", "replacement"),
            ("NUM apples", "I have two apples.", "I have replacement."),
            ("NUMBER apples", "I have two apples.", "I have two apples."),
            ("number", "NUMBER", "replacement"),
        ] {
            let source = format!(
                r#"
                expr numeric NUMBER
                expr main {main}
                let message ""
                let description "Test number expression composition."
                let kind "Miscellaneous"
                let becomes "replacement"
                let strategy "Exact"

                test "{input}" "{expected}"
                "#
            );

            let mut linter = WeirLinter::new(&source).unwrap();
            assert_passes_all(&mut linter);
        }
    }

    #[test]
    fn wildcard() {
        let source = r#"
            expr main <(NOUN * NOUN), (* NOUN), *>
            let message ""
            let description ""
            let kind "Miscellaneous"
            let becomes ""
            let strategy "Exact"

            test "I like trees and plants of all kinds" "I like trees  plants of all kinds"
            test "homework tempts teachers" "homework  teachers"
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(2, linter.count_tests());
    }

    #[test]
    fn dashes() {
        let source = r#"
            expr main --
            let message ""
            let description ""
            let kind "Miscellaneous"
            let becomes "-"
            let strategy "Exact"

            test "This--and--that" "This-and-that"

            allows "this-and-that"
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(2, linter.count_tests());
    }

    #[test]
    fn fails_on_ignore_test() {
        let source = r#"
            expr main test
            let message ""
            let description ""
            let kind "Miscellaneous"
            let becomes "-"
            let strategy "Exact"

            allows "test"
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_eq!(linter.run_tests().len(), 1)
    }

    #[test]
    fn errors_properly_with_missing_expr() {
        let source = "expr main";
        let res = WeirLinter::new(source);
        assert_eq!(res.err(), Some(Error::ExpectedVariableUndefined))
    }

    #[test]
    fn becomes_array_with_many_alternatives() {
        let source = r#"
 expr main (the fact)
 let message "Consider alternative phrasing"
 let description "Test that all 'becomes' alternatives can be reached"
 let kind "Miscellaneous"
 let becomes ["the allegation", "the idea", "the claim", "the story", "the rumor"]
 let strategy "Exact"

 test "There is truth to the fact that people like images." "There is truth to the allegation that people like images."
 test "There is truth to the fact that people like images." "There is truth to the idea that people like images."
 test "There is truth to the fact that people like images." "There is truth to the claim that people like images."
 test "There is truth to the fact that people like images." "There is truth to the story that people like images."
 test "There is truth to the fact that people like images." "There is truth to the rumor that people like images."

 allows "There is truth to the story that people like images."
 "#;

        let mut linter = WeirLinter::new(source).unwrap();
        assert_passes_all(&mut linter);
        assert_eq!(6, linter.count_tests());
    }

    fn lint_suggestions(linter: &mut WeirLinter, text: &str) -> Vec<Vec<String>> {
        let document = Document::new_markdown_default_curated(text);

        linter
            .lint(&document)
            .into_iter()
            .map(|lint| {
                lint.suggestions
                    .iter()
                    .map(|suggestion| match suggestion {
                        Suggestion::ReplaceWith(chars) => chars.iter().collect(),
                        other => panic!("unexpected suggestion: {other:?}"),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn exact_case_only_rule_allows_correct_case() {
        let source = r#"
            expr main (west egg)
            let message "Capitalize the place name."
            let description "`West Egg` is a proper noun."
            let kind "Capitalization"
            let becomes "West Egg"
            let strategy "Exact"

            test "I drove to west egg today." "I drove to West Egg today."
            test "I drove to WEST EGG today." "I drove to West Egg today."
            test "West egg is across the bay." "West Egg is across the bay."
            test "From west egg to West Egg and back to west Egg." "From West Egg to West Egg and back to West Egg."

            allows "I drove to West Egg today."
            allows "West Egg is across the bay."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(6, linter.count_tests());

        assert_eq!(
            lint_suggestions(&mut linter, "I drove to west egg today."),
            vec![vec!["West Egg".to_string()]]
        );
        assert!(lint_suggestions(&mut linter, "I drove to West Egg today.").is_empty());
    }

    #[test]
    fn exact_case_only_single_word_rule() {
        let source = r#"
            expr main ok
            let message "Write `OK` in capitals."
            let description "Normalizes the capitalization of `OK`."
            let kind "Capitalization"
            let becomes "OK"
            let strategy "Exact"

            test "That sounds ok to me." "That sounds OK to me."
            test "Ok, let's go." "OK, let's go."

            allows "That sounds OK to me."
            allows "OK, let's go."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(4, linter.count_tests());
    }

    #[test]
    fn match_case_rule_skips_unchanged_text() {
        let source = r#"
            expr main [(per se), (per say)]
            let message "Use the Latin spelling."
            let description "Corrects `per say` to `per se`."
            let kind "Spelling"
            let becomes "per se"

            test "It isn't wrong, per say." "It isn't wrong, per se."
            test "Per say, it works." "Per se, it works."

            allows "It isn't wrong, per se."
            allows "Per se, it works."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);
        assert_eq!(4, linter.count_tests());
    }

    #[test]
    fn text_matching_one_of_several_replacements_is_allowed() {
        let source = r#"
            expr main [(west egg), (east egg)]
            let message "Capitalize the place name."
            let description "The Eggs are proper nouns."
            let kind "Capitalization"
            let becomes ["West Egg", "East Egg"]
            let strategy "Exact"

            test "We sailed past west egg." "We sailed past West Egg."
            test "We sailed past west egg." "We sailed past East Egg."

            allows "We sailed past West Egg."
            allows "We sailed past East Egg."
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_passes_all(&mut linter);

        assert_eq!(
            lint_suggestions(&mut linter, "We sailed past west egg."),
            vec![vec!["West Egg".to_string(), "East Egg".to_string()]]
        );
        assert!(lint_suggestions(&mut linter, "We sailed past West Egg.").is_empty());
    }

    #[test]
    fn rule_without_replacements_still_lints() {
        let source = r#"
            expr main (west egg)
            let message "Avoid mentioning this place."
            let description "Flags a phrase without offering a replacement."
            let kind "Miscellaneous"
            let becomes []
            "#;

        let mut linter = WeirLinter::new(source).unwrap();

        assert_eq!(
            lint_suggestions(&mut linter, "I drove to West Egg today."),
            vec![Vec::<String>::new()]
        );
    }

    #[quickcheck]
    fn does_not_panic(s: String) {
        let _ = WeirLinter::new(s.as_str());
    }

    #[test]
    fn negative_lookahead_succeeds_at_boundaries_where_bang_requires_tokens() {
        let with_tilde = r#"
            expr main foo~( bar)
            let message "Replace `foo`."
            let description "Matches `foo` when not followed by ` bar`, including at boundaries."
            let kind "Miscellaneous"
            let becomes "qux"
            let strategy "Exact"

            test "foo" "qux"
            test "foo." "qux."
            test "foo baz" "qux baz"

            allows "foo bar"
        "#;

        let mut linter = WeirLinter::new(with_tilde).unwrap();
        assert_passes_all(&mut linter);

        let with_bang = r#"
            expr main foo !bar
            let message "Replace `foo`."
            let description "Consuming negation requires a following token."
            let kind "Miscellaneous"
            let becomes "qux"
            let strategy "Exact"

            allows "foo"
            allows "foo."
            allows "foo bar"
            test "foo baz" "qux"
        "#;

        let mut bang_linter = WeirLinter::new(with_bang).unwrap();
        assert_passes_all(&mut bang_linter);
    }

    #[test]
    fn negative_lookahead_does_not_consume_tokens() {
        let source = r#"
            expr main foo~bar baz
            let message "Replace phrase."
            let description "Verifies `~` leaves the cursor at the same token."
            let kind "Miscellaneous"
            let becomes "qux"
            let strategy "Exact"

            test "foo baz" "qux"
        "#;

        let mut linter = WeirLinter::new(source).unwrap();
        assert_passes_all(&mut linter);
    }
}
