use std::process::Command;

fn harper_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_harper-cli"))
}

fn direct_children<'a>(lines: &'a [&'a str], header_idx: usize) -> Vec<&'a str> {
    let header_line = lines[header_idx];
    let child_col_chars = header_line
        .find("├── ")
        .or_else(|| header_line.find("└── "))
        .map_or(0, |byte_idx| header_line[..byte_idx].chars().count() + 4);

    extract_subtree(lines, header_idx)
        .into_iter()
        .filter(|line| {
            let rest: String = line.chars().skip(child_col_chars).take(4).collect();
            rest == "├── " || rest == "└── "
        })
        .collect()
}

fn extract_subtree<'a>(lines: &'a [&'a str], header_idx: usize) -> Vec<&'a str> {
    let header = lines[header_idx];
    let Some(connector_byte) = header.find("├── ").or_else(|| header.find("└── "))
    else {
        return lines[header_idx + 1..].to_vec();
    };
    let parent_col_chars = header[..connector_byte].chars().count();
    let is_last_sibling = header[connector_byte..].starts_with("└── ");

    let mut out = Vec::new();
    for line in &lines[header_idx + 1..] {
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= parent_col_chars {
            break;
        }
        let ancestors_intact = (0..parent_col_chars)
            .step_by(4)
            .all(|col| matches!(chars[col], '│' | ' '));
        let expected = if is_last_sibling { ' ' } else { '│' };
        if !ancestors_intact || chars[parent_col_chars] != expected {
            break;
        }
        out.push(*line);
    }
    out
}

#[test]
fn linter_tree_exits_successfully_and_is_non_empty() {
    let output = harper_cli().arg("linter-tree").output().unwrap();
    assert!(
        output.status.success(),
        "linter-tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();
    assert_eq!(lines.next(), Some("LintGroup"));
    assert!(
        lines.next().is_some(),
        "tree output should include children"
    );
}

#[test]
fn linter_tree_includes_top_level_linters_and_nested_groups() {
    let output = harper_cli().arg("linter-tree").output().unwrap();
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();

    assert!(
        lines.contains(&"├── ABitOfPlural"),
        "expected top-level ABitOfPlural leaf"
    );
    assert!(
        lines.contains(&"├── SpellCheck"),
        "expected top-level SpellCheck leaf"
    );

    let ad_nauseam_idx = lines
        .iter()
        .position(|l| *l == "├── AdNauseam (group)")
        .expect("expected AdNauseam (group) in tree");
    assert_eq!(lines.get(ad_nauseam_idx + 1), Some(&"│   ├── AdNausea"));
    assert_eq!(lines.get(ad_nauseam_idx + 2), Some(&"│   └── AsNauseam"));

    let to_no_avail_idx = lines
        .iter()
        .position(|l| l.ends_with("ToNoAvail (group)"))
        .expect("expected ToNoAvail (group) in tree");
    assert!(
        lines
            .get(to_no_avail_idx + 1)
            .is_some_and(|l| l.ends_with("├── VailVale")),
        "expected VailVale under ToNoAvail"
    );
    assert!(
        lines
            .get(to_no_avail_idx + 2)
            .is_some_and(|l| l.ends_with("└── Veil")),
        "expected Veil under ToNoAvail"
    );
}

#[test]
fn linter_tree_uses_valid_connectors_and_is_sorted_and_deterministic() {
    let first = harper_cli().arg("linter-tree").output().unwrap();
    let second = harper_cli().arg("linter-tree").output().unwrap();
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(
        first.stdout, second.stdout,
        "linter-tree output must be deterministic"
    );

    let stdout = String::from_utf8_lossy(&first.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.first(), Some(&"LintGroup"));

    let mut top_level_entries = Vec::new();
    for line in &lines[1..] {
        assert!(
            line.starts_with("├── ")
                || line.starts_with("└── ")
                || line.starts_with("│   ")
                || line.starts_with("    "),
            "unexpected tree line prefix: {line}"
        );

        if let Some(rest) = line
            .strip_prefix("├── ")
            .or_else(|| line.strip_prefix("└── "))
        {
            let name = rest.strip_suffix(" (group)").unwrap_or(rest);
            top_level_entries.push((line.starts_with("└── "), name));
        }
    }

    assert!(!top_level_entries.is_empty());
    let last_idx = top_level_entries.len() - 1;
    for (idx, (is_last_connector, _)) in top_level_entries.iter().enumerate() {
        assert_eq!(*is_last_connector, idx == last_idx);
    }

    assert!(
        top_level_entries.windows(2).all(|w| w[0].1 < w[1].1),
        "top-level entries should be strictly sorted alphabetically"
    );
}

#[test]
fn linter_tree_no_color_has_no_ansi() {
    let output = harper_cli()
        .args(["--no-color", "linter-tree"])
        .output()
        .unwrap();
    assert!(output.status.success());

    let combined = [&output.stdout[..], &output.stderr[..]].concat();
    assert!(
        !combined.contains(&0x1b),
        "--no-color linter-tree output should not contain ANSI escape codes"
    );
}

#[test]
fn linter_tree_descriptions_appends_rule_descriptions() {
    let output = harper_cli()
        .args(["linter-tree", "--descriptions"])
        .output()
        .unwrap();
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.first(), Some(&"LintGroup"));

    let spell_line = lines
        .iter()
        .find(|l| l.starts_with("├── SpellCheck: "))
        .expect("expected SpellCheck with description");
    assert!(spell_line.len() > "├── SpellCheck: ".len());

    // Group headers should not repeat the generic LintGroup boilerplate.
    assert!(lines.contains(&"├── AdNauseam (group)"));
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("│   ├── AdNausea: ") && l.contains("ad nauseam"))
    );
}

