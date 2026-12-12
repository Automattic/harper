#[path = "build_rust_scanner.rs"]
mod rust_scanner;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

use rust_scanner::{
    ParsedInlineMod, active_cargo_features, parse_curated_registrations_from_str,
    parse_module_file_str,
};

#[derive(Debug)]
struct StandaloneRule {
    name: String,
    relative_path: String,
}

#[derive(Debug)]
struct GroupedRule {
    public_name: String,
    children: Vec<StandaloneRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RustSourceKind {
    Direct,
    MergedLintGroup,
}

#[derive(Debug)]
struct RustModuleSpec {
    name: String,
    source_path: String,
    source_kind: RustSourceKind,
    registered_linters: Vec<String>,
    internal_linters: Vec<String>,
    submodules: Vec<RustModuleSpec>,
}

/// Convert a path to a `/`-separated path relative to `root`.
fn path_as_relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Top-level `RuleName.weir` files are public as `RuleName`.
fn rule_name_from_path(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().to_string()
}

/// Grouped child rules use their relative path as a private name.
fn rule_name_from_relative_path(path: &Path, root: &Path) -> String {
    let mut relative = path_as_relative(path, root);
    relative.truncate(relative.len() - ".weir".len());
    relative
}

/// Recursively collect child `.weir` files for a grouped rule directory.
fn collect_weir_files(dir: &Path, group_root: &Path, weir_root: &Path) -> Vec<StandaloneRule> {
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut entries = fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .collect::<Vec<_>>();

    entries.sort_by_key(|entry| entry.path());

    let mut rules = Vec::new();

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type().unwrap();

        if file_type.is_dir() {
            rules.extend(collect_weir_files(&path, group_root, weir_root));
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "weir") {
            println!("cargo:rerun-if-changed={}", path.display());

            rules.push(StandaloneRule {
                name: rule_name_from_relative_path(&path, group_root),
                relative_path: path_as_relative(&path, weir_root),
            });
        }
    }

    rules
}

/// Render a string as an escaped Rust string literal for generated source.
fn rust_string_literal(value: &str) -> String {
    format!("{value:?}")
}

fn partition_linters(
    defined: Vec<String>,
    registered_set: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>) {
    let mut registered = Vec::new();
    let mut internal = Vec::new();
    for name in defined {
        if registered_set.contains(&name) {
            registered.push(name);
        } else {
            internal.push(name);
        }
    }
    (registered, internal)
}

fn convert_inline_submod(
    inline: ParsedInlineMod,
    parent_rel_path: &str,
    registered_set: &BTreeSet<String>,
) -> RustModuleSpec {
    let (registered_linters, internal_linters) =
        partition_linters(inline.defined_linters, registered_set);
    let submodules = inline
        .submodules
        .into_iter()
        .map(|sub| convert_inline_submod(sub, parent_rel_path, registered_set))
        .collect();

    RustModuleSpec {
        name: inline.name,
        source_path: parent_rel_path.to_owned(),
        source_kind: RustSourceKind::Direct,
        registered_linters,
        internal_linters,
        submodules,
    }
}

fn scan_directory_module(
    dir: &Path,
    module_name: &str,
    manifest_dir: &Path,
    source_kind: RustSourceKind,
    registered_set: &BTreeSet<String>,
    enabled_features: &BTreeSet<String>,
) -> Option<RustModuleSpec> {
    let mod_rs = dir.join("mod.rs");
    if !mod_rs.is_file() {
        return None;
    }

    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-changed={}", mod_rs.display());

    let raw = fs::read_to_string(&mod_rs).unwrap();
    let parsed = parse_module_file_str(&raw, Some(enabled_features))
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", mod_rs.display()));

    let mut submodules = Vec::new();
    for sub in parsed.submod_decls {
        let sub_dir = dir.join(&sub);
        let sub_file = dir.join(format!("{sub}.rs"));

        if sub_dir.join("mod.rs").is_file() {
            if let Some(spec) = scan_directory_module(
                &sub_dir,
                &sub,
                manifest_dir,
                RustSourceKind::Direct,
                registered_set,
                enabled_features,
            ) {
                submodules.push(spec);
            }
        } else if sub_file.is_file() {
            println!("cargo:rerun-if-changed={}", sub_file.display());
            let sub_raw = fs::read_to_string(&sub_file).unwrap();
            let sub_parsed = parse_module_file_str(&sub_raw, Some(enabled_features))
                .unwrap_or_else(|e| panic!("failed to parse {}: {e}", sub_file.display()));

            let sub_rel_path = path_as_relative(&sub_file, manifest_dir);
            let (sub_registered, sub_internal) =
                partition_linters(sub_parsed.defined_linters, registered_set);
            let sub_inline: Vec<RustModuleSpec> = sub_parsed
                .inline_submods
                .into_iter()
                .map(|inline| convert_inline_submod(inline, &sub_rel_path, registered_set))
                .collect();

            if !sub_registered.is_empty() || !sub_internal.is_empty() || !sub_inline.is_empty() {
                submodules.push(RustModuleSpec {
                    name: sub,
                    source_path: sub_rel_path,
                    source_kind: RustSourceKind::Direct,
                    registered_linters: sub_registered,
                    internal_linters: sub_internal,
                    submodules: sub_inline,
                });
            }
        }
    }

    let mod_rel_path = path_as_relative(&mod_rs, manifest_dir);
    for inline in parsed.inline_submods {
        submodules.push(convert_inline_submod(inline, &mod_rel_path, registered_set));
    }
    submodules.sort_by(|a, b| a.name.cmp(&b.name));

    let (local_registered, local_internal) = if source_kind == RustSourceKind::Direct {
        partition_linters(parsed.defined_linters, registered_set)
    } else {
        (Vec::new(), Vec::new())
    };

    if source_kind == RustSourceKind::Direct
        && local_registered.is_empty()
        && local_internal.is_empty()
        && submodules.is_empty()
    {
        return None;
    }

    Some(RustModuleSpec {
        name: module_name.to_owned(),
        source_path: mod_rel_path,
        source_kind,
        registered_linters: local_registered,
        internal_linters: local_internal,
        submodules,
    })
}

