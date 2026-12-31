use std::collections::{BTreeMap, BTreeSet};

use syn::{
    Attribute, Expr, ExprCall, ExprMacro, ExprMethodCall, ExprPath, File, ImplItem, Item, ItemImpl,
    ItemMacro, ItemMod, ItemUse, Lit, Meta, Stmt, StmtMacro, Token, Type, UseTree,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    visit::{self, Visit},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratedRegistrations {
    pub direct_modules: BTreeMap<String, Vec<String>>,
    pub merged_modules: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInlineMod {
    pub name: String,
    pub defined_linters: Vec<String>,
    pub submodules: Vec<ParsedInlineMod>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedModuleFile {
    pub submod_decls: Vec<String>,
    pub inline_submods: Vec<ParsedInlineMod>,
    pub defined_linters: Vec<String>,
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub fn is_pascal_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase()) && chars.all(is_ident_char)
}

pub fn is_snake_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn normalize_feature_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('-', "_")
}

/// Evaluate a `#[cfg(...)]` predicate against `test` exclusion and active Cargo features.
fn eval_cfg_meta(meta: &Meta, enabled_features: Option<&BTreeSet<String>>) -> bool {
    match meta {
        Meta::Path(path) => !path.is_ident("test"),
        Meta::NameValue(nv) => {
            if nv.path.is_ident("feature")
                && let Expr::Lit(expr_lit) = &nv.value
                && let Lit::Str(lit_str) = &expr_lit.lit
                && let Some(features) = enabled_features
            {
                return features.contains(&normalize_feature_name(&lit_str.value()));
            }
            true
        }
        Meta::List(list) => {
            if list.path.is_ident("not") {
                if let Ok(inner) = syn::parse2::<Meta>(list.tokens.clone()) {
                    return !eval_cfg_meta(&inner, enabled_features);
                }
                return true;
            }
            if list.path.is_ident("all") {
                if let Ok(args) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                {
                    return args
                        .iter()
                        .all(|item| eval_cfg_meta(item, enabled_features));
                }
                return true;
            }
            if list.path.is_ident("any") {
                if let Ok(args) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                {
                    return args
                        .iter()
                        .any(|item| eval_cfg_meta(item, enabled_features));
                }
                return true;
            }
            true
        }
    }
}

/// Return `true` if any `#[cfg(...)]` attribute on the item excludes it from non-test compilation.
pub fn is_excluded_by_cfg(
    attrs: &[Attribute],
    enabled_features: Option<&BTreeSet<String>>,
) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("cfg") {
            continue;
        }
        if let Meta::List(list) = &attr.meta
            && let Ok(inner) = syn::parse2::<Meta>(list.tokens.clone())
            && !eval_cfg_meta(&inner, enabled_features)
        {
            return true;
        }
    }
    false
}

/// Collect `(full_segments, local_alias)` entries from a `syn::UseTree`.
fn flatten_use_tree(prefix: &[String], tree: &UseTree, out: &mut Vec<(Vec<String>, String)>) {
    match tree {
        UseTree::Path(path) => {
            let mut next = prefix.to_vec();
            next.push(path.ident.to_string());
            flatten_use_tree(&next, &path.tree, out);
        }
        UseTree::Name(name) => {
            let ident = name.ident.to_string();
            let mut full = prefix.to_vec();
            full.push(ident.clone());
            out.push((full, ident));
        }
        UseTree::Rename(rename) => {
            let mut full = prefix.to_vec();
            full.push(rename.ident.to_string());
            out.push((full, rename.rename.to_string()));
        }
        UseTree::Group(group) => {
            for item in &group.items {
                flatten_use_tree(prefix, item, out);
            }
        }
        UseTree::Glob(_) => {}
    }
}

struct NewCuratedVisitor<'a> {
    enabled_features: Option<&'a BTreeSet<String>>,
    registered_local_idents: BTreeSet<String>,
    merged_modules: BTreeSet<String>,
}

