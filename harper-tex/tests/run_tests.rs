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

                 assert_eq!(lints.len(), $correct_expected, "Unexpected lints: {lints:#?}");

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
create_test!(issue_4481.tex, 1);
create_test!(real_world_grammar.tex, 2);
create_test!(issue_3791.tex, 2);
create_test!(arxiv_2404_19737.tex, 14);
create_test!(arxiv_2105_13857.tex, 18);
// Escaped dollars inside math no longer expose f_i or the currency literal to linting.
create_test!(arxiv_2307_14310.tex, 11);
create_test!(arxiv_2404_19737_stray_dollar.tex, 9);