#[test]
fn linter_tree_sources_exposes_bounded_nested_rust_modules_merged_groups_and_shared_weir_names() {
    let output = harper_cli()
        .args(["linter-tree", "--sources", "--descriptions"])
        .output()
        .unwrap();
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();

    assert_eq!(lines.first(), Some(&"Harper"));
    assert!(lines.contains(&"├── Rust Modules"));
    assert!(lines.contains(&"└── Weir Rules"));

    // Two-level nested Rust module bounded strictly to the noun_verb_confusion subtree.
    let nvc_idx = lines
        .iter()
        .position(|l| l.ends_with("noun_verb_confusion (rust module)"))
        .expect("expected noun_verb_confusion (rust module)");
    let nvc_subtree = extract_subtree(&lines, nvc_idx);
    assert!(
        nvc_subtree
            .iter()
            .any(|l| l.contains("NounVerbConfusion:") && !l.contains("(internal)")),
        "expected NounVerbConfusion with description inside noun_verb_confusion"
    );
    assert!(
        nvc_subtree
            .iter()
            .any(|l| l.ends_with("noun_instead_of_verb (rust module)"))
    );
    assert!(
        nvc_subtree
            .iter()
            .any(|l| l.ends_with("VerbInsteadOfNoun (internal; verb_instead_of_noun.rs)"))
    );

    let effect_affect_rel = nvc_subtree
        .iter()
        .position(|l| l.ends_with("effect_affect (rust module)"))
        .expect("expected effect_affect inside noun_verb_confusion");
    let effect_affect_subtree = extract_subtree(&nvc_subtree, effect_affect_rel);
    assert_eq!(effect_affect_subtree.len(), 3);
    assert!(
        effect_affect_subtree
            .iter()
            .any(|l| l.ends_with("AffectToEffect (internal; affect_to_effect.rs)"))
    );
    assert!(
        effect_affect_subtree
            .iter()
            .any(|l| l.ends_with("EffectAffect (internal)"))
    );
    assert!(
        effect_affect_subtree
            .iter()
            .any(|l| l.ends_with("EffectToAffect (internal; effect_to_affect.rs)"))
    );
    assert!(
        !effect_affect_subtree
            .iter()
            .any(|l| l.contains("NounVerbConfusion")),
        "NounVerbConfusion must not appear inside effect_affect"
    );

    // MergedLintGroup modules appear with resolved registered rules.
    let be_adj_idx = lines
        .iter()
        .position(|l| l.ends_with("be_adjective_confusions (rust module)"))
        .expect("expected be_adjective_confusions (rust module)");
    let be_adj_subtree = extract_subtree(&lines, be_adj_idx);
    assert!(be_adj_subtree.iter().any(|l| l.contains("BeBiased:")));

    // Shared Weir child filenames (`Plural`) keep distinct per-group descriptions.
    let incident_idx = lines
        .iter()
        .position(|l| l.ends_with("IncidentReport (weir group)"))
        .expect("expected IncidentReport (weir group)");
    let incident_plural = extract_subtree(&lines, incident_idx)
        .into_iter()
        .find(|l| l.contains("Plural (weir):"))
        .expect("expected IncidentReport/Plural description");

    let linked_list_idx = lines
        .iter()
        .position(|l| l.ends_with("LinkedList (weir group)"))
        .expect("expected LinkedList (weir group)");
    let linked_list_plural = extract_subtree(&lines, linked_list_idx)
        .into_iter()
        .find(|l| l.contains("Plural (weir):"))
        .expect("expected LinkedList/Plural description");

    assert_ne!(
        incident_plural.split_once(": ").map(|(_, d)| d),
        linked_list_plural.split_once(": ").map(|(_, d)| d),
        "shared Weir filenames in different groups must keep distinct descriptions"
    );
}