impl NewCuratedVisitor<'_> {
    fn record_macro(&mut self, mac: &syn::Macro) {
        let Some(macro_name) = mac.path.segments.last().map(|s| s.ident.to_string()) else {
            return;
        };
        if matches!(
            macro_name.as_str(),
            "insert_struct_rule"
                | "insert_expr_rule"
                | "insert_struct_rule_with_dict"
                | "insert_expr_rule_with_dict"
                | "insert_struct_rule_with_dialect"
                | "insert_expr_rule_with_dialect"
        ) && let Ok(ident) = syn::parse2::<syn::Ident>(mac.tokens.clone())
        {
            let name = ident.to_string();
            if is_pascal_ident(&name) {
                self.registered_local_idents.insert(name);
            }
        }
    }
}

struct TypeIdentCollector<'a> {
    out: &'a mut BTreeSet<String>,
}

impl<'ast> Visit<'ast> for TypeIdentCollector<'_> {
    fn visit_expr_path(&mut self, node: &'ast ExprPath) {
        for seg in &node.path.segments {
            let name = seg.ident.to_string();
            if is_pascal_ident(&name) {
                self.out.insert(name);
            }
        }
        visit::visit_expr_path(self, node);
    }
}

impl<'ast> Visit<'ast> for NewCuratedVisitor<'_> {
    fn visit_stmt(&mut self, node: &'ast Stmt) {
        match node {
            Stmt::Local(local) if is_excluded_by_cfg(&local.attrs, self.enabled_features) => {
                return;
            }
            Stmt::Macro(StmtMacro { attrs, mac, .. }) => {
                if is_excluded_by_cfg(attrs, self.enabled_features) {
                    return;
                }
                self.record_macro(mac);
            }
            _ => {}
        }
        visit::visit_stmt(self, node);
    }

    fn visit_expr(&mut self, node: &'ast Expr) {
        match node {
            Expr::Macro(ExprMacro { attrs, mac }) => {
                if is_excluded_by_cfg(attrs, self.enabled_features) {
                    return;
                }
                self.record_macro(mac);
            }
            Expr::Block(block) if is_excluded_by_cfg(&block.attrs, self.enabled_features) => {
                return;
            }
            Expr::If(expr_if) if is_excluded_by_cfg(&expr_if.attrs, self.enabled_features) => {
                return;
            }
            _ => {}
        }
        visit::visit_expr(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if is_excluded_by_cfg(&node.attrs, self.enabled_features) {
            return;
        }
        let method_name = node.method.to_string();
        if method_name == "merge_from"
            && let Some(Expr::Call(ExprCall { func, .. })) = node.args.first()
            && let Expr::Path(ExprPath { path, .. }) = func.as_ref()
        {
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            if segs.len() >= 2
                && segs[segs.len() - 1] == "lint_group"
                && is_snake_ident(&segs[segs.len() - 2])
                && segs[segs.len() - 2] != "weir_rules"
            {
                self.merged_modules.insert(segs[segs.len() - 2].clone());
            }
        } else if matches!(
            method_name.as_str(),
            "add" | "add_chunk_expr_linter" | "add_sentence_expr_linter"
        ) {
            let mut collector = TypeIdentCollector {
                out: &mut self.registered_local_idents,
            };
            for arg in &node.args {
                collector.visit_expr(arg);
            }
        }
        visit::visit_expr_method_call(self, node);
    }
}

