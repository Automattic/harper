use crate::Dialect;

use super::{
    be_adjective_confusions, closed_compounds, gonna_gotta_wanna, initialisms,
    phrase_set_corrections, proper_noun_capitalization_linters,
};

pub use super::weir_rules::{
    GROUPED_RULES as WEIR_GROUPED_RULES, STANDALONE_RULES as WEIR_STANDALONE_RULES,
    WeirGroupMetadata, WeirRuleMetadata,
};

/// How a Rust linting module contributes rules to [`super::LintGroup::new_curated`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustModuleSourceKind {
    /// Rules are registered individually in `LintGroup::new_curated`.
    Direct,
    /// The module exposes a `lint_group()` merged into `LintGroup::new_curated`.
    MergedLintGroup,
}

/// Compile-time metadata describing a Rust linting module and its nested submodules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RustModuleMetadata {
    pub name: &'static str,
    pub source_path: &'static str,
    pub source_kind: RustModuleSourceKind,
    pub registered_linters: &'static [&'static str],
    pub internal_linters: &'static [&'static str],
    pub submodules: &'static [RustModuleMetadata],
}

/// Owned representation of a Rust linting module with resolved `MergedLintGroup` rule names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustModuleNode {
    pub name: String,
    pub source_path: String,
    pub source_kind: RustModuleSourceKind,
    pub registered_linters: Vec<String>,
    pub internal_linters: Vec<String>,
    pub submodules: Vec<RustModuleNode>,
}

include!(env!("RUST_LINTER_MODULES_LIST"));

fn merged_module_linters(module_name: &str, dialect: Dialect) -> Vec<String> {
    let group = match module_name {
        "be_adjective_confusions" => be_adjective_confusions::lint_group(),
        "closed_compounds" => closed_compounds::lint_group(),
        "gonna_gotta_wanna" => gonna_gotta_wanna::lint_group(dialect),
        "initialisms" => initialisms::lint_group(),
        "phrase_set_corrections" => phrase_set_corrections::lint_group(),
        "proper_noun_capitalization_linters" => proper_noun_capitalization_linters::lint_group(),
        _ => return Vec::new(),
    };

    let mut names: Vec<String> = group.iter_keys().map(str::to_owned).collect();
    names.sort();
    names
}

fn resolve_module_node(meta: &RustModuleMetadata, dialect: Dialect) -> RustModuleNode {
    let mut registered_linters: Vec<String> = meta
        .registered_linters
        .iter()
        .map(|s| (*s).to_owned())
        .collect();

    if meta.source_kind == RustModuleSourceKind::MergedLintGroup {
        registered_linters.extend(merged_module_linters(meta.name, dialect));
        registered_linters.sort();
        registered_linters.dedup();
    }

    RustModuleNode {
        name: meta.name.to_owned(),
        source_path: meta.source_path.to_owned(),
        source_kind: meta.source_kind,
        registered_linters,
        internal_linters: meta
            .internal_linters
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        submodules: meta
            .submodules
            .iter()
            .map(|sub| resolve_module_node(sub, dialect))
            .collect(),
    }
}

/// Return the Rust source module hierarchy for all linters registered in `LintGroup::new_curated`.
pub fn rust_linter_modules(dialect: Dialect) -> Vec<RustModuleNode> {
    RUST_LINTER_MODULES
        .iter()
        .map(|meta| resolve_module_node(meta, dialect))
        .collect()
}