#[test]
fn linter_tree_choices_and_config_groups_expose_all_one_of_many_and_all_sixteen_groups() {
    let choices_out = harper_cli()
        .args(["linter-tree", "--choices"])
        .output()
        .unwrap();
    assert!(choices_out.status.success());
    let choices_stdout = String::from_utf8_lossy(&choices_out.stdout);
    let choices_lines: Vec<&str> = choices_stdout.lines().collect();

    assert_eq!(choices_lines.first(), Some(&"Harper"));
    assert!(choices_lines.contains(&"└── Configuration Choices"));

    let expected_choices = [
        "OxfordComma / NoOxfordComma (OneOfMany)",
        "PreferIse / PreferIze (OneOfMany)",
        "PreferPleaded / PreferPled (OneOfMany)",
        "PreferSneaked / PreferSnuck (OneOfMany)",
        "ViciousCircle / ViciousCircleOrCycle / ViciousCycle (OneOfMany)",
    ];
    for expected in expected_choices {
        assert!(
            choices_lines.iter().any(|l| l.ends_with(expected)),
            "missing OneOfMany choice {expected}"
        );
    }
    assert!(
        choices_lines
            .iter()
            .any(|l| l.ends_with("OxfordComma (Oxford Comma; default)"))
    );
    assert!(
        choices_lines
            .iter()
            .any(|l| l.ends_with("NoOxfordComma (No Oxford Comma)"))
    );

    let groups_out = harper_cli()
        .args(["linter-tree", "--config-groups"])
        .output()
        .unwrap();
    assert!(groups_out.status.success());
    let groups_stdout = String::from_utf8_lossy(&groups_out.stdout);
    let groups_lines: Vec<&str> = groups_stdout.lines().collect();
    let cfg_header_idx = groups_lines
        .iter()
        .position(|l| *l == "└── Configuration Groups")
        .expect("expected Configuration Groups section");
    let top_groups = direct_children(&groups_lines, cfg_header_idx);
    assert_eq!(
        top_groups.len(),
        16,
        "expected all 16 curated config groups"
    );
    assert!(groups_stdout.contains("(disabled)"));

    let groups_desc_out = harper_cli()
        .args(["linter-tree", "--config-groups", "--descriptions"])
        .output()
        .unwrap();
    assert!(groups_desc_out.status.success());
    let groups_desc_stdout = String::from_utf8_lossy(&groups_desc_out.stdout);
    assert!(groups_desc_stdout.contains("Proper Nouns (config group):"));
    assert!(groups_desc_stdout.contains("Punctuation and Spacing (config group):"));
    assert!(groups_desc_stdout.contains("OxfordComma / NoOxfordComma (OneOfMany)"));
}

#[test]
fn linter_tree_runtime_combined_flags_and_all_work_deterministically() {
    let default_out = harper_cli().arg("linter-tree").output().unwrap();
    let runtime_out = harper_cli()
        .args(["linter-tree", "--runtime"])
        .output()
        .unwrap();
    assert!(default_out.status.success());
    assert!(runtime_out.status.success());

    let default_lines: Vec<&str> = std::str::from_utf8(&default_out.stdout)
        .unwrap()
        .lines()
        .collect();
    let runtime_lines: Vec<&str> = std::str::from_utf8(&runtime_out.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(runtime_lines.first(), Some(&"Harper"));
    assert_eq!(runtime_lines.get(1), Some(&"└── Runtime LintGroups"));
    let runtime_body: Vec<&str> = runtime_lines[2..].iter().map(|l| &l[4..]).collect();
    assert_eq!(runtime_body, default_lines[1..]);

    let combined = harper_cli()
        .args(["linter-tree", "--sources", "--choices"])
        .output()
        .unwrap();
    assert!(combined.status.success());
    let combined_stdout = String::from_utf8_lossy(&combined.stdout);
    assert!(combined_stdout.contains("├── Rust Modules"));
    assert!(combined_stdout.contains("├── Weir Rules"));
    assert!(combined_stdout.contains("└── Configuration Choices"));
    assert!(!combined_stdout.contains("Configuration Groups"));

    let first = harper_cli()
        .args(["linter-tree", "--all"])
        .output()
        .unwrap();
    let second = harper_cli()
        .args(["linter-tree", "--all"])
        .output()
        .unwrap();
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(first.stdout, second.stdout);

    let stdout = String::from_utf8_lossy(&first.stdout);
    assert!(stdout.contains("├── Rust Modules"));
    assert!(stdout.contains("├── Weir Rules"));
    assert!(stdout.contains("├── Runtime LintGroups"));
    assert!(stdout.contains("├── Configuration Choices"));
    assert!(stdout.contains("└── Configuration Groups"));

    let help = harper_cli()
        .args(["linter-tree", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_stdout = String::from_utf8_lossy(&help.stdout);
    assert!(help_stdout.contains("--descriptions"));
    assert!(help_stdout.contains("--sources"));
    assert!(help_stdout.contains("--config-groups"));
    assert!(help_stdout.contains("--choices"));
    assert!(help_stdout.contains("--runtime"));
    assert!(help_stdout.contains("--all"));

    let invalid = harper_cli()
        .args(["linter-tree", "--not-a-valid-flag"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
}
