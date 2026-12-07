use std::fmt::Write;

use harper_core::linting::LintGroup;

/// Print the linter hierarchy of a [`LintGroup`] to standard output.
pub fn print_linter_tree(group: &LintGroup) {
    print!("{}", format_linter_tree(group));
}

/// Format the linter hierarchy of a [`LintGroup`] as a Unicode tree.
pub fn format_linter_tree(group: &LintGroup) -> String {
    let mut out = String::from("LintGroup\n");
    write_group_children(group, "", &mut out);
    out
}

fn write_group_children(group: &LintGroup, prefix: &str, out: &mut String) {
    let mut children: Vec<_> = group.iter_linters().collect();
    children.sort_by_key(|(name, _)| *name);

    let last_idx = children.len().saturating_sub(1);
    for (idx, (name, linter)) in children.into_iter().enumerate() {
        let is_last = idx == last_idx;
        let connector = if is_last { "└── " } else { "├── " };

        if let Some(child_group) = linter.as_lint_group() {
            let _ = writeln!(out, "{prefix}{connector}{name} (group)");
            let child_prefix = if is_last {
                format!("{prefix}    ")
            } else {
                format!("{prefix}│   ")
            };
            write_group_children(child_group, &child_prefix, out);
        } else {
            let _ = writeln!(out, "{prefix}{connector}{name}");
        }
    }
}

#[cfg(test)]
mod tests {
    use harper_core::{
        Document,
        linting::{InitialismLinter, Lint, LintGroup, Linter},
    };

    use super::format_linter_tree;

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
}
