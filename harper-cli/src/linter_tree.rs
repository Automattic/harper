use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use harper_core::{
    Dialect,
    linting::{
        LintGroup, Setting, StructuredConfig,
        metadata::{
            RustModuleNode, RustModuleSourceKind, WEIR_GROUPED_RULES, WEIR_STANDALONE_RULES,
            rust_linter_modules,
        },
    },
};

/// Options controlling which relationships and metadata `linter-tree` renders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinterTreeOptions {
    pub descriptions: bool,
    pub sources: bool,
    pub config_groups: bool,
    pub choices: bool,
    pub runtime: bool,
    pub all: bool,
}

impl LinterTreeOptions {
    /// Returns `true` when any extended structural view was requested.
    pub fn has_extended_views(self) -> bool {
        self.sources || self.config_groups || self.choices || self.runtime || self.all
    }
}

/// Relationship role of a node in the unified linter tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Root,
    Category,
    LintGroup,
    Linter,
    RustModule,
    WeirRule,
    WeirGroup,
    OneOfMany,
    ConfigurationGroup,
}

/// Unified tree node used to render runtime, source, and configuration relationships.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    pub label: String,
    pub kind: NodeKind,
    pub note: Option<String>,
    pub description: Option<String>,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn new(label: impl Into<String>, kind: NodeKind) -> Self {
        Self {
            label: label.into(),
            kind,
            note: None,
            description: None,
            children: Vec::new(),
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn with_description(mut self, description: Option<String>) -> Self {
        self.description = description.and_then(|d| {
            let trimmed = d.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        self
    }

    pub fn with_children(mut self, children: Vec<TreeNode>) -> Self {
        self.children = children;
        self
    }
}

/// Print the default [`LintGroup`] hierarchy to standard output.
pub fn print_linter_tree(group: &LintGroup) {
    print!("{}", format_linter_tree(group));
}

/// Format the default [`LintGroup`] hierarchy as a Unicode tree.
pub fn format_linter_tree(group: &LintGroup) -> String {
    format_linter_tree_with_descriptions(group, false)
}

/// Format a [`LintGroup`] hierarchy, optionally including linter descriptions.
pub fn format_linter_tree_with_descriptions(group: &LintGroup, descriptions: bool) -> String {
    let root = build_runtime_lint_group_tree("LintGroup", NodeKind::Root, group);
    format_tree(&root, descriptions)
}

/// Print the requested linter tree view(s) to standard output.
pub fn print_curated_linter_tree(group: &LintGroup, dialect: Dialect, options: LinterTreeOptions) {
    if !options.has_extended_views() && !options.descriptions {
        print_linter_tree(group);
    } else {
        print!("{}", format_curated_linter_tree(group, dialect, options));
    }
}

/// Format the requested linter tree view(s) as a Unicode tree.
pub fn format_curated_linter_tree(
    group: &LintGroup,
    dialect: Dialect,
    options: LinterTreeOptions,
) -> String {
    if !options.has_extended_views() {
        return format_linter_tree_with_descriptions(group, options.descriptions);
    }

    let root = build_extended_tree(group, dialect, options);
    format_tree(&root, options.descriptions)
}

/// Build the unified `Harper` tree for any combination of extended view options.
pub fn build_extended_tree(
    group: &LintGroup,
    dialect: Dialect,
    options: LinterTreeOptions,
) -> TreeNode {
    let descriptions = collect_linter_descriptions(group);
    let config = StructuredConfig::curated();
    let rust_modules = rust_linter_modules(dialect);

    let mut sections = Vec::new();

    if options.sources || options.all {
        sections.push(build_rust_modules_section(&rust_modules, &descriptions));
        sections.push(build_weir_rules_section(group));
    }

    if options.runtime || options.all {
        sections.push(build_runtime_lint_group_tree(
            "Runtime LintGroups",
            NodeKind::Category,
            group,
        ));
    }

    if options.choices || options.all {
        sections.push(build_choices_section(&config, &descriptions));
    }

    if options.config_groups || options.all {
        sections.push(build_config_groups_section(&config, &descriptions));
    }

    TreeNode::new("Harper", NodeKind::Root).with_children(sections)
}

/// Render any [`TreeNode`] hierarchy as a deterministic Unicode tree.
pub fn format_tree(root: &TreeNode, show_descriptions: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", format_node_line(root, show_descriptions));
    write_tree_children(&root.children, "", show_descriptions, &mut out);
    out
}

fn format_node_line(node: &TreeNode, show_descriptions: bool) -> String {
    let base = match node.kind {
        NodeKind::Root | NodeKind::Category => node.label.clone(),
        NodeKind::LintGroup => format!("{} (group)", node.label),
        NodeKind::RustModule => format!("{} (rust module)", node.label),
        NodeKind::WeirRule => format!("{} (weir)", node.label),
        NodeKind::WeirGroup => format!("{} (weir group)", node.label),
        NodeKind::OneOfMany => format!("{} (OneOfMany)", node.label),
        NodeKind::ConfigurationGroup => format!("{} (config group)", node.label),
        NodeKind::Linter => match &node.note {
            Some(note) => format!("{} ({note})", node.label),
            None => node.label.clone(),
        },
    };

    if show_descriptions && let Some(desc) = &node.description {
        let normalized = normalize_description(desc);
        if !normalized.is_empty() {
            return format!("{base}: {normalized}");
        }
    }

    base
}

fn normalize_description(desc: &str) -> String {
    desc.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sort_case_insensitive_key(label: &str) -> (String, &str) {
    (label.to_ascii_lowercase(), label)
}

fn write_tree_children(
    children: &[TreeNode],
    prefix: &str,
    show_descriptions: bool,
    out: &mut String,
) {
    let last_idx = children.len().saturating_sub(1);
    for (idx, child) in children.iter().enumerate() {
        let is_last = idx == last_idx;
        let connector = if is_last { "└── " } else { "├── " };
        let line = format_node_line(child, show_descriptions);
        let _ = writeln!(out, "{prefix}{connector}{line}");

        if !child.children.is_empty() {
            let child_prefix = if is_last {
                format!("{prefix}    ")
            } else {
                format!("{prefix}│   ")
            };
            write_tree_children(&child.children, &child_prefix, show_descriptions, out);
        }
    }
}

fn build_runtime_lint_group_tree(label: &str, kind: NodeKind, group: &LintGroup) -> TreeNode {
    TreeNode::new(label, kind).with_children(build_runtime_group_children(group))
}

fn build_runtime_group_children(group: &LintGroup) -> Vec<TreeNode> {
    let mut children: Vec<_> = group.iter_linters().collect();
    children.sort_by_key(|(name, _)| *name);

    children
        .into_iter()
        .map(|(name, linter)| {
            if let Some(child_group) = linter.as_lint_group() {
                TreeNode::new(name, NodeKind::LintGroup)
                    .with_children(build_runtime_group_children(child_group))
            } else {
                TreeNode::new(name, NodeKind::Linter)
                    .with_description(Some(linter.description().to_owned()))
            }
        })
        .collect()
}

fn collect_linter_descriptions(group: &LintGroup) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    collect_descriptions_into(group, &mut map);
    map
}

fn collect_descriptions_into(group: &LintGroup, map: &mut BTreeMap<String, String>) {
    for (name, linter) in group.iter_linters() {
        if let Some(child_group) = linter.as_lint_group() {
            collect_descriptions_into(child_group, map);
        } else {
            map.entry(name.to_owned())
                .or_insert_with(|| linter.description().to_owned());
        }
    }
}

/// Build the `Rust Modules` section from compile-time module metadata.
pub fn build_rust_modules_section(
    modules: &[RustModuleNode],
    descriptions: &BTreeMap<String, String>,
) -> TreeNode {
    let mut children: Vec<TreeNode> = modules
        .iter()
        .map(|module| convert_rust_module_node(module, descriptions, false))
        .collect();
    children.sort_by(|a, b| {
        sort_case_insensitive_key(&a.label).cmp(&sort_case_insensitive_key(&b.label))
    });

    TreeNode::new("Rust Modules", NodeKind::Category).with_children(children)
}

fn file_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn convert_rust_module_node(
    module: &RustModuleNode,
    descriptions: &BTreeMap<String, String>,
    is_submodule: bool,
) -> TreeNode {
    let file_name = file_basename(&module.source_path);

    // Collapse a single-file 1-to-1 leaf module into one linter node annotated with its source file.
    if module.source_kind == RustModuleSourceKind::Direct
        && module.submodules.is_empty()
        && file_name != "mod.rs"
    {
        if module.registered_linters.len() == 1 && module.internal_linters.is_empty() {
            let name = &module.registered_linters[0];
            return TreeNode::new(name, NodeKind::Linter)
                .with_note(format!("rust: {file_name}"))
                .with_description(descriptions.get(name).cloned());
        }

        if is_submodule
            && module.registered_linters.is_empty()
            && module.internal_linters.len() == 1
        {
            let name = &module.internal_linters[0];
            return TreeNode::new(name, NodeKind::Linter)
                .with_note(format!("internal; {file_name}"));
        }
    }

    let mut children = Vec::new();
    for reg in &module.registered_linters {
        children.push(
            TreeNode::new(reg, NodeKind::Linter).with_description(descriptions.get(reg).cloned()),
        );
    }
    for internal in &module.internal_linters {
        children.push(TreeNode::new(internal, NodeKind::Linter).with_note("internal"));
    }
    for sub in &module.submodules {
        children.push(convert_rust_module_node(sub, descriptions, true));
    }

    children.sort_by(|a, b| {
        sort_case_insensitive_key(&a.label).cmp(&sort_case_insensitive_key(&b.label))
    });

    TreeNode::new(&module.name, NodeKind::RustModule).with_children(children)
}

/// Build the `Weir Rules` section distinguishing standalone rules from grouped rule directories.
pub fn build_weir_rules_section(group: &LintGroup) -> TreeNode {
    let top_linters: BTreeMap<&str, &dyn harper_core::linting::Linter> =
        group.iter_linters().collect();

    let mut children = Vec::new();

    for rule in WEIR_STANDALONE_RULES {
        let desc = top_linters
            .get(rule.name)
            .map(|linter| linter.description().to_owned());
        children.push(TreeNode::new(rule.name, NodeKind::WeirRule).with_description(desc));
    }

    for weir_group in WEIR_GROUPED_RULES {
        let child_map: BTreeMap<&str, &dyn harper_core::linting::Linter> = top_linters
            .get(weir_group.name)
            .and_then(|linter| linter.as_lint_group())
            .map(|g| g.iter_linters().collect())
            .unwrap_or_default();

        let mut group_children: Vec<TreeNode> = weir_group
            .children
            .iter()
            .map(|child| {
                let desc = child_map
                    .get(child.name)
                    .map(|linter| linter.description().to_owned());
                TreeNode::new(child.name, NodeKind::WeirRule).with_description(desc)
            })
            .collect();
        group_children.sort_by(|a, b| a.label.cmp(&b.label));

        children.push(
            TreeNode::new(weir_group.name, NodeKind::WeirGroup).with_children(group_children),
        );
    }

    children.sort_by(|a, b| a.label.cmp(&b.label));

    TreeNode::new("Weir Rules", NodeKind::Category).with_children(children)
}

/// Build the `Configuration Choices` section for all `OneOfMany` settings.
pub fn build_choices_section(
    config: &StructuredConfig,
    descriptions: &BTreeMap<String, String>,
) -> TreeNode {
    let mut choices = Vec::new();
    collect_one_of_many_nodes(config, descriptions, &mut choices);
    choices.sort_by(|a, b| a.label.cmp(&b.label));

    TreeNode::new("Configuration Choices", NodeKind::Category).with_children(choices)
}

fn collect_one_of_many_nodes(
    config: &StructuredConfig,
    descriptions: &BTreeMap<String, String>,
    out: &mut Vec<TreeNode>,
) {
    for setting in &config.settings {
        match setting {
            Setting::Bool { .. } => {}
            Setting::OneOfMany {
                names,
                labels,
                choice,
            } => {
                out.push(build_one_of_many_node(names, labels, *choice, descriptions));
            }
            Setting::Group { child, .. } => {
                collect_one_of_many_nodes(child, descriptions, out);
            }
        }
    }
}

fn build_one_of_many_node(
    names: &[String],
    labels: &[String],
    choice: Option<usize>,
    descriptions: &BTreeMap<String, String>,
) -> TreeNode {
    struct OptionEntry<'a> {
        name: &'a str,
        label: Option<&'a str>,
        is_default: bool,
    }

    let mut index_by_name: BTreeMap<&str, usize> = BTreeMap::new();
    let mut entries: Vec<OptionEntry<'_>> = Vec::new();

    for (idx, name) in names.iter().enumerate() {
        let name_str = name.as_str();
        let label_str = labels
            .get(idx)
            .map(String::as_str)
            .map(str::trim)
            .filter(|lbl| !lbl.is_empty() && *lbl != name_str);
        let is_selected = choice == Some(idx);

        if let Some(&existing_pos) = index_by_name.get(name_str) {
            if is_selected {
                entries[existing_pos].is_default = true;
                if label_str.is_some() {
                    entries[existing_pos].label = label_str;
                }
            }
            continue;
        }

        index_by_name.insert(name_str, entries.len());
        entries.push(OptionEntry {
            name: name_str,
            label: label_str,
            is_default: is_selected,
        });
    }

    let mut unique_names = Vec::with_capacity(entries.len());
    let mut children = Vec::with_capacity(entries.len());
    for entry in entries {
        unique_names.push(entry.name);
        let mut child = TreeNode::new(entry.name, NodeKind::Linter)
            .with_description(descriptions.get(entry.name).cloned());

        match (entry.label, entry.is_default) {
            (Some(lbl), true) => child = child.with_note(format!("{lbl}; default")),
            (Some(lbl), false) => child = child.with_note(lbl),
            (None, true) => child = child.with_note("default"),
            (None, false) => {}
        }

        children.push(child);
    }

    let label = if unique_names.is_empty() {
        String::from("(empty)")
    } else {
        unique_names.join(" / ")
    };

    TreeNode::new(label, NodeKind::OneOfMany).with_children(children)
}

/// Build the `Configuration Groups` section from a [`StructuredConfig`].
pub fn build_config_groups_section(
    config: &StructuredConfig,
    descriptions: &BTreeMap<String, String>,
) -> TreeNode {
    let children = build_config_nodes(config, descriptions);
    TreeNode::new("Configuration Groups", NodeKind::Category).with_children(children)
}

fn build_config_nodes(
    config: &StructuredConfig,
    descriptions: &BTreeMap<String, String>,
) -> Vec<TreeNode> {
    let mut seen_bools = BTreeSet::new();
    let mut out = Vec::new();

    for setting in &config.settings {
        match setting {
            Setting::Bool { name, state } => {
                if seen_bools.insert(name.as_str()) {
                    let mut node = TreeNode::new(name, NodeKind::Linter)
                        .with_description(descriptions.get(name).cloned());
                    if !state {
                        node = node.with_note("disabled");
                    }
                    out.push(node);
                }
            }
            Setting::OneOfMany {
                names,
                labels,
                choice,
            } => {
                out.push(build_one_of_many_node(names, labels, *choice, descriptions));
            }
            Setting::Group {
                label,
                description,
                child,
            } => {
                out.push(
                    TreeNode::new(label, NodeKind::ConfigurationGroup)
                        .with_description(Some(description.clone()))
                        .with_children(build_config_nodes(child, descriptions)),
                );
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use harper_core::{
        Dialect, Document,
        linting::{
            InitialismLinter, Lint, LintGroup, Linter, Setting, StructuredConfig,
            metadata::{RustModuleNode, RustModuleSourceKind},
        },
        spell::MutableDictionary,
    };

    use super::{
        LinterTreeOptions, NodeKind, TreeNode, build_choices_section, build_config_groups_section,
        build_extended_tree, build_rust_modules_section, format_curated_linter_tree,
        format_linter_tree, format_linter_tree_with_descriptions, format_tree,
    };

    struct StubLinter;

    impl Linter for StubLinter {
        fn lint(&mut self, _document: &Document) -> Vec<Lint> {
            Vec::new()
        }

        fn description(&self) -> &str {
            "Stub linter for tree formatting tests."
        }
    }

    #[test]
    fn three_level_nested_hierarchy_renders_connectors_and_indentation() {
        let mut inner_non_last = LintGroup::empty();
        assert!(inner_non_last.add("DeepLeafA", StubLinter));
        assert!(inner_non_last.add("DeepLeafB", StubLinter));

        let mut inner_last = LintGroup::empty();
        assert!(inner_last.add("DeepLeafC", StubLinter));

        let mut middle = LintGroup::empty();
        assert!(middle.add("InnerGroupA", inner_non_last));
        assert!(middle.add("InnerGroupB", inner_last));

        let mut nested_last = LintGroup::empty();
        assert!(nested_last.add("DeepLeafD", StubLinter));

        let mut zeta = LintGroup::empty();
        assert!(zeta.add("NestedLastGroup", nested_last));

        let mut root = LintGroup::empty();
        assert!(root.add("AlphaLeaf", StubLinter));
        assert!(root.add("MiddleGroup", middle));
        assert!(root.add("ZetaGroup", zeta));

        let expected = "\
LintGroup
├── AlphaLeaf
├── MiddleGroup (group)
│   ├── InnerGroupA (group)
│   │   ├── DeepLeafA
│   │   └── DeepLeafB
│   └── InnerGroupB (group)
│       └── DeepLeafC
└── ZetaGroup (group)
    └── NestedLastGroup (group)
        └── DeepLeafD
";

        assert_eq!(format_linter_tree(&root), expected);
    }

    #[test]
    fn empty_nested_group_renders_without_children_or_panic() {
        let empty_root = LintGroup::empty();
        assert_eq!(format_linter_tree(&empty_root), "LintGroup\n");

        let mut root = LintGroup::empty();
        assert!(root.add("AlphaEmpty", LintGroup::empty()));
        assert!(root.add("MiddleLeaf", StubLinter));
        assert!(root.add("ZetaEmpty", LintGroup::empty()));

        let expected = "\
LintGroup
├── AlphaEmpty (group)
├── MiddleLeaf
└── ZetaEmpty (group)
";

        assert_eq!(format_linter_tree(&root), expected);
    }

    #[test]
    fn nested_groups_sort_children_alphabetically_at_every_level() {
        let mut beta_group = LintGroup::empty();
        assert!(beta_group.add("Zulu", StubLinter));
        assert!(beta_group.add_chunk_expr_linter("Alpha", InitialismLinter::new("a", &["alpha"])));
        assert!(beta_group.add("Mike", StubLinter));

        let mut root = LintGroup::empty();
        assert!(root.add("Zebra", StubLinter));
        assert!(root.add("BetaGroup", beta_group));
        assert!(root.add_chunk_expr_linter("Apple", InitialismLinter::new("ap", &["apple"])));

        let expected = "\
LintGroup
├── Apple
├── BetaGroup (group)
│   ├── Alpha
│   ├── Mike
│   └── Zulu
└── Zebra
";

        assert_eq!(format_linter_tree(&root), expected);
    }

    #[test]
    fn optional_descriptions_normalize_whitespace_and_omit_group_boilerplate() {
        struct MultilineDescLinter;
        impl Linter for MultilineDescLinter {
            fn lint(&mut self, _document: &Document) -> Vec<Lint> {
                Vec::new()
            }

            fn description(&self) -> &str {
                "First line\n   second line."
            }
        }

        let mut inner = LintGroup::empty();
        assert!(inner.add("ChildRule", MultilineDescLinter));

        let mut root = LintGroup::empty();
        assert!(root.add("AlphaRule", StubLinter));
        assert!(root.add("InnerGroup", inner));

        let expected = "\
LintGroup
├── AlphaRule: Stub linter for tree formatting tests.
└── InnerGroup (group)
    └── ChildRule: First line second line.
";

        assert_eq!(format_linter_tree_with_descriptions(&root, true), expected);
    }

    #[test]
    fn nested_two_level_rust_module_metadata_renders_mixed_case_order_and_internal_markers() {
        let modules = vec![
            RustModuleNode {
                name: "accuse_of".to_owned(),
                source_path: "src/linting/accuse_of.rs".to_owned(),
                source_kind: RustModuleSourceKind::Direct,
                registered_linters: vec!["AccuseOf".to_owned()],
                internal_linters: Vec::new(),
                submodules: Vec::new(),
            },
            RustModuleNode {
                name: "zebra_rule".to_owned(),
                source_path: "src/linting/zebra_rule.rs".to_owned(),
                source_kind: RustModuleSourceKind::Direct,
                registered_linters: vec!["ZebraRule".to_owned()],
                internal_linters: Vec::new(),
                submodules: Vec::new(),
            },
            RustModuleNode {
                name: "noun_verb_confusion".to_owned(),
                source_path: "src/linting/noun_verb_confusion/mod.rs".to_owned(),
                source_kind: RustModuleSourceKind::Direct,
                registered_linters: vec!["NounVerbConfusion".to_owned()],
                internal_linters: Vec::new(),
                submodules: vec![
                    RustModuleNode {
                        name: "effect_affect".to_owned(),
                        source_path: "src/linting/noun_verb_confusion/effect_affect/mod.rs"
                            .to_owned(),
                        source_kind: RustModuleSourceKind::Direct,
                        registered_linters: Vec::new(),
                        internal_linters: vec!["EffectAffect".to_owned()],
                        submodules: vec![
                            RustModuleNode {
                                name: "affect_to_effect".to_owned(),
                                source_path: "src/linting/noun_verb_confusion/effect_affect/affect_to_effect.rs".to_owned(),
                                source_kind: RustModuleSourceKind::Direct,
                                registered_linters: Vec::new(),
                                internal_linters: vec!["AffectToEffect".to_owned()],
                                submodules: Vec::new(),
                            },
                            RustModuleNode {
                                name: "effect_to_affect".to_owned(),
                                source_path: "src/linting/noun_verb_confusion/effect_affect/effect_to_affect.rs".to_owned(),
                                source_kind: RustModuleSourceKind::Direct,
                                registered_linters: Vec::new(),
                                internal_linters: vec!["EffectToAffect".to_owned()],
                                submodules: Vec::new(),
                            },
                        ],
                    },
                    RustModuleNode {
                        name: "verb_instead_of_noun".to_owned(),
                        source_path: "src/linting/noun_verb_confusion/verb_instead_of_noun.rs"
                            .to_owned(),
                        source_kind: RustModuleSourceKind::Direct,
                        registered_linters: Vec::new(),
                        internal_linters: vec!["VerbInsteadOfNoun".to_owned()],
                        submodules: Vec::new(),
                    },
                ],
            },
        ];

        let mut descriptions = BTreeMap::new();
        descriptions.insert("AccuseOf".to_owned(), "Checks accuse of.".to_owned());
        descriptions.insert(
            "NounVerbConfusion".to_owned(),
            "Handles noun/verb confusions.".to_owned(),
        );
        descriptions.insert("ZebraRule".to_owned(), "Checks zebra.".to_owned());

        let tree = build_rust_modules_section(&modules, &descriptions);
        let expected = "\
Rust Modules
├── AccuseOf (rust: accuse_of.rs): Checks accuse of.
├── noun_verb_confusion (rust module)
│   ├── effect_affect (rust module)
│   │   ├── AffectToEffect (internal; affect_to_effect.rs)
│   │   ├── EffectAffect (internal)
│   │   └── EffectToAffect (internal; effect_to_affect.rs)
│   ├── NounVerbConfusion: Handles noun/verb confusions.
│   └── VerbInsteadOfNoun (internal; verb_instead_of_noun.rs)
└── ZebraRule (rust: zebra_rule.rs): Checks zebra.
";
        assert_eq!(format_tree(&tree, true), expected);
    }

    #[test]
    fn one_of_many_handles_none_index_one_duplicates_invalid_index_and_labels() {
        let config = StructuredConfig {
            settings: vec![
                Setting::OneOfMany {
                    names: vec!["AlphaOpt".to_owned(), "BetaOpt".to_owned()],
                    labels: vec!["Alpha Label".to_owned(), "BetaOpt".to_owned()],
                    choice: None,
                },
                Setting::OneOfMany {
                    names: vec!["FirstChoice".to_owned(), "SecondChoice".to_owned()],
                    labels: vec!["First Label".to_owned(), "Second Label".to_owned()],
                    choice: Some(1),
                },
                Setting::OneOfMany {
                    names: vec![
                        "DupOpt".to_owned(),
                        "OtherOpt".to_owned(),
                        "DupOpt".to_owned(),
                    ],
                    labels: vec![
                        "First Dup".to_owned(),
                        "Other Label".to_owned(),
                        "Selected Dup".to_owned(),
                    ],
                    choice: Some(2),
                },
                Setting::OneOfMany {
                    names: vec!["OutLeft".to_owned(), "OutRight".to_owned()],
                    labels: vec!["Left Label".to_owned()],
                    choice: Some(99),
                },
            ],
        };

        let mut descriptions = BTreeMap::new();
        descriptions.insert("SecondChoice".to_owned(), "Second description.".to_owned());

        let choices_tree = build_choices_section(&config, &descriptions);
        let expected = "\
Configuration Choices
├── AlphaOpt / BetaOpt (OneOfMany)
│   ├── AlphaOpt (Alpha Label)
│   └── BetaOpt
├── DupOpt / OtherOpt (OneOfMany)
│   ├── DupOpt (Selected Dup; default)
│   └── OtherOpt (Other Label)
├── FirstChoice / SecondChoice (OneOfMany)
│   ├── FirstChoice (First Label)
│   └── SecondChoice (Second Label; default): Second description.
└── OutLeft / OutRight (OneOfMany)
    ├── OutLeft (Left Label)
    └── OutRight
";
        assert_eq!(format_tree(&choices_tree, true), expected);
    }

    #[test]
    fn configuration_groups_show_disabled_bools_nested_groups_and_preserve_order() {
        let config = StructuredConfig {
            settings: vec![
                Setting::Group {
                    label: "Empty Group".to_owned(),
                    description: "No rules here.".to_owned(),
                    child: StructuredConfig {
                        settings: Vec::new(),
                    },
                },
                Setting::Group {
                    label: "Outer Group".to_owned(),
                    description: "Outer description.".to_owned(),
                    child: StructuredConfig {
                        settings: vec![
                            Setting::Bool {
                                name: "EnabledRule".to_owned(),
                                state: true,
                            },
                            Setting::Bool {
                                name: "DisabledRule".to_owned(),
                                state: false,
                            },
                            Setting::Bool {
                                name: "DisabledRule".to_owned(),
                                state: false,
                            },
                            Setting::Group {
                                label: "Nested Group".to_owned(),
                                description: "Nested description.".to_owned(),
                                child: StructuredConfig {
                                    settings: vec![
                                        Setting::Bool {
                                            name: "InnerOff".to_owned(),
                                            state: false,
                                        },
                                        Setting::OneOfMany {
                                            names: vec![
                                                "OxfordComma".to_owned(),
                                                "NoOxfordComma".to_owned(),
                                            ],
                                            labels: vec![
                                                "Oxford Comma".to_owned(),
                                                "No Oxford Comma".to_owned(),
                                            ],
                                            choice: Some(0),
                                        },
                                    ],
                                },
                            },
                        ],
                    },
                },
            ],
        };

        let mut descriptions = BTreeMap::new();
        descriptions.insert("EnabledRule".to_owned(), "Enabled desc.".to_owned());
        descriptions.insert("DisabledRule".to_owned(), "Disabled desc.".to_owned());
        descriptions.insert("InnerOff".to_owned(), "Inner off desc.".to_owned());
        descriptions.insert(
            "OxfordComma".to_owned(),
            "Requires Oxford comma.".to_owned(),
        );
        descriptions.insert(
            "NoOxfordComma".to_owned(),
            "Disallows Oxford comma.".to_owned(),
        );

        let groups_tree = build_config_groups_section(&config, &descriptions);
        let expected_groups = "\
Configuration Groups
├── Empty Group (config group): No rules here.
└── Outer Group (config group): Outer description.
    ├── EnabledRule: Enabled desc.
    ├── DisabledRule (disabled): Disabled desc.
    └── Nested Group (config group): Nested description.
        ├── InnerOff (disabled): Inner off desc.
        └── OxfordComma / NoOxfordComma (OneOfMany)
            ├── OxfordComma (Oxford Comma; default): Requires Oxford comma.
            └── NoOxfordComma (No Oxford Comma): Disallows Oxford comma.
";
        assert_eq!(format_tree(&groups_tree, true), expected_groups);
    }

    #[test]
    fn extended_curated_tree_keeps_relationships_distinct_and_non_empty() {
        let curated = LintGroup::new_curated(MutableDictionary::new().into(), Dialect::American);
        let default_out =
            format_curated_linter_tree(&curated, Dialect::American, LinterTreeOptions::default());
        assert!(default_out.starts_with("LintGroup\n"));
        assert_eq!(default_out, format_linter_tree(&curated));

        let extended = build_extended_tree(
            &curated,
            Dialect::American,
            LinterTreeOptions {
                all: true,
                ..Default::default()
            },
        );
        assert_eq!(extended.kind, NodeKind::Root);
        assert_eq!(extended.label, "Harper");
        let section_labels: Vec<&str> =
            extended.children.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(
            section_labels,
            vec![
                "Rust Modules",
                "Weir Rules",
                "Runtime LintGroups",
                "Configuration Choices",
                "Configuration Groups",
            ]
        );
        for section in &extended.children {
            assert!(
                !section.children.is_empty(),
                "section {} should not be empty",
                section.label
            );
        }

        // Verify a rule participating in multiple relationships appears cleanly in each view.
        let rendered = format_tree(&extended, false);
        assert!(rendered.contains("oxford_commas (rust module)"));
        assert!(rendered.contains("OxfordComma / NoOxfordComma (OneOfMany)"));
        assert!(rendered.contains("Proper Nouns (config group)"));
        assert!(rendered.contains("AdNauseam (weir group)"));
    }

    #[test]
    fn format_tree_handles_empty_descriptions_without_trailing_colon() {
        let root = TreeNode::new("Root", NodeKind::Root).with_children(vec![
            TreeNode::new("BlankDesc", NodeKind::Linter).with_description(Some("   \n ".into())),
            TreeNode::new("RealDesc", NodeKind::Linter).with_description(Some("  Works.  ".into())),
        ]);

        let expected = "\
Root
├── BlankDesc
└── RealDesc: Works.
";
        assert_eq!(format_tree(&root, true), expected);
    }
}