fn collect_rust_linter_modules(manifest_dir: &Path) -> Vec<RustModuleSpec> {
    let linting_dir = manifest_dir.join("src/linting");
    let lint_group_path = linting_dir.join("lint_group/mod.rs");
    println!("cargo:rerun-if-changed={}", lint_group_path.display());

    let enabled_features = active_cargo_features();
    let lint_group_src = fs::read_to_string(&lint_group_path).unwrap();
    let registrations =
        parse_curated_registrations_from_str(&lint_group_src, Some(&enabled_features))
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", lint_group_path.display()));

    let mut all_modules: BTreeMap<String, (RustSourceKind, BTreeSet<String>)> = BTreeMap::new();
    for (mod_name, linters) in registrations.direct_modules {
        all_modules.insert(
            mod_name,
            (RustSourceKind::Direct, linters.into_iter().collect()),
        );
    }
    for mod_name in registrations.merged_modules {
        all_modules
            .entry(mod_name)
            .or_insert_with(|| (RustSourceKind::MergedLintGroup, BTreeSet::new()));
    }

    let mut specs = Vec::new();
    for (mod_name, (source_kind, registered_set)) in all_modules {
        let dir_path = linting_dir.join(&mod_name);
        let file_path = linting_dir.join(format!("{mod_name}.rs"));

        if dir_path.join("mod.rs").is_file() {
            if let Some(spec) = scan_directory_module(
                &dir_path,
                &mod_name,
                manifest_dir,
                source_kind,
                &registered_set,
                &enabled_features,
            ) {
                specs.push(spec);
            }
        } else if file_path.is_file() {
            println!("cargo:rerun-if-changed={}", file_path.display());
            let rel_path = path_as_relative(&file_path, manifest_dir);
            if source_kind == RustSourceKind::MergedLintGroup {
                specs.push(RustModuleSpec {
                    name: mod_name,
                    source_path: rel_path,
                    source_kind,
                    registered_linters: Vec::new(),
                    internal_linters: Vec::new(),
                    submodules: Vec::new(),
                });
            } else {
                let raw = fs::read_to_string(&file_path).unwrap();
                let parsed = parse_module_file_str(&raw, Some(&enabled_features))
                    .unwrap_or_else(|e| panic!("failed to parse {}: {e}", file_path.display()));
                let (registered_linters, _) =
                    partition_linters(parsed.defined_linters, &registered_set);
                let submodules = parsed
                    .inline_submods
                    .into_iter()
                    .map(|inline| convert_inline_submod(inline, &rel_path, &registered_set))
                    .collect();
                specs.push(RustModuleSpec {
                    name: mod_name,
                    source_path: rel_path,
                    source_kind,
                    registered_linters,
                    internal_linters: Vec::new(),
                    submodules,
                });
            }
        }
    }

    specs.sort_by(|a, b| a.name.cmp(&b.name));
    specs
}

