use std::process::Command;

fn harper_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_harper-cli"))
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
