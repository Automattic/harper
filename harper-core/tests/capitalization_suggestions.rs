use harper_core::{Dialect, Document, linting::LintGroup, spell::FstDictionary};

fn curated() -> LintGroup {
    LintGroup::new_curated(FstDictionary::curated(), Dialect::American)
}

#[test]
fn all_though_preserves_sentence_start_and_mid_sentence_case() {
    let mut group = curated();
    for (input, expected) in [
        (
            "All though I liked the book, I had to stop reading it.",
            "Although I liked the book, I had to stop reading it.",
        ),
        (
            "He kept asking all though she already declined.",
            "He kept asking although she already declined.",
        ),
    ] {
        let document = Document::new_plain_english_curated(input);
        let lints = group.organized_lints(&document);
        let lint = &lints["AllThough"][0];
        let mut output = document.get_source().to_vec();
        lint.suggestions[0].apply(lint.span, &mut output);
        assert_eq!(output.iter().collect::<String>(), expected);
    }
}

#[test]
fn removing_a_sentence_start_filler_preserves_the_initial_capital() {
    let mut group = curated();
    assert!(group.config.is_rule_enabled("FillerWords"));
    let document =
        Document::new_plain_english_curated("Um but I'll just add some context for this.");
    let lints = group.organized_lints(&document);
    let lint = &lints["FillerWords"][0];
    let mut output = document.get_source().to_vec();
    lint.suggestions[0].apply(lint.span, &mut output);
    assert_eq!(
        output.iter().collect::<String>(),
        "But I'll just add some context for this."
    );
}

#[test]
fn removing_a_filler_before_an_opening_quote_keeps_the_initial_capital() {
    let mut group = curated();
    for (open, close) in [('“', '”'), ('"', '"')] {
        let input = format!("Um {open}but it works,{close} she said.");
        let document = Document::new_plain_english_curated(&input);
        let lints = group.organized_lints(&document);
        let lint = &lints["FillerWords"][0];
        let mut output = document.get_source().to_vec();
        lint.suggestions[0].apply(lint.span, &mut output);
        assert_eq!(
            output.iter().collect::<String>(),
            format!("{open}But it works,{close} she said.")
        );
    }
}

#[test]
fn a_quoted_heading_does_not_reverse_its_title_case_fix() {
    let mut group = curated();
    group.config.set_rule_enabled("UseTitleCase", false);
    group
        .config
        .set_rule_enabled("UseTitleCaseCapitalizingNames", true);
    let input = Document::new_markdown_default_curated("# “tmux on the Server”");
    let lints = group.organized_lints(&input);
    let lint = lints
        .values()
        .flatten()
        .find(|lint| lint.message == "Try to use title case in headings.")
        .unwrap();
    let mut output = input.get_source().to_vec();
    lint.suggestions[0].apply(lint.span, &mut output);
    let output = output.iter().collect::<String>();
    assert_eq!(output, "# “Tmux on the Server”");
    let corrected = Document::new_markdown_default_curated(&output);
    let remaining: Vec<_> = group
        .organized_lints(&corrected)
        .into_values()
        .flatten()
        .collect();
    assert!(remaining.is_empty(), "{remaining:?}");
}

#[test]
fn bulk_enabled_heading_rules_produce_one_consistent_correction() {
    let mut group = curated();
    for id in ["UseTitleCase", "UseTitleCaseCapitalizingNames"] {
        group.config.set_rule_enabled(id, true);
    }
    let document = Document::new_markdown_default_curated("# tmux on the server");
    let lints = group.organized_lints(&document);
    assert!(!lints.contains_key("UseTitleCaseCapitalizingNames"));
    assert!(
        group
            .config
            .is_rule_enabled("UseTitleCaseCapitalizingNames")
    );
    let [lint] = lints["UseTitleCase"].as_slice() else {
        panic!("expected one title-case diagnostic");
    };
    let [suggestion] = lint.suggestions.as_slice() else {
        panic!("expected one title-case suggestion");
    };
    let mut output = document.get_source().to_vec();
    suggestion.apply(lint.span, &mut output);
    assert_eq!(output.iter().collect::<String>(), "# tmux on the Server");
}

#[test]
fn enabled_title_case_variant_is_the_reported_rule_id() {
    let mut group = curated();
    group.set_all_rules_to(Some(false));
    let variant = "UseTitleCaseCapitalizingNames";
    group.config.set_rule_enabled(variant, true);
    let document = Document::new_markdown_default_curated("# tmux on the Server");
    let lints = group.organized_lints(&document);
    assert!(group.iter_keys().any(|id| id == variant));
    assert!(group.all_descriptions_html().contains_key(variant));
    assert_eq!(lints[variant].len(), 1);
    assert!(!lints.contains_key("UseTitleCase"));

    group.config.set_rule_enabled(variant, false);
    assert!(group.organized_lints(&document).is_empty());
}
