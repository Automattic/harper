use std::ops::Range;

use harper_core::linting::{LintGroup, Linter};
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};
use harper_tex::TeX;

/// Creates a unit test checking that the linting of a document in
/// `tests_sources` produces the expected number of lints.
macro_rules! create_test {
    ($filename:ident.$ext:ident, $correct_expected:expr) => {
        paste::paste! {
            #[test]
            fn [<lints_ $filename _correctly>](){
                 let source = include_str!(
                    concat!(
                        "./test_sources/",
                        concat!(stringify!($filename), ".", stringify!($ext))
                    )
                 );

                 let dict = FstDictionary::curated();
                 let document = Document::new(&source, &TeX::default(), &dict);

                 let mut linter = LintGroup::new_curated(dict, Dialect::American);
                 let lints = linter.lint(&document);

                 dbg!(&lints);
                 assert_eq!(lints.len(), $correct_expected);

                 // Make sure that all generated tokens span real characters
                 for token in document.tokens(){
                     assert!(token.span.try_get_content(document.get_source()).is_some());
                 }
            }
        }
    };
}

create_test!(clean.tex, 0);
create_test!(simple.tex, 1);
create_test!(heading.tex, 1);
create_test!(title.tex, 1);
create_test!(city.tex, 0);
create_test!(many_tags.tex, 6);
create_test!(many_more_tags.tex, 11);
create_test!(em_dash.tex, 0);
create_test!(issue_2835.tex, 3);
create_test!(issue_3791.tex, 2);
create_test!(arxiv_2404_19737.tex, 14);
create_test!(arxiv_2105_13857.tex, 18);
create_test!(arxiv_2307_14310.tex, 15);
create_test!(arxiv_2404_19737_stray_dollar.tex, 9);

fn assert_spellchecks_ewrar(source: &str) {
    let dict = FstDictionary::curated();
    let document = Document::new(source, &TeX::default(), &dict);
    let mut linter = LintGroup::new_curated(dict, Dialect::American);
    let mut lints = linter.organized_lints(&document);
    let mut actual: Vec<_> = lints
        .remove("SpellCheck")
        .unwrap_or_default()
        .into_iter()
        .map(|lint| Range::from(lint.span))
        .collect();
    actual.sort_by_key(|span| span.start);
    let expected: Vec<_> = source
        .match_indices("ewrar")
        .map(|(byte_start, word)| {
            let start = source[..byte_start].chars().count();
            start..start + word.chars().count()
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn spellchecks_after_mbox_with_escaped_braces() {
    assert_spellchecks_ewrar(
        r"ewrar reported
ewrar reported \mbox{$\{hey\}$}
ewrar not reported",
    );
}

#[test]
fn spellchecks_after_mbox_with_escaped_braces_and_commented_opening_brace() {
    assert_spellchecks_ewrar(
        r"{ \mbox{hidden \} %{ comment
} ewrar }",
    );
}

#[test]
fn spellchecks_after_mbox_with_escaped_braces_and_commented_closing_brace() {
    assert_spellchecks_ewrar(
        r"{ \mbox{hidden \} %} comment
zqxj} ewrar }",
    );
}

#[test]
fn spellchecks_after_mbox_with_escaped_braces_and_literal_percent() {
    assert_spellchecks_ewrar(
        r"{ \mbox{hidden \} \%{ nested
} zqxj} ewrar }",
    );
}

#[test]
fn spellchecks_between_mbox_with_escaped_braces_and_inline_math() {
    assert_spellchecks_ewrar(r"— ewrar \mbox{$\{hey\}$} ewrar $x$ ewrar");
}