/// Parse `lint_group/mod.rs` using `syn` to find direct linter modules and merged `lint_group()` modules.
pub fn parse_curated_registrations_from_str(
    source: &str,
    enabled_features: Option<&BTreeSet<String>>,
) -> Result<CuratedRegistrations, syn::Error> {
    let file: File = syn::parse_file(source)?;

    // Map `local_ident -> (module_name, original_ident)` from non-test `use` statements.
    let mut imports: BTreeMap<String, (String, String)> = BTreeMap::new();
    for item in &file.items {
        if let Item::Use(ItemUse { attrs, tree, .. }) = item {
            if is_excluded_by_cfg(attrs, enabled_features) {
                continue;
            }
            let mut flattened = Vec::new();
            flatten_use_tree(&[], tree, &mut flattened);
            for (segments, local_name) in flattened {
                let tail = match segments.as_slice() {
                    [first, rest @ ..] if first == "super" => rest,
                    [first, second, rest @ ..] if first == "crate" && second == "linting" => rest,
                    _ => continue,
                };
                if tail.len() != 2 {
                    continue;
                }
                let module_name = &tail[0];
                let original_ident = &tail[1];
                if !is_snake_ident(module_name)
                    || matches!(
                        module_name.as_str(),
                        "expr_linter" | "lint_group" | "flat_config" | "structured_config"
                    )
                    || !is_pascal_ident(original_ident)
                {
                    continue;
                }
                imports.insert(local_name, (module_name.clone(), original_ident.clone()));
            }
        }
    }

    let mut visitor = NewCuratedVisitor {
        enabled_features,
        registered_local_idents: BTreeSet::new(),
        merged_modules: BTreeSet::new(),
    };

    for item in &file.items {
        if let Item::Impl(ItemImpl { attrs, items, .. }) = item {
            if is_excluded_by_cfg(attrs, enabled_features) {
                continue;
            }
            for impl_item in items {
                if let ImplItem::Fn(func) = impl_item
                    && func.sig.ident == "new_curated"
                    && !is_excluded_by_cfg(&func.attrs, enabled_features)
                {
                    visitor.visit_block(&func.block);
                }
            }
        }
    }

    let mut direct_modules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for local_ident in visitor.registered_local_idents {
        if let Some((module_name, original_ident)) = imports.get(&local_ident) {
            direct_modules
                .entry(module_name.clone())
                .or_default()
                .insert(original_ident.clone());
        }
    }

    let direct_map = direct_modules
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();

    Ok(CuratedRegistrations {
        direct_modules: direct_map,
        merged_modules: visitor.merged_modules,
    })
}

fn consume_remaining_tokens(input: ParseStream<'_>) -> syn::Result<()> {
    input.step(|cursor| {
        let mut rest = *cursor;
        while let Some((_, next)) = rest.token_tree() {
            rest = next;
        }
        Ok(((), rest))
    })
}

struct MergeLintersArgs {
    name: syn::Ident,
}

impl Parse for MergeLintersArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name: syn::Ident = input.parse()?;
        let _arrow: Token![=>] = input.parse()?;
        consume_remaining_tokens(input)?;
        Ok(Self { name })
    }
}

struct LeadingIdent(syn::Ident);

impl Parse for LeadingIdent {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let ident: syn::Ident = input.parse()?;
        consume_remaining_tokens(input)?;
        Ok(Self(ident))
    }
}

fn token_stream_defines_linter_impl(text: &str) -> bool {
    let has_impl_for = text.contains("impl") && text.contains("for");
    let mentions_linter = text
        .split(|c: char| !is_ident_char(c))
        .any(|tok| tok == "Linter" || tok == "ExprLinter");
    has_impl_for && mentions_linter
}