fn write_rust_module_spec(out: &mut String, spec: &RustModuleSpec, indent: usize) {
    let pad = " ".repeat(indent);
    let kind_expr = match spec.source_kind {
        RustSourceKind::Direct => "RustModuleSourceKind::Direct",
        RustSourceKind::MergedLintGroup => "RustModuleSourceKind::MergedLintGroup",
    };

    out.push_str(&format!("{pad}RustModuleMetadata {{\n"));
    out.push_str(&format!(
        "{pad}    name: {},\n",
        rust_string_literal(&spec.name)
    ));
    out.push_str(&format!(
        "{pad}    source_path: {},\n",
        rust_string_literal(&spec.source_path)
    ));
    out.push_str(&format!("{pad}    source_kind: {kind_expr},\n"));

    out.push_str(&format!("{pad}    registered_linters: &["));
    for name in &spec.registered_linters {
        out.push_str(&format!("{}, ", rust_string_literal(name)));
    }
    out.push_str("],\n");

    out.push_str(&format!("{pad}    internal_linters: &["));
    for name in &spec.internal_linters {
        out.push_str(&format!("{}, ", rust_string_literal(name)));
    }
    out.push_str("],\n");

    if spec.submodules.is_empty() {
        out.push_str(&format!("{pad}    submodules: &[],\n"));
    } else {
        out.push_str(&format!("{pad}    submodules: &[\n"));
        for sub in &spec.submodules {
            write_rust_module_spec(out, sub, indent + 8);
            out.push_str(",\n");
        }
        out.push_str(&format!("{pad}    ],\n"));
    }

    out.push_str(&format!("{pad}}}"));
}

fn generate_weir_rules(manifest_dir: &Path, out_dir: &Path) -> PathBuf {
    let weir_rule_dir = manifest_dir.join("./src/linting/weir_rules");
    let dest = out_dir.join("weir_rules_generated_list.rs");

    let mut entries = fs::read_dir(&weir_rule_dir)
        .unwrap()
        .filter_map(Result::ok)
        .collect::<Vec<_>>();

    entries.sort_by_key(|entry| entry.path());

    let mut standalone_rules = Vec::new();
    let mut grouped_rules = Vec::new();

    // Watch the root for top-level `.weir` files and group directories.
    println!("cargo:rerun-if-changed={}", weir_rule_dir.display());

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type().unwrap();

        if file_type.is_dir() {
            let public_name = entry.file_name().to_string_lossy().to_string();
            let children = collect_weir_files(&path, &path, &weir_rule_dir);

            if !children.is_empty() {
                grouped_rules.push(GroupedRule {
                    public_name,
                    children,
                });
            }
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "weir") {
            println!("cargo:rerun-if-changed={}", path.display());

            standalone_rules.push(StandaloneRule {
                name: rule_name_from_path(&path),
                relative_path: path_as_relative(&path, &weir_rule_dir),
            });
        }
    }

    let mut code = String::new();

    code.push_str("generate_boilerplate! {\n");
    code.push_str("    standalone: [\n");
    for rule in standalone_rules {
        code.push_str(&format!(
            "        ({}, {}),\n",
            rust_string_literal(&rule.name),
            rust_string_literal(&rule.relative_path)
        ));
    }
    code.push_str("    ],\n");

    code.push_str("    groups: [\n");
    for group in grouped_rules {
        code.push_str(&format!(
            "        ({}, [\n",
            rust_string_literal(&group.public_name)
        ));

        for child in group.children {
            code.push_str(&format!(
                "            ({}, {}),\n",
                rust_string_literal(&child.name),
                rust_string_literal(&child.relative_path)
            ));
        }

        code.push_str("        ]),\n");
    }
    code.push_str("    ],\n");
    code.push_str("}\n");

    fs::write(&dest, code).unwrap();
    println!("cargo:rustc-env=WEIR_RULE_DIR={}", weir_rule_dir.display());
    dest
}

fn generate_rust_modules(manifest_dir: &Path, out_dir: &Path) -> PathBuf {
    let dest = out_dir.join("rust_linter_modules_generated.rs");
    let modules = collect_rust_linter_modules(manifest_dir);

    let mut code = String::from("pub const RUST_LINTER_MODULES: &[RustModuleMetadata] = &[\n");
    for spec in &modules {
        write_rust_module_spec(&mut code, spec, 4);
        code.push_str(",\n");
    }
    code.push_str("];\n");

    fs::write(&dest, code).unwrap();
    dest
}

fn main() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_dir = Path::new(&env::var("OUT_DIR").unwrap()).to_path_buf();

    let weir_dest = generate_weir_rules(manifest_dir, &out_dir);
    let rust_modules_dest = generate_rust_modules(manifest_dir, &out_dir);

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_rust_scanner.rs");
    println!("cargo:rustc-env=WEIR_RULE_LIST={}", weir_dest.display());
    println!(
        "cargo:rustc-env=RUST_LINTER_MODULES_LIST={}",
        rust_modules_dest.display()
    );
}