#[cfg(test)]
#[path = "../../build_rust_scanner.rs"]
mod rust_scanner;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::rust_scanner;

    use crate::{Dialect, linting::LintGroup, spell::MutableDictionary};

    use super::{
        RustModuleNode, RustModuleSourceKind, WEIR_GROUPED_RULES, WEIR_STANDALONE_RULES,
        rust_linter_modules,
    };

    fn collect_registered_from_rust(nodes: &[RustModuleNode], out: &mut BTreeSet<String>) {
        for node in nodes {
            out.extend(node.registered_linters.iter().cloned());
            collect_registered_from_rust(&node.submodules, out);
        }
    }

    fn collect_attribution_map(nodes: &[RustModuleNode], out: &mut BTreeMap<String, String>) {
        for node in nodes {
            for reg in &node.registered_linters {
                out.insert(reg.clone(), node.source_path.clone());
            }
            collect_attribution_map(&node.submodules, out);
        }
    }

    #[test]
    fn curated_metadata_accounts_for_every_registered_rule() {
        let runtime = LintGroup::new_curated(MutableDictionary::new().into(), Dialect::American);
        let runtime_keys: BTreeSet<String> = runtime.iter_keys().map(str::to_owned).collect();

        let rust_modules = rust_linter_modules(Dialect::American);
        let mut metadata_keys = BTreeSet::new();
        collect_registered_from_rust(&rust_modules, &mut metadata_keys);
        for rule in WEIR_STANDALONE_RULES {
            metadata_keys.insert(rule.name.to_owned());
        }
        for group in WEIR_GROUPED_RULES {
            metadata_keys.insert(group.name.to_owned());
        }

        let missing: Vec<_> = runtime_keys.difference(&metadata_keys).cloned().collect();
        let extra: Vec<_> = metadata_keys.difference(&runtime_keys).cloned().collect();

        assert!(
            missing.is_empty() && extra.is_empty(),
            "curated metadata drifted from LintGroup::new_curated\nmissing: {missing:?}\nextra: {extra:?}"
        );
    }

    #[test]
    fn nested_two_level_rust_module_is_captured() {
        let modules = rust_linter_modules(Dialect::American);
        let nvc = modules
            .iter()
            .find(|m| m.name == "noun_verb_confusion")
            .expect("expected noun_verb_confusion module");
        assert_eq!(nvc.registered_linters, vec!["NounVerbConfusion"]);

        let effect_affect = nvc
            .submodules
            .iter()
            .find(|m| m.name == "effect_affect")
            .expect("expected nested effect_affect module");
        assert!(effect_affect.registered_linters.is_empty());
        assert_eq!(effect_affect.internal_linters, vec!["EffectAffect"]);
        assert_eq!(
            effect_affect
                .submodules
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            vec!["affect_to_effect", "effect_to_affect"]
        );
    }

    #[test]
    fn exact_source_module_attribution_matches_known_modules() {
        let modules = rust_linter_modules(Dialect::American);
        let mut by_rule = BTreeMap::new();
        collect_attribution_map(&modules, &mut by_rule);

        assert_eq!(
            by_rule.get("AccuseOf").map(String::as_str),
            Some("src/linting/accuse_of.rs")
        );
        assert_eq!(
            by_rule.get("Dashes").map(String::as_str),
            Some("src/linting/dashes.rs")
        );
        assert_eq!(
            by_rule.get("PreferIse").map(String::as_str),
            Some("src/linting/ise_ize.rs")
        );
        assert_eq!(
            by_rule.get("PreferIze").map(String::as_str),
            Some("src/linting/ise_ize.rs")
        );
        assert_eq!(
            by_rule.get("NoOxfordComma").map(String::as_str),
            Some("src/linting/oxford_commas/no_oxford_comma.rs")
        );
        assert_eq!(
            by_rule.get("OxfordComma").map(String::as_str),
            Some("src/linting/oxford_commas/oxford_comma.rs")
        );
        assert_eq!(
            by_rule.get("ViciousCircle").map(String::as_str),
            Some("src/linting/vicious_loop/mod.rs")
        );
        assert_eq!(
            by_rule.get("ViciousCircleOrCycle").map(String::as_str),
            Some("src/linting/vicious_loop/mod.rs")
        );
        assert_eq!(
            by_rule.get("ViciousCycle").map(String::as_str),
            Some("src/linting/vicious_loop/mod.rs")
        );
    }

    #[test]
    fn merged_lint_group_modules_resolve_expected_children() {
        let modules = rust_linter_modules(Dialect::American);
        let expected_samples = [
            ("be_adjective_confusions", "BeBiased"),
            ("closed_compounds", "Anybody"),
            ("gonna_gotta_wanna", "Gonna"),
            ("initialisms", "ByTheWay"),
            ("phrase_set_corrections", "Ado"),
            ("proper_noun_capitalization_linters", "Americas"),
        ];

        for (mod_name, sample_rule) in expected_samples {
            let module = modules
                .iter()
                .find(|m| m.name == mod_name)
                .unwrap_or_else(|| panic!("missing merged module {mod_name}"));
            assert_eq!(module.source_kind, RustModuleSourceKind::MergedLintGroup);
            assert!(
                module.registered_linters.iter().any(|r| r == sample_rule),
                "expected {sample_rule} inside {mod_name}"
            );
        }
    }

    #[test]
    fn registered_linters_are_not_duplicated_across_rust_modules() {
        fn check_unique(nodes: &[RustModuleNode], seen: &mut BTreeSet<String>) {
            for node in nodes {
                for reg in &node.registered_linters {
                    assert!(
                        seen.insert(reg.clone()),
                        "duplicate registered linter {reg} found in module {}",
                        node.name
                    );
                }
                check_unique(&node.submodules, seen);
            }
        }

        let modules = rust_linter_modules(Dialect::American);
        let mut seen = BTreeSet::new();
        check_unique(&modules, &mut seen);
    }

    #[test]
    fn weir_metadata_captures_standalone_and_grouped_rules() {
        assert!(
            WEIR_STANDALONE_RULES
                .iter()
                .any(|rule| rule.name == "ACoupleMore" && rule.relative_path == "ACoupleMore.weir")
        );
        let ad_nauseam = WEIR_GROUPED_RULES
            .iter()
            .find(|group| group.name == "AdNauseam")
            .expect("expected AdNauseam Weir group");
        assert_eq!(
            ad_nauseam
                .children
                .iter()
                .map(|c| c.name)
                .collect::<Vec<_>>(),
            vec!["AdNausea", "AsNauseam"]
        );
    }

    #[test]
    fn syn_scanner_handles_cfg_test_raw_strings_char_literals_nested_uses_and_features() {
        let mut enabled = BTreeSet::new();
        enabled.insert("active_feat".to_owned());

        let module_src = r####"
            #[cfg(test)]
            mod early_tests;

            mod real_child;

            #[cfg(feature = "disabled_feat")]
            mod skipped_child;

            #[cfg(feature = "active-feat")]
            mod active_child;

            pub fn helper_with_literals() -> &'static str {
                let _quote = '"';
                let _escaped = "\"#[cfg(test)]";
                r#"#[cfg(test)] mod fake; impl Linter for FakeLinter {}"#
            }

            mod inline_sub {
                impl ExprLinter for InlineSubLinter {}
            }

            merge_linters!(CompositeLinter => RealChild, InlineSubLinter => "desc");

            #[cfg(test)]
            mod tests {
                impl Linter for TestOnlyLinter {}
            }
        "####;

        let parsed = rust_scanner::parse_module_file_str(module_src, Some(&enabled)).unwrap();
        assert_eq!(parsed.submod_decls, vec!["real_child", "active_child"]);
        assert_eq!(parsed.defined_linters, vec!["CompositeLinter"]);
        assert_eq!(parsed.inline_submods.len(), 1);
        assert_eq!(parsed.inline_submods[0].name, "inline_sub");
        assert_eq!(
            parsed.inline_submods[0].defined_linters,
            vec!["InlineSubLinter"]
        );

        let lint_group_src = r#"
            use super::alpha::Alpha;
            use crate::{
                linting::{
                    beta::{Beta, UnusedBeta},
                    gamma::Gamma as GammaAlias,
                },
            };
            #[cfg(test)]
            use super::tests::TestHelper;

            impl LintGroup {
                pub fn new_curated() -> Self {
                    let mut out = Self::empty();
                    out.merge_from(merged_mod::lint_group());
                    insert_expr_rule!(Alpha);
                    insert_struct_rule!(Beta);
                    out.add("Gamma", GammaAlias::default());
                    #[cfg(feature = "disabled_feat")]
                    insert_expr_rule!(UnusedBeta);
                    out
                }
            }
        "#;

        let regs =
            rust_scanner::parse_curated_registrations_from_str(lint_group_src, Some(&enabled))
                .unwrap();
        assert_eq!(
            regs.direct_modules.get("alpha"),
            Some(&vec!["Alpha".to_owned()])
        );
        assert_eq!(
            regs.direct_modules.get("beta"),
            Some(&vec!["Beta".to_owned()])
        );
        assert_eq!(
            regs.direct_modules.get("gamma"),
            Some(&vec!["Gamma".to_owned()])
        );
        assert!(regs.merged_modules.contains("merged_mod"));
        assert!(!regs.direct_modules.contains_key("tests"));
    }
}