fn collect_defined_linters_in_items(
    items: &[Item],
    enabled_features: Option<&BTreeSet<String>>,
) -> Vec<String> {
    // Pass 1: collect local `macro_rules!` that expand to a `Linter` / `ExprLinter` impl.
    let mut linter_macros = BTreeSet::new();
    for item in items {
        if let Item::Macro(ItemMacro {
            attrs,
            ident: Some(macro_name),
            mac,
            ..
        }) = item
            && !is_excluded_by_cfg(attrs, enabled_features)
            && mac.path.is_ident("macro_rules")
            && token_stream_defines_linter_impl(&mac.tokens.to_string())
        {
            linter_macros.insert(macro_name.to_string());
        }
    }

    // Pass 2: collect `impl Linter/ExprLinter`, `merge_linters!`, and local linter macro calls.
    let mut out = BTreeSet::new();
    for item in items {
        match item {
            Item::Impl(item_impl) if !is_excluded_by_cfg(&item_impl.attrs, enabled_features) => {
                if let Some((_, trait_path, _)) = &item_impl.trait_
                    && let Some(trait_seg) = trait_path.segments.last()
                    && matches!(
                        trait_seg.ident.to_string().as_str(),
                        "Linter" | "ExprLinter"
                    )
                    && let Type::Path(type_path) = item_impl.self_ty.as_ref()
                    && let Some(self_seg) = type_path.path.segments.last()
                {
                    let name = self_seg.ident.to_string();
                    if is_pascal_ident(&name)
                        && !matches!(name.as_str(), "LintGroup" | "PooledLinter")
                    {
                        out.insert(name);
                    }
                }
            }
            Item::Macro(ItemMacro {
                attrs,
                ident: None,
                mac,
                ..
            }) if !is_excluded_by_cfg(attrs, enabled_features) => {
                let macro_name = mac
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default();
                if macro_name == "merge_linters" {
                    if let Ok(args) = syn::parse2::<MergeLintersArgs>(mac.tokens.clone()) {
                        let name = args.name.to_string();
                        if is_pascal_ident(&name) {
                            out.insert(name);
                        }
                    }
                } else if linter_macros.contains(&macro_name)
                    && let Ok(LeadingIdent(ident)) = syn::parse2::<LeadingIdent>(mac.tokens.clone())
                {
                    let name = ident.to_string();
                    if is_pascal_ident(&name) {
                        out.insert(name);
                    }
                }
            }
            _ => {}
        }
    }

    out.into_iter().collect()
}

fn collect_inline_submods(
    items: &[Item],
    enabled_features: Option<&BTreeSet<String>>,
) -> Vec<ParsedInlineMod> {
    let mut out = Vec::new();
    for item in items {
        if let Item::Mod(ItemMod {
            attrs,
            ident,
            content: Some((_, inner_items)),
            ..
        }) = item
        {
            if is_excluded_by_cfg(attrs, enabled_features) {
                continue;
            }
            let name = ident.to_string();
            if !is_snake_ident(&name) {
                continue;
            }
            let defined_linters = collect_defined_linters_in_items(inner_items, enabled_features);
            let submodules = collect_inline_submods(inner_items, enabled_features);
            if !defined_linters.is_empty() || !submodules.is_empty() {
                out.push(ParsedInlineMod {
                    name,
                    defined_linters,
                    submodules,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Parse a Rust module file using `syn` for submodule declarations and linter definitions.
pub fn parse_module_file_str(
    source: &str,
    enabled_features: Option<&BTreeSet<String>>,
) -> Result<ParsedModuleFile, syn::Error> {
    let file: File = syn::parse_file(source)?;

    let mut submod_decls = Vec::new();
    for item in &file.items {
        if let Item::Mod(ItemMod {
            attrs,
            ident,
            content: None,
            ..
        }) = item
        {
            if is_excluded_by_cfg(attrs, enabled_features) {
                continue;
            }
            let name = ident.to_string();
            if is_snake_ident(&name) && !submod_decls.contains(&name) {
                submod_decls.push(name);
            }
        }
    }

    let inline_submods = collect_inline_submods(&file.items, enabled_features);
    let defined_linters = collect_defined_linters_in_items(&file.items, enabled_features);

    Ok(ParsedModuleFile {
        submod_decls,
        inline_submods,
        defined_linters,
    })
}

/// Collect active `CARGO_FEATURE_*` names from the Cargo build-script environment.
#[allow(dead_code)]
pub fn active_cargo_features() -> BTreeSet<String> {
    std::env::vars()
        .filter_map(|(k, _)| k.strip_prefix("CARGO_FEATURE_").map(normalize_feature_name))
        .collect()
}
