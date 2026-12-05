// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules of ADR 0073 that the compiler does not enforce: which crate
//! may depend on which, which module of the app may name which, and a few
//! source-wide bans.
//!
//! Three kinds of rule, by what they need:
//!
//! - The dependency rules read `cargo metadata`.
//! - A call or type that only named places may use is a clippy
//!   `disallowed-methods` or `disallowed-types` entry in the crate's
//!   `clippy.toml` (`Window::remove_window`, `UserActivation::from_user_input`),
//!   each allowed site with an `#[expect]`. Clippy resolves types, so a
//!   re-export or an alias cannot hide the call. A rule that scopes by
//!   directory or by target (`src/` against `build.rs`), or that matches a
//!   name and not a resolved item, cannot be one and stays here.
//! - The other source rules parse each file with `syn` and walk it with
//!   `syn::visit::Visit`. Comments, strings and line breaks do not fool
//!   them. What syn does not do, the rules inherit: it expands no macro,
//!   resolves no name and evaluates no `cfg`. A macro body is a token
//!   stream to it, so a rule walks it as expressions or statements when
//!   it parses as those and looks for the few names it needs in the
//!   tokens when it does not. A rule names a path by the segments the
//!   source writes (`use crate::windows as w;` hides what follows from
//!   it), so `windows/mod.rs` declares the window modules and re-exports
//!   nothing. A `cfg` is read for what it says about `test` and the
//!   features, never evaluated.
//!
//! Rules about text stay text: the license header is a comment, and a
//! manifest or a `just` recipe is no Rust. The product words of the ui
//! crate also read the comments of a file, which syn drops, with a small
//! scan that knows string, raw string and char literals.
//!
//! Each rule is a function over a parsed file or plain data, and the
//! `planted` tests at the end feed it a violation to show it fires.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, ExprCall, ExprLit, ExprMethodCall, ItemEnum, ItemMod, ItemStruct,
    ItemTrait, ItemType, ItemUnion, ItemUse, Lit, LitStr, Macro, Meta, Path as SynPath, Stmt,
    Token, UseTree, Visibility,
};

// =========================================================
// Workspace walking
// =========================================================

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Build output and the standalone wasm fixture crates' targets.
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Whether `path` is the test file of a module, named `tests.rs` or
/// `<stem>_tests.rs`. Tests live in such sibling files, never inline.
fn is_test_file_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
}

fn crate_dir(name: &str) -> PathBuf {
    workspace_root().join("crates").join(name)
}

/// The crates under `crates/`: the app and the crates it is built from.
const CRATES: &[&str] = &[
    "torchsnap-core",
    "torchsnap-platform",
    "torchsnap-markdown",
    "torchsnap-ui",
    "torchsnap-app",
];

/// The crates the app is built from that live in the gadgets workspace and
/// keep the source rules all the same, by their directory below the
/// workspace root: the SQL rules of a gadget's connection and the rules
/// of a gadget's manifest, which core links.
const GADGET_WORKSPACE_CRATES: &[&str] = &["gadgets/gadget-sql", "gadgets/gadget-manifest"];

/// The directories of the [`CRATES`] and the [`GADGET_WORKSPACE_CRATES`].
fn source_crate_dirs() -> Vec<PathBuf> {
    CRATES
        .iter()
        .map(|name| crate_dir(name))
        .chain(
            GADGET_WORKSPACE_CRATES
                .iter()
                .map(|dir| workspace_root().join(dir)),
        )
        .collect()
}

// =========================================================
// Reading Rust source
// =========================================================

/// The 1-based line a span starts on.
fn line_of(span: Span) -> usize {
    span.start().line
}

/// Parses `text` as a Rust file. `what` names the file in the panic.
fn parse_source(text: &str, what: &str) -> syn::File {
    syn::parse_file(text)
        .unwrap_or_else(|error| panic!("{what} is not Rust syn can parse: {error}"))
}

/// Parses the Rust file at `path`.
fn parse_rust_file(path: &Path) -> syn::File {
    parse_source(&read(path), &path.display().to_string())
}

/// Parses a snippet of a planted test.
fn snippet(text: &str) -> syn::File {
    parse_source(text, "the planted snippet")
}

/// One token of a macro's body, groups opened and closed in place so a
/// rule can look for a short run of tokens without a tree.
#[derive(Debug)]
enum Tok {
    Ident(String, usize),
    Punct(char),
    Literal(String, usize),
    Open(Delimiter),
    Close(Delimiter),
}

fn flatten(tokens: TokenStream, out: &mut Vec<Tok>) {
    for tree in tokens {
        match tree {
            TokenTree::Ident(ident) => {
                out.push(Tok::Ident(ident.to_string(), line_of(ident.span())));
            }
            TokenTree::Punct(punct) => out.push(Tok::Punct(punct.as_char())),
            TokenTree::Literal(literal) => {
                out.push(Tok::Literal(literal.to_string(), line_of(literal.span())));
            }
            TokenTree::Group(group) => {
                out.push(Tok::Open(group.delimiter()));
                flatten(group.stream(), out);
                out.push(Tok::Close(group.delimiter()));
            }
        }
    }
}

/// What a macro invocation's tokens read as. A macro's body is a token
/// stream to syn. The common macros (`format!`, `assert!`, `vec![a, b]`,
/// `thread_local!`) take expressions or statements, which the rules then
/// walk like any other code. A body that is neither (a `matches!` pattern
/// with a guard, a `msg_send!` selector, a `macro_rules!` definition)
/// stays tokens, and a rule matches the few names it looks for there.
enum MacroBody {
    Exprs(Vec<Expr>),
    Statements(Vec<Stmt>),
    Tokens(Vec<Tok>),
}

fn macro_body(mac: &Macro) -> MacroBody {
    if let Ok(args) = mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
        return MacroBody::Exprs(args.into_iter().collect());
    }
    if let Ok(statements) = mac.parse_body_with(Block::parse_within) {
        return MacroBody::Statements(statements);
    }
    let mut tokens = Vec::new();
    flatten(mac.tokens.clone(), &mut tokens);
    MacroBody::Tokens(tokens)
}

/// Walks what a macro invocation holds with `visitor`: its expressions or
/// statements through the visitor's own methods, a body that parses as
/// neither through `scan_tokens`.
fn visit_macro_body<V>(visitor: &mut V, mac: &Macro, scan_tokens: impl FnOnce(&mut V, &[Tok]))
where
    V: for<'ast> Visit<'ast>,
{
    match macro_body(mac) {
        MacroBody::Exprs(exprs) => exprs.iter().for_each(|expr| visitor.visit_expr(expr)),
        MacroBody::Statements(statements) => {
            statements.iter().for_each(|stmt| visitor.visit_stmt(stmt));
        }
        MacroBody::Tokens(tokens) => scan_tokens(visitor, &tokens),
    }
}

/// The condition of a `cfg` attribute, as far as the rules need it. syn
/// does not evaluate `cfg`, so a rule asks what the condition says
/// about `test` and the features, never whether it holds in a build.
#[derive(Debug, Clone, PartialEq)]
enum Cfg {
    Test,
    Feature(String),
    All(Vec<Cfg>),
    Any(Vec<Cfg>),
    Not(Box<Cfg>),
    Other,
}

fn cfg_of(meta: &Meta) -> Cfg {
    match meta {
        Meta::Path(path) if path.is_ident("test") => Cfg::Test,
        Meta::NameValue(pair) if pair.path.is_ident("feature") => match &pair.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(name),
                ..
            }) => Cfg::Feature(name.value()),
            _ => Cfg::Other,
        },
        Meta::List(list) => {
            let operands = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .map(|operands| operands.iter().map(cfg_of).collect::<Vec<_>>())
                .unwrap_or_default();
            if list.path.is_ident("all") {
                Cfg::All(operands)
            } else if list.path.is_ident("any") {
                Cfg::Any(operands)
            } else if list.path.is_ident("not") && operands.len() == 1 {
                Cfg::Not(Box::new(operands.into_iter().next().expect("one operand")))
            } else {
                Cfg::Other
            }
        }
        _ => Cfg::Other,
    }
}

/// The condition of `attr` when it is a `#[cfg(..)]`.
fn attr_cfg(attr: &Attribute) -> Option<Cfg> {
    if !attr.path().is_ident("cfg") {
        return None;
    }
    attr.parse_args::<Meta>().ok().map(|meta| cfg_of(&meta))
}

/// Whether the item behind the condition builds on a test build only:
/// `test`, `all(test, ..)`, or `any(test, ..)` whose other operands are
/// test features such as `feature = "test-support"`. An `any` with
/// another operand, `target_os = "macos"` for one, builds in production
/// too.
fn is_test_only(cfg: &Cfg) -> bool {
    match cfg {
        Cfg::Test => true,
        Cfg::All(operands) => operands.iter().any(is_test_only),
        Cfg::Any(operands) => {
            operands.iter().any(is_test_only)
                && operands.iter().all(|operand| {
                    is_test_only(operand)
                        || matches!(operand, Cfg::Feature(name) if name.contains("test"))
                })
        }
        Cfg::Feature(_) | Cfg::Not(_) | Cfg::Other => false,
    }
}

/// The first attribute of `attrs` that gates its item on a test build.
fn test_cfg_attr(attrs: &[Attribute]) -> Option<&Attribute> {
    attrs
        .iter()
        .find(|attr| attr_cfg(attr).is_some_and(|cfg| is_test_only(&cfg)))
}

// =========================================================
// Rule 1: dependency direction (`cargo metadata`)
// =========================================================

/// The normal dependencies of each package in the resolve graph, by
/// package name. Dev-dependencies do not ship, and build-dependencies run
/// on the build machine only.
type Graph = BTreeMap<String, BTreeSet<String>>;

/// The targets Torchsnap ships for. The graph is resolved per target:
/// GPUI pulls `tauri-winrt-notification` on Windows only, which Torchsnap
/// does not build for.
const SHIPPED_TARGETS: &[&str] = &["aarch64-apple-darwin"];

fn resolve_graph(target: &str) -> Graph {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test reads cargo's resolve graph once"
    )]
    let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--filter-platform",
            target,
            "--manifest-path",
        ])
        .arg(workspace_root().join("Cargo.toml"))
        .output()
        .expect("cargo metadata runs");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");

    let names: BTreeMap<String, String> = metadata["packages"]
        .as_array()
        .expect("packages is a list")
        .iter()
        .map(|package| {
            (
                package["id"].as_str().expect("ids are strings").to_owned(),
                package["name"]
                    .as_str()
                    .expect("names are strings")
                    .to_owned(),
            )
        })
        .collect();

    let mut graph = Graph::new();
    for node in metadata["resolve"]["nodes"]
        .as_array()
        .expect("the resolve graph is there")
    {
        let name = names[node["id"].as_str().expect("ids are strings")].clone();
        let deps = graph.entry(name).or_default();
        for dep in node["deps"].as_array().expect("deps is a list") {
            let normal = dep["dep_kinds"]
                .as_array()
                .expect("dep_kinds is a list")
                .iter()
                .any(|kind| kind["kind"].is_null());
            if normal {
                deps.insert(names[dep["pkg"].as_str().expect("ids are strings")].clone());
            }
        }
    }
    graph
}

fn transitive(graph: &Graph, root: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<&str> = graph
        .get(root)
        .map(|deps| deps.iter().map(String::as_str).collect())
        .unwrap_or_default();
    while let Some(name) = stack.pop() {
        if seen.insert(name.to_owned())
            && let Some(deps) = graph.get(name)
        {
            stack.extend(deps.iter().map(String::as_str));
        }
    }
    seen
}

/// A dependency name matches a ban that ends in `*` by prefix, any other
/// ban exactly.
fn matches_ban(name: &str, ban: &str) -> bool {
    match ban.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == ban,
    }
}

struct CrateRule {
    name: &'static str,
    transitive_bans: &'static [&'static str],
    direct_bans: &'static [&'static str],
}

/// Table 4.1 of the architecture and ADR 73. `gpui` itself depends on
/// `objc2`, so `objc2` is banned only as a direct dependency.
const CRATE_RULES: &[CrateRule] = &[
    CrateRule {
        name: "torchsnap-core",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
        ],
        direct_bans: &[],
    },
    CrateRule {
        name: "torchsnap-platform",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-core",
            "torchsnap-ui",
            "torchsnap-app",
        ],
        direct_bans: &[],
    },
    // The other `torchsnap-*` crates by name, because the ui crate may use
    // the ones in `UI_MAY_USE`. `rule_gaps` fails on a crate in
    // neither list.
    CrateRule {
        name: "torchsnap-ui",
        transitive_bans: &[
            "tauri*",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-app",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-tool",
            "torchsnap-sign-update",
        ],
        direct_bans: &["objc2*"],
    },
    CrateRule {
        name: "torchsnap-app",
        transitive_bans: &["tauri*"],
        direct_bans: &["objc2*"],
    },
    CrateRule {
        name: "torchsnap-gadget-ui",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    // The SQL rules of a gadget's connection, which the SDK's fake takes
    // as well, so it may use only the model crate's limits: every other
    // `torchsnap-*` crate by name, and `rule_gaps` fails on a crate the
    // list does not name.
    CrateRule {
        name: "torchsnap-gadget-sql",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-sign-update",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-tool",
        ],
        direct_bans: &[],
    },
    // The rules of a gadget's manifest, which the SDK's test harness takes
    // as well, so it depends on no other `torchsnap-*` crate.
    CrateRule {
        name: "torchsnap-gadget-manifest",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    // The author tool checks a gadget's manifest with the host's own rules
    // and nothing else of the product, so it names every other
    // `torchsnap-*` crate as banned; `rule_gaps` fails on a crate the list
    // does not name.
    CrateRule {
        name: "torchsnap-gadget-tool",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-sql",
            "torchsnap-sign-update",
        ],
        direct_bans: &[],
    },
    CrateRule {
        name: "torchsnap-markdown",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
];

fn dependency_violations(graph: &Graph, rules: &[CrateRule]) -> Vec<String> {
    let mut violations = Vec::new();
    for rule in rules {
        let direct = graph.get(rule.name).cloned().unwrap_or_default();
        for dep in transitive(graph, rule.name) {
            if let Some(ban) = rule
                .transitive_bans
                .iter()
                .find(|ban| matches_ban(&dep, ban))
            {
                violations.push(format!("{} depends on {dep} (banned: {ban})", rule.name));
            }
        }
        for dep in &direct {
            if let Some(ban) = rule.direct_bans.iter().find(|ban| matches_ban(dep, ban)) {
                violations.push(format!(
                    "{} depends directly on {dep} (banned: {ban})",
                    rule.name
                ));
            }
        }
    }
    violations
}

/// The `torchsnap-*` crates that `torchsnap-ui` may depend on: host-only
/// crates free of GPUI and of the product's domain.
const UI_MAY_USE: &[&str] = &["torchsnap-markdown"];

/// The `torchsnap-*` crates that the SQL rules crate may depend on: the
/// model crate, whose limits it shares.
const SQL_RULES_MAY_USE: &[&str] = &["torchsnap-gadget-ui"];

/// The `torchsnap-*` crates that the author tool may depend on: the
/// manifest rules, which are what it checks a gadget against.
const GADGET_TOOL_MAY_USE: &[&str] = &["torchsnap-gadget-manifest"];

/// The `torchsnap-*` crates of `graph` that the rule of `crate_name`
/// neither bans nor allows (`may_use`, named `list` in the message). Every
/// crate of the workspace counts, used by that crate or not, so a new
/// crate is sorted into one of the two lists when it is added.
fn rule_gaps(
    graph: &Graph,
    rules: &[CrateRule],
    crate_name: &str,
    may_use: &[&str],
    list: &str,
) -> Vec<String> {
    let rule = rules
        .iter()
        .find(|rule| rule.name == crate_name)
        .expect("the table has a rule for the crate");
    graph
        .keys()
        .filter(|name| name.starts_with("torchsnap-") && *name != rule.name)
        .filter(|name| !may_use.contains(&name.as_str()))
        .filter(|name| {
            !rule
                .transitive_bans
                .iter()
                .any(|ban| matches_ban(name, ban))
        })
        .map(|name| format!("{name} is neither banned for {crate_name} nor in {list}"))
        .collect()
}

fn crate_rule_violations(graph: &Graph) -> Vec<String> {
    let mut violations = dependency_violations(graph, CRATE_RULES);
    violations.extend(rule_gaps(
        graph,
        CRATE_RULES,
        "torchsnap-ui",
        UI_MAY_USE,
        "UI_MAY_USE",
    ));
    violations.extend(rule_gaps(
        graph,
        CRATE_RULES,
        "torchsnap-gadget-sql",
        SQL_RULES_MAY_USE,
        "SQL_RULES_MAY_USE",
    ));
    violations.extend(rule_gaps(
        graph,
        CRATE_RULES,
        "torchsnap-gadget-tool",
        GADGET_TOOL_MAY_USE,
        "GADGET_TOOL_MAY_USE",
    ));
    violations
}

#[test]
fn crates_depend_only_in_the_allowed_direction() {
    for target in SHIPPED_TARGETS {
        let graph = resolve_graph(target);
        for rule in CRATE_RULES {
            assert!(
                graph.contains_key(rule.name),
                "{} is in the workspace",
                rule.name
            );
        }
        let violations = crate_rule_violations(&graph);
        assert!(violations.is_empty(), "{target}: {violations:#?}");
    }
}

// =========================================================
// Rule 1b: no test-support in a release
// =========================================================

/// The lines of the `[name]` table of a manifest, up to the next table.
fn manifest_section<'a>(manifest: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    manifest
        .lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .collect()
}

/// GPUI's `test-support` carries a test platform and an image renderer
/// that a shipped app must not contain. The features that turn it on may
/// be named in `[features]`, so a build that asks for them (`just
/// test-control`) can have them; `default` and the normal dependencies of
/// a manifest must not. `[dev-dependencies]` do not ship.
fn test_support_violations(crate_name: &str, manifest: &str) -> Vec<String> {
    let mut violations = Vec::new();
    for line in manifest_section(manifest, "dependencies") {
        if line.contains("test-support") || line.contains("window-screenshot") {
            violations.push(format!(
                "{crate_name}: a normal dependency enables test support: {}",
                line.trim()
            ));
        }
    }
    for line in manifest_section(manifest, "features") {
        let is_default = line.trim_start().starts_with("default");
        if is_default && (line.contains("test-support") || line.contains("window-screenshot")) {
            violations.push(format!(
                "{crate_name}: a default feature enables test support: {}",
                line.trim()
            ));
        }
    }
    violations
}

#[test]
fn no_default_build_enables_test_support() {
    for dir in source_crate_dirs() {
        let manifest = read(&dir.join("Cargo.toml"));
        let name = dir.file_name().expect("a crate directory has a name");
        let violations = test_support_violations(&name.to_string_lossy(), &manifest);
        assert!(violations.is_empty(), "{violations:#?}");
    }
}

/// The `window-screenshot` feature is the one way the app binary gets
/// GPUI's renderer, and `just test-control` is the one recipe that asks
/// for it.
#[test]
fn only_the_control_test_recipe_builds_with_window_screenshot() {
    let mut users = Vec::new();
    for entry in std::fs::read_dir(workspace_root().join("just")).expect("the just directory") {
        let path = entry.expect("a directory entry").path();
        let recipes = read(&path);
        let mut recipe = String::new();
        for line in recipes.lines() {
            if line.starts_with('#') {
                continue;
            }
            if !line.starts_with([' ', '\t']) && !line.trim().is_empty() {
                recipe = line.split([':', ' ']).next().unwrap_or_default().to_owned();
            }
            if line.contains("window-screenshot") && recipe != "test-control" {
                users.push(format!("{}: {recipe}", path.display()));
            }
        }
    }
    assert!(users.is_empty(), "{users:#?}");
}

// =========================================================
// Rule 2: module imports inside the app
// =========================================================

/// Every path a file writes, as its segments and the 1-based line it
/// starts on: the paths of `use` items (each name of a `use` group is a
/// path of its own), of expressions, types and patterns, and of macro
/// invocations. A body of a macro that reads as expressions or statements
/// is walked, one that does not is searched for runs of `a::b::c` in its
/// tokens. A path in a comment or a string is no path, a doc link
/// included.
///
/// syn does not resolve names, so `use crate::windows as w; w::launcher`
/// hides the second path from a rule. The rules below name paths by the
/// segments the source writes, and the dependency table in ADR 0073 says
/// the app writes them from `crate::`.
#[derive(Default)]
struct Paths(Vec<(usize, Vec<String>)>);

impl Paths {
    fn add_use_tree(&mut self, prefix: &mut Vec<String>, tree: &UseTree, line: usize) {
        match tree {
            UseTree::Path(step) => {
                prefix.push(step.ident.to_string());
                self.add_use_tree(prefix, &step.tree, line);
                prefix.pop();
            }
            UseTree::Name(name) => self.add_leaf(prefix, &name.ident, line),
            UseTree::Rename(rename) => self.add_leaf(prefix, &rename.ident, line),
            UseTree::Glob(_) => self.0.push((line, prefix.clone())),
            UseTree::Group(group) => {
                for item in &group.items {
                    self.add_use_tree(prefix, item, line);
                }
            }
        }
    }

    fn add_leaf(&mut self, prefix: &[String], leaf: &Ident, line: usize) {
        let mut path = prefix.to_vec();
        path.push(leaf.to_string());
        self.0.push((line, path));
    }

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        let mut at = 0;
        while at < tokens.len() {
            let Tok::Ident(first, _) = &tokens[at] else {
                at += 1;
                continue;
            };
            let mut path = vec![first.clone()];
            at += 1;
            while let [Tok::Punct(':'), Tok::Punct(':'), Tok::Ident(next, _), ..] = &tokens[at..] {
                path.push(next.clone());
                at += 3;
            }
            self.0.push((0, path));
        }
    }
}

impl<'ast> Visit<'ast> for Paths {
    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        self.add_use_tree(&mut Vec::new(), &item.tree, line_of(item.use_token.span));
    }

    fn visit_path(&mut self, path: &'ast SynPath) {
        let line = path
            .segments
            .first()
            .map_or(0, |segment| line_of(segment.ident.span()));
        let segments = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.0.push((line, segments));
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn paths_of(file: &syn::File) -> Vec<(usize, Vec<String>)> {
    let mut paths = Paths::default();
    paths.visit_file(file);
    paths.0
}

/// Whether `path` holds `run` as consecutive segments.
fn has_run(path: &[String], run: &[&str]) -> bool {
    path.windows(run.len()).any(|window| {
        window
            .iter()
            .zip(run)
            .all(|(segment, name)| segment == name)
    })
}

/// Whether `path` starts with `crate` and then one of `modules`.
fn is_crate_path_into(path: &[String], modules: &[&str]) -> bool {
    matches!(path, [first, second, ..]
        if first == "crate" && modules.contains(&second.as_str()))
}

/// The paths of `file`, a file of the window `window`, that reach
/// another window, the adapters or the bridge, as `line: path`.
fn window_violations(window: &str, windows: &[String], file: &syn::File) -> Vec<String> {
    let mut found = Vec::new();
    for (line, path) in paths_of(file) {
        for other in windows.iter().filter(|other| other.as_str() != window) {
            if has_run(&path, &["windows", other]) {
                found.push(format!("{line}: windows::{other}"));
            }
            if has_run(&path, &["super", "super", other]) {
                found.push(format!("{line}: super::super::{other}"));
            }
        }
        if is_crate_path_into(&path, &["adapters", "bridge"]) {
            found.push(format!("{line}: crate::{}", path[1]));
        }
    }
    found
}

fn shared_violations(file: &syn::File) -> Vec<String> {
    paths_of(file)
        .into_iter()
        .filter(|(_, path)| is_crate_path_into(path, &["windows", "adapters", "bridge"]))
        .map(|(line, path)| format!("{line}: crate::{}", path[1]))
        .collect()
}

fn window_names() -> Vec<String> {
    let dir = crate_dir("torchsnap-app").join("src/windows");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("src/windows exists")
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn no_window_imports_another_window_the_adapters_or_the_bridge() {
    let windows = window_names();
    assert!(windows.contains(&"launcher".to_owned()));
    let mut violations = Vec::new();
    for window in &windows {
        let dir = crate_dir("torchsnap-app").join("src/windows").join(window);
        for file in rust_files(&dir) {
            for found in window_violations(window, &windows, &parse_rust_file(&file)) {
                violations.push(format!("{}:{found}", file.display()));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn shared_imports_no_window_adapter_or_bridge() {
    let mut violations = Vec::new();
    for file in rust_files(&crate_dir("torchsnap-app").join("src/shared")) {
        for found in shared_violations(&parse_rust_file(&file)) {
            violations.push(format!("{}:{found}", file.display()));
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

/// Finds the `use` items that are visible outside their module, as the
/// 1-based line of the `use`.
#[derive(Default)]
struct ReExports(Vec<usize>);

impl<'ast> Visit<'ast> for ReExports {
    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        if !matches!(item.vis, Visibility::Inherited) {
            self.0.push(line_of(item.use_token.span));
        }
    }
}

fn re_exports(file: &syn::File) -> Vec<usize> {
    let mut re_exports = ReExports::default();
    re_exports.visit_file(file);
    re_exports.0
}

/// A re-export hides the path of a name from the rules above, so
/// `windows/mod.rs` declares the window modules and re-exports nothing.
#[test]
fn windows_mod_re_exports_nothing() {
    let file = parse_rust_file(&crate_dir("torchsnap-app").join("src/windows/mod.rs"));
    assert!(re_exports(&file).is_empty(), "windows/mod.rs re-exports");
}

/// Finds the calls of `window_root`: `theme::window_root(..)` or a
/// plain `window_root(..)`.
#[derive(Default)]
struct WindowRootCalls(usize);

impl WindowRootCalls {
    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for window in tokens.windows(2) {
            if let [Tok::Ident(name, _), Tok::Open(Delimiter::Parenthesis)] = window
                && name == "window_root"
            {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for WindowRootCalls {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if matches!(&*call.func, Expr::Path(path)
            if path.path.segments.last().is_some_and(|last| last.ident == "window_root"))
        {
            self.0 += 1;
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

/// Whether one of the window directory's files starts the window from
/// `window_root`, which sets Inter as the text family. A root built from
/// a bare `div()` draws in the system font.
fn starts_from_window_root(files: &[syn::File]) -> bool {
    files.iter().any(|file| {
        let mut calls = WindowRootCalls::default();
        calls.visit_file(file);
        calls.0 > 0
    })
}

#[test]
fn every_window_starts_from_the_window_root() {
    let windows = window_names();
    let mut missing = Vec::new();
    for window in &windows {
        let dir = crate_dir("torchsnap-app").join("src/windows").join(window);
        let files: Vec<syn::File> = rust_files(&dir)
            .iter()
            .map(|file| parse_rust_file(file))
            .collect();
        if !starts_from_window_root(&files) {
            missing.push(window.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "windows whose root is not `theme::window_root`: {missing:?}"
    );
}

// =========================================================
// Rules 3 to 6: source-wide bans
// =========================================================

/// Finds the definitions of a type named `SelectableText`, as the 1-based
/// line of the name: a struct, enum, union, type alias or trait, at any
/// depth.
#[derive(Default)]
struct SelectableTextDefinitions(Vec<usize>);

impl SelectableTextDefinitions {
    fn check(&mut self, name: &Ident) {
        if name == "SelectableText" {
            self.0.push(line_of(name.span()));
        }
    }
}

impl<'ast> Visit<'ast> for SelectableTextDefinitions {
    fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
        self.check(&item.ident);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast ItemEnum) {
        self.check(&item.ident);
        visit::visit_item_enum(self, item);
    }

    fn visit_item_union(&mut self, item: &'ast ItemUnion) {
        self.check(&item.ident);
        visit::visit_item_union(self, item);
    }

    fn visit_item_type(&mut self, item: &'ast ItemType) {
        self.check(&item.ident);
        visit::visit_item_type(self, item);
    }

    fn visit_item_trait(&mut self, item: &'ast ItemTrait) {
        self.check(&item.ident);
        visit::visit_item_trait(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, |_, _| {});
    }
}

fn selectable_text_definitions(file: &syn::File) -> Vec<usize> {
    let mut definitions = SelectableTextDefinitions::default();
    definitions.visit_file(file);
    definitions.0
}

/// Finds the names of an Objective-C window method that hides a window
/// from the screen without telling GPUI: the identifier `orderOut`, the
/// string that holds it (a selector looked up by name) and the same
/// identifier inside a macro such as `msg_send!`, which clippy cannot see
/// into.
#[derive(Default)]
struct OrderOutNames(Vec<usize>);

impl OrderOutNames {
    const NAME: &'static str = "orderOut";

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            match token {
                Tok::Ident(name, line) if name == Self::NAME => self.0.push(*line),
                Tok::Literal(text, line) if text.contains(Self::NAME) => self.0.push(*line),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for OrderOutNames {
    fn visit_ident(&mut self, ident: &'ast Ident) {
        if ident == Self::NAME {
            self.0.push(line_of(ident.span()));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if lit.value().contains(Self::NAME) {
            self.0.push(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn order_out_names(file: &syn::File) -> Vec<usize> {
    let mut names = OrderOutNames::default();
    names.visit_file(file);
    names.0
}

fn has_mpl_header(text: &str) -> bool {
    // A shebang line may come first.
    let text = match text.strip_prefix("#!") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, rest)| rest),
        None => text,
    };
    text.starts_with(
        "// This Source Code Form is subject to the terms of the Mozilla Public\n\
         // License, v. 2.0. If a copy of the MPL was not distributed with this\n\
         // file, You can obtain one at https://mozilla.org/MPL/2.0/.",
    )
}

/// Finds the macros that write to a terminal. Output goes through the
/// `log` crate (ADR 0073, D19) so the console and the logger's level
/// rules see it. The macro is named by the last segment of its path, so
/// `std::println!` counts and `my_println!` does not.
///
/// The app's clippy.toml bans the same macros in its own crate, with the
/// exception named by an `#[expect]`. This rule covers `src/` of the
/// other crates as well, where a build script or an example may print and
/// clippy cannot tell the two apart.
#[derive(Default)]
struct TerminalPrints(usize);

impl TerminalPrints {
    const MACROS: [&'static str; 5] = ["eprintln", "println", "eprint", "print", "dbg"];

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for window in tokens.windows(2) {
            if let [Tok::Ident(name, _), Tok::Punct('!')] = window
                && Self::MACROS.contains(&name.as_str())
            {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for TerminalPrints {
    fn visit_macro(&mut self, mac: &'ast Macro) {
        let prints = mac
            .path
            .segments
            .last()
            .is_some_and(|last| Self::MACROS.contains(&last.ident.to_string().as_str()));
        if prints {
            self.0 += 1;
        }
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn prints_to_a_terminal(file: &syn::File) -> bool {
    let mut prints = TerminalPrints::default();
    prints.visit_file(file);
    prints.0 > 0
}

/// The single-instance guard runs before the logger is installed, so
/// its one `report` helper writes to stderr directly.
const PRE_LOGGER_PATHS: &[&str] = &["src/single_instance.rs"];

/// The Rust files of the [`source_crate_dirs`]: sources, tests, examples,
/// build scripts and the core fixture crates.
fn all_crate_files() -> Vec<PathBuf> {
    source_crate_dirs()
        .iter()
        .flat_map(|dir| rust_files(dir))
        .collect()
}

#[test]
fn no_gpui_crate_orders_a_window_out() {
    let offenders: Vec<PathBuf> = ["torchsnap-platform", "torchsnap-ui", "torchsnap-app"]
        .iter()
        .flat_map(|name| rust_files(&crate_dir(name).join("src")))
        .filter(|file| !order_out_names(&parse_rust_file(file)).is_empty())
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn no_selectable_text_type_exists() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| !selectable_text_definitions(&parse_rust_file(file)).is_empty())
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// Finds the string literal `"Menlo"`. A system font looked up by name
/// makes a reference image depend on the macOS that drew it. The text of
/// the UI is set in embedded fonts.
#[derive(Default)]
struct SystemFontNames(Vec<usize>);

impl SystemFontNames {
    // Put together, or this file would name the font itself.
    const NAME: &'static str = concat!("Men", "lo");

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            if let Tok::Literal(text, line) = token
                && text == &format!("\"{}\"", Self::NAME)
            {
                self.0.push(*line);
            }
        }
    }
}

impl<'ast> Visit<'ast> for SystemFontNames {
    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if lit.value() == Self::NAME {
            self.0.push(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn system_font_names(file: &syn::File) -> Vec<usize> {
    let mut names = SystemFontNames::default();
    names.visit_file(file);
    names.0
}

#[test]
fn no_source_names_a_system_font() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| !system_font_names(&parse_rust_file(file)).is_empty())
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// Whether `cfg` is the condition that keeps a window's pixel-exact
/// screenshot tests out of `cargo test --workspace`: `all(test, feature =
/// "visual-tests")`, which only `just test-visual` turns on.
fn is_screenshot_gate(cfg: &Cfg) -> bool {
    matches!(cfg, Cfg::All(operands)
        if operands.len() == 2
            && operands.contains(&Cfg::Test)
            && operands.contains(&Cfg::Feature("visual-tests".to_owned())))
}

/// Finds the `mod screenshots;` declarations without the screenshot gate,
/// as the 1-based line of the `mod`, whatever their visibility.
#[derive(Default)]
struct UngatedScreenshotModules(Vec<usize>);

impl<'ast> Visit<'ast> for UngatedScreenshotModules {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        let gated = module
            .attrs
            .iter()
            .any(|attr| attr_cfg(attr).is_some_and(|cfg| is_screenshot_gate(&cfg)));
        if module.ident == "screenshots" && module.content.is_none() && !gated {
            self.0.push(line_of(module.mod_token.span));
        }
        visit::visit_item_mod(self, module);
    }
}

fn ungated_screenshot_modules(file: &syn::File) -> Vec<usize> {
    let mut modules = UngatedScreenshotModules::default();
    modules.visit_file(file);
    modules.0
}

#[test]
fn every_screenshot_module_of_the_app_sits_behind_the_visual_tests_feature() {
    let offenders: Vec<String> = rust_files(&crate_dir("torchsnap-app").join("src"))
        .into_iter()
        .flat_map(|file| {
            ungated_screenshot_modules(&parse_rust_file(&file))
                .into_iter()
                .map(move |line| format!("{}:{line}", file.display()))
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn every_rust_file_starts_with_the_mpl_header() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| !has_mpl_header(&read(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn no_source_prints_to_a_terminal() {
    let app = crate_dir("torchsnap-app");
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| {
            let in_src = source_crate_dirs()
                .iter()
                .any(|dir| file.starts_with(dir.join("src")));
            let pre_logger = PRE_LOGGER_PATHS.iter().any(|path| *file == app.join(path));
            in_src && !pre_logger
        })
        .filter(|file| prints_to_a_terminal(&parse_rust_file(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

// =========================================================
// Rule: the component crate stays free of the product
// =========================================================

/// Words that tie a component to Torchsnap or to the React UI it was
/// ported from.
const PRODUCT_WORDS: &[&str] = &[
    "torchsnap",
    "gadget",
    "gadgets",
    "launcher",
    "react",
    "tailwind",
];

/// Where the ui crate may name the product: the gallery and the test
/// support are demo and test content, `lib.rs` states the crate's
/// contract, `assets.rs` names the decision about the embedded fonts and
/// icons, the standard theme is Torchsnap's palette and the doctest of
/// `released.rs` has to name the crate it imports.
const UI_WORD_EXEMPT: &[&str] = &[
    "src/gallery/",
    "src/test_support/",
    "src/theme/",
    "src/lib.rs",
    "src/assets.rs",
    "src/released.rs",
];

/// Whether `text` holds a product word as a whole word, case aside. The
/// name of a crate in `UI_MAY_USE`, as code spells it
/// (`torchsnap_markdown`), does not count.
fn has_product_word(text: &str) -> bool {
    let mut text = text.to_owned();
    for name in UI_MAY_USE {
        text = text.replace(&name.replace('-', "_"), "");
    }
    text.split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| PRODUCT_WORDS.contains(&word.to_ascii_lowercase().as_str()))
}

/// The comments of Rust source `text`, one entry per line a comment
/// covers: its 1-based line and its text. syn drops the comments that are
/// no doc comments, and a product word in a comment ties a component to
/// the product as much as one in code does, so this rule reads them from
/// the text.
///
/// A scan, not a lexer: it knows what hides a `//` from being a comment
/// (string, raw string, byte string and char literals; a lifetime is no
/// char literal) and nested block comments, and nothing else.
fn comment_lines(text: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut comments = Vec::new();
    let mut line = 1;
    let mut at = 0;
    while at < chars.len() {
        match chars[at] {
            '\n' => {
                line += 1;
                at += 1;
            }
            '/' if chars.get(at + 1) == Some(&'/') => {
                let end = chars[at..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(chars.len(), |offset| at + offset);
                comments.push((line, chars[at..end].iter().collect()));
                at = end;
            }
            '/' if chars.get(at + 1) == Some(&'*') => {
                let mut depth = 0;
                let mut current = String::new();
                while at < chars.len() {
                    if chars[at] == '/' && chars.get(at + 1) == Some(&'*') {
                        depth += 1;
                        current.push_str("/*");
                        at += 2;
                    } else if chars[at] == '*' && chars.get(at + 1) == Some(&'/') {
                        depth -= 1;
                        current.push_str("*/");
                        at += 2;
                        if depth == 0 {
                            break;
                        }
                    } else if chars[at] == '\n' {
                        comments.push((line, std::mem::take(&mut current)));
                        line += 1;
                        at += 1;
                    } else {
                        current.push(chars[at]);
                        at += 1;
                    }
                }
                comments.push((line, current));
            }
            '"' => at = skip_string(&chars, at + 1, None, &mut line),
            '\'' => at = skip_char_literal(&chars, at),
            c if (c == 'r' || c == 'b' || c == 'c') && starts_a_token(&chars, at) => {
                match raw_string_opening(&chars, at) {
                    Some((hashes, body)) => at = skip_string(&chars, body, Some(hashes), &mut line),
                    None => at += 1,
                }
            }
            _ => at += 1,
        }
    }
    comments
}

/// Whether the character at `at` starts a token: no identifier character
/// before it.
fn starts_a_token(chars: &[char], at: usize) -> bool {
    at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '_')
}

/// When a raw string literal (`r"`, `br#"`, `cr##"`) starts at `at`, its
/// number of hashes and the index after its opening quote.
fn raw_string_opening(chars: &[char], at: usize) -> Option<(usize, usize)> {
    let mut index = at;
    if matches!(chars[index], 'b' | 'c') {
        index += 1;
    }
    if chars.get(index) != Some(&'r') {
        return None;
    }
    index += 1;
    let hashes = chars[index..].iter().take_while(|c| **c == '#').count();
    index += hashes;
    (chars.get(index) == Some(&'"')).then_some((hashes, index + 1))
}

/// The index after the string that starts at `body`. A raw string
/// (`raw_hashes` is its number of hashes) ends at a quote followed by as
/// many hashes and has no escapes. A plain string (`None`) ends at the
/// first quote that no backslash escapes.
fn skip_string(chars: &[char], body: usize, raw_hashes: Option<usize>, line: &mut usize) -> usize {
    let mut at = body;
    while at < chars.len() {
        match chars[at] {
            '\n' => *line += 1,
            '\\' if raw_hashes.is_none() => {
                if chars.get(at + 1) == Some(&'\n') {
                    *line += 1;
                }
                at += 1;
            }
            '"' => {
                let hashes = raw_hashes.unwrap_or(0);
                if chars[at + 1..].iter().take_while(|c| **c == '#').count() >= hashes {
                    return at + 1 + hashes;
                }
            }
            _ => {}
        }
        at += 1;
    }
    at
}

/// The index after the char literal at `at`, or after the lone `'` of a
/// lifetime or a label.
fn skip_char_literal(chars: &[char], at: usize) -> usize {
    match (chars.get(at + 1), chars.get(at + 2)) {
        // The character after the backslash is skipped, as `'\''` has a
        // quote there.
        (Some('\\'), _) => chars
            .get(at + 3..)
            .and_then(|rest| rest.iter().position(|c| *c == '\''))
            .map_or(at + 1, |offset| at + 4 + offset),
        (Some(_), Some('\'')) => at + 3,
        _ => at + 1,
    }
}

/// Finds the lines of Rust code, not comments, that hold a product word:
/// in an identifier (split at every non-letter, so `gadget_id` holds
/// `gadget`), in a string literal (a doc comment is one) and in the
/// tokens of a macro body that does not read as expressions.
#[derive(Default)]
struct ProductWordLines(BTreeSet<usize>);

impl ProductWordLines {
    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            match token {
                Tok::Ident(text, line) | Tok::Literal(text, line) if has_product_word(text) => {
                    self.0.insert(*line);
                }
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for ProductWordLines {
    fn visit_ident(&mut self, ident: &'ast Ident) {
        if has_product_word(&ident.to_string()) {
            self.0.insert(line_of(ident.span()));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if has_product_word(&lit.value()) {
            self.0.insert(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

/// The lines of `text` (a file that is not a test file) that hold a
/// product word as a whole word, in code or in a comment, as `line:
/// text`.
fn product_word_lines(text: &str) -> Vec<String> {
    let mut lines = ProductWordLines::default();
    lines.visit_file(&parse_source(text, "the file"));
    for (line, comment) in comment_lines(text) {
        if has_product_word(&comment) {
            lines.0.insert(line);
        }
    }
    let source: Vec<&str> = text.lines().collect();
    lines
        .0
        .into_iter()
        .map(|line| format!("{line}: {}", source[line - 1].trim()))
        .collect()
}

#[test]
fn the_ui_crate_names_no_product_word_outside_its_demo_content() {
    let ui = crate_dir("torchsnap-ui");
    let mut violations = Vec::new();
    for file in rust_files(&ui.join("src")) {
        let relative = file
            .strip_prefix(&ui)
            .expect("the file is under the crate")
            .to_string_lossy()
            .into_owned();
        if is_test_file_name(&file)
            || UI_WORD_EXEMPT
                .iter()
                .any(|exempt| relative.starts_with(exempt))
        {
            continue;
        }
        for line in product_word_lines(&read(&file)) {
            violations.push(format!("{relative}:{line}"));
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

// =========================================================
// Rule: the app's shared components stay clear of the domain
// =========================================================

/// The files of `src/shared` that name `crate::ports` or `crate::models`
/// outside their tests, each with the reason. The list may only shrink: a
/// new shared component takes plain data, as the ui crate's do.
const SHARED_DOMAIN_FILES: &[(&str, &str)] = &[
    (
        "launcher_parts/slots.rs",
        "the action slots are the launcher's own domain (ports::launcher)",
    ),
    (
        "launcher_parts/icons.rs",
        "the cache is keyed by the port's entry icon",
    ),
    ("gadget_icon.rs", "maps the gadget model's icons"),
    (
        "shortcut_section.rs",
        "bound to the settings and shortcuts models",
    ),
];

fn names_the_domain(file: &syn::File) -> bool {
    paths_of(file)
        .iter()
        .any(|(_, path)| is_crate_path_into(path, &["ports", "models"]))
}

#[test]
fn shared_names_no_port_or_model_beyond_the_allowlist() {
    let shared = crate_dir("torchsnap-app").join("src/shared");
    let mut violations = Vec::new();
    for file in rust_files(&shared) {
        if is_test_file_name(&file) {
            continue;
        }
        let relative = file
            .strip_prefix(&shared)
            .expect("the file is under src/shared")
            .to_string_lossy()
            .into_owned();
        let allowed = SHARED_DOMAIN_FILES
            .iter()
            .any(|(name, _)| *name == relative);
        if names_the_domain(&parse_rust_file(&file)) && !allowed {
            violations.push(relative);
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn every_allowlisted_shared_file_still_names_the_domain() {
    let shared = crate_dir("torchsnap-app").join("src/shared");
    for (name, reason) in SHARED_DOMAIN_FILES {
        assert!(
            names_the_domain(&parse_rust_file(&shared.join(name))),
            "{name} no longer names a port or model, so it leaves the list ({reason})"
        );
    }
}

// =========================================================
// Rule: ports take plain data
// =========================================================

/// Whether a path of `file` starts in the ui crate or in a GPUI crate
/// (`gpui`, `gpui_platform`, ..).
fn names_a_ui_type(file: &syn::File) -> bool {
    paths_of(file).iter().any(|(_, path)| {
        path.first()
            .is_some_and(|first| first == "torchsnap_ui" || first.starts_with("gpui"))
    })
}

#[test]
fn ports_name_neither_the_ui_crate_nor_gpui() {
    let offenders: Vec<_> = rust_files(&crate_dir("torchsnap-app").join("src/ports"))
        .into_iter()
        .filter(|file| !is_test_file_name(file))
        .filter(|file| names_a_ui_type(&parse_rust_file(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

// =========================================================
// Rule: sizes come from the metrics
// =========================================================

/// How many `text_size(px(<number>))` and `rounded(px(<number>))` sites
/// the app's windows and shared components hold outside their tests,
/// measured on 2026-11-24. Tokens (`Metrics`) are the way to size text
/// and corners; the count may only go down. Sizes named by a constant do
/// not count.
const RAW_SIZE_CEILING: usize = 60;

/// Whether `expr` starts with a number, as the argument of `px(` does for
/// `px(12.)` and `px(12. * scale)`. A constant, a variable or a
/// parenthesised sum does not.
fn starts_with_number(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Int(_) | Lit::Float(_),
            ..
        }) => true,
        Expr::Binary(binary) => starts_with_number(&binary.left),
        Expr::Cast(cast) => starts_with_number(&cast.expr),
        Expr::MethodCall(call) => starts_with_number(&call.receiver),
        _ => false,
    }
}

/// Counts the `text_size` and `rounded` calls whose one argument is
/// `px(<number>)`. The calls of a macro body that reads as expressions
/// count too, a body that does not by its tokens.
#[derive(Default)]
struct RawSizes(usize);

impl RawSizes {
    fn is_sized_by_a_raw_px(args: &Punctuated<Expr, Token![,]>) -> bool {
        let Some(Expr::Call(px)) = args.first().filter(|_| args.len() == 1) else {
            return false;
        };
        matches!(&*px.func, Expr::Path(path) if path.path.is_ident("px"))
            && px.args.len() == 1
            && px.args.first().is_some_and(starts_with_number)
    }

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for window in tokens.windows(5) {
            if let [
                Tok::Ident(method, _),
                Tok::Open(Delimiter::Parenthesis),
                Tok::Ident(px, _),
                Tok::Open(Delimiter::Parenthesis),
                Tok::Literal(literal, _),
            ] = window
                && (method == "text_size" || method == "rounded")
                && px == "px"
                && literal.starts_with(|c: char| c.is_ascii_digit())
            {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for RawSizes {
    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if (call.method == "text_size" || call.method == "rounded")
            && Self::is_sized_by_a_raw_px(&call.args)
        {
            self.0 += 1;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn raw_size_sites(file: &syn::File) -> usize {
    let mut sizes = RawSizes::default();
    sizes.visit_file(file);
    sizes.0
}

#[test]
fn raw_pixel_sizes_in_windows_and_shared_do_not_grow() {
    let app = crate_dir("torchsnap-app").join("src");
    let mut total = 0;
    let mut sites = Vec::new();
    for dir in ["windows", "shared"] {
        for file in rust_files(&app.join(dir)) {
            if is_test_file_name(&file) {
                continue;
            }
            let count = raw_size_sites(&parse_rust_file(&file));
            if count > 0 {
                sites.push(format!("{}: {count}", file.display()));
            }
            total += count;
        }
    }
    assert!(
        total <= RAW_SIZE_CEILING,
        "{total} raw pixel sizes, above the ceiling of {RAW_SIZE_CEILING}: {sites:#?}"
    );
}

// =========================================================
// Rule: windows start no GPUI background task
// =========================================================

/// The files of `src/windows` that may start a task on GPUI's background
/// executor, each with how many and why. A new one in a listed file fails
/// the count too. GPUI's macOS dispatcher does not catch a panic in such
/// a task, so a port call that can run gadget code or hand a link or a
/// path to the platform's opener goes through a model onto core's
/// blocking pool, and one that decodes bytes a gadget supplied onto the
/// image pool (ADR 0102, ADR 0106).
///
/// The rule cannot be a clippy `disallowed-methods` entry: `models/` and
/// `bridge/` call the same methods, and clippy cannot scope a ban to a
/// directory.
const BACKGROUND_ALLOWLIST: &[(&str, usize, &str)] = &[
    (
        "settings/pages/host_pages.rs",
        2,
        "`stats` and `run` await futures that model tasks already run on core's pool",
    ),
    (
        "settings/pages/emblem.rs",
        1,
        "rasterises the bundled emblem, which no gadget supplies",
    ),
];

/// Counts the ways a window starts a task on GPUI's background executor:
/// `background_spawn(..)` as a method or a function, and
/// `background_executor().spawn(..)`. The receiver of the second may be
/// anything, as syn does not resolve types.
#[derive(Default)]
struct BackgroundSpawns(usize);

impl BackgroundSpawns {
    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for (at, token) in tokens.iter().enumerate() {
            let Tok::Ident(name, _) = token else {
                continue;
            };
            let rest = &tokens[at + 1..];
            let spawn_call = name == "background_spawn"
                && matches!(rest.first(), Some(Tok::Open(Delimiter::Parenthesis)));
            let executor_spawn = name == "background_executor"
                && matches!(
                    rest,
                    [
                        Tok::Open(Delimiter::Parenthesis),
                        Tok::Close(Delimiter::Parenthesis),
                        Tok::Punct('.'),
                        Tok::Ident(spawn, _),
                        Tok::Open(Delimiter::Parenthesis),
                        ..
                    ] if spawn == "spawn"
                );
            if spawn_call || executor_spawn {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for BackgroundSpawns {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if matches!(&*call.func, Expr::Path(path)
            if path.path.segments.last().is_some_and(|last| last.ident == "background_spawn"))
        {
            self.0 += 1;
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        let on_the_executor = matches!(&*call.receiver, Expr::MethodCall(inner)
            if inner.method == "background_executor" && inner.args.is_empty());
        if call.method == "background_spawn" || (call.method == "spawn" && on_the_executor) {
            self.0 += 1;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn background_spawn_sites(file: &syn::File) -> usize {
    let mut spawns = BackgroundSpawns::default();
    spawns.visit_file(file);
    spawns.0
}

/// Finds the `mod <name>;` declaration of a test module.
struct TestModuleDeclaration<'a> {
    name: &'a str,
    found: bool,
}

impl<'ast> Visit<'ast> for TestModuleDeclaration<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if module.content.is_none()
            && module.ident == self.name
            && test_cfg_attr(&module.attrs).is_some()
        {
            self.found = true;
        }
        visit::visit_item_mod(self, module);
    }
}

/// Whether `parent`, the module file that holds the file `module`,
/// declares it under a test cfg.
fn declared_for_tests(parent: &syn::File, module: &str) -> bool {
    let mut declaration = TestModuleDeclaration {
        name: module,
        found: false,
    };
    declaration.visit_file(parent);
    declaration.found
}

/// Whether the file at `path` is a test module of its parent: the module
/// file of its directory (`mod.rs`) or the file named like the directory
/// declares it under a test cfg.
fn is_test_file(path: &Path) -> bool {
    let Some(module) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let Some(dir) = path.parent() else {
        return false;
    };
    let siblings = [dir.join("mod.rs"), dir.with_extension("rs")];
    siblings
        .iter()
        .filter(|parent| parent.is_file())
        .any(|parent| declared_for_tests(&parse_rust_file(parent), module))
}

#[test]
fn windows_start_no_background_task_outside_the_allowlist() {
    let root = crate_dir("torchsnap-app").join("src/windows");
    let mut found = BTreeMap::new();
    for file in rust_files(&root) {
        if is_test_file_name(&file) || is_test_file(&file) {
            continue;
        }
        let sites = background_spawn_sites(&parse_rust_file(&file));
        if sites > 0 {
            let relative = file.strip_prefix(&root).expect("under src/windows");
            found.insert(relative.to_string_lossy().into_owned(), sites);
        }
    }
    let allowed: BTreeMap<String, usize> = BACKGROUND_ALLOWLIST
        .iter()
        .map(|(path, count, _)| ((*path).to_owned(), *count))
        .collect();
    assert_eq!(found, allowed);
}

// =========================================================
// Rule: no test module is written inline
// =========================================================

/// Finds the modules with a body that build on a test build only, as the
/// 1-based line of their cfg attribute. Further attributes may sit
/// between the cfg and the `mod`, and a module may sit in a function
/// body.
#[derive(Default)]
struct InlineTestModules(Vec<usize>);

impl<'ast> Visit<'ast> for InlineTestModules {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if module.content.is_some()
            && let Some(attr) = test_cfg_attr(&module.attrs)
        {
            self.0.push(line_of(attr.pound_token.span));
        }
        visit::visit_item_mod(self, module);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, |_, _| {});
    }
}

fn inline_test_modules(file: &syn::File) -> Vec<usize> {
    let mut modules = InlineTestModules::default();
    modules.visit_file(file);
    modules.0
}

/// The `src` directories of the crates under `crates/`, `gadgets/` and
/// `tools/`.
fn all_src_dirs() -> Vec<PathBuf> {
    ["crates", "gadgets", "tools"]
        .iter()
        .filter_map(|group| std::fs::read_dir(workspace_root().join(group)).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.path().join("src"))
        .filter(|src| src.is_dir())
        .collect()
}

#[test]
fn no_production_file_writes_a_test_module_inline() {
    let root = workspace_root();
    let offenders: Vec<String> = all_src_dirs()
        .iter()
        .flat_map(|src| rust_files(src))
        .filter(|file| !is_test_file_name(file))
        .flat_map(|file| {
            let relative = file.strip_prefix(&root).unwrap_or(&file).to_owned();
            inline_test_modules(&parse_rust_file(&file))
                .into_iter()
                .map(move |line| format!("{}:{line}", relative.display()))
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

// =========================================================
// Planted violations
// =========================================================

mod planted {
    use super::*;

    fn graph(edges: &[(&str, &str)]) -> Graph {
        let mut graph = Graph::new();
        for (from, to) in edges {
            graph
                .entry((*from).to_owned())
                .or_default()
                .insert((*to).to_owned());
            graph.entry((*to).to_owned()).or_default();
        }
        graph
    }

    #[test]
    fn an_inline_test_module_is_caught_in_each_cfg_form() {
        for cfg in [
            "#[cfg(test)]",
            "#[cfg(all(test, feature = \"visual-tests\"))]",
            "#[cfg(all(feature = \"visual-tests\", test))]",
            "#[cfg(any(test, feature = \"test-support\"))]",
        ] {
            let text = format!("fn work() {{}}\n{cfg}\nmod tests {{\n}}\n");
            assert_eq!(inline_test_modules(&snippet(&text)), [2], "{cfg}");
        }
    }

    #[test]
    fn an_inline_test_module_behind_more_attributes_or_with_visibility_is_caught() {
        let text = "#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod helpers {\n}\n";
        assert_eq!(inline_test_modules(&snippet(text)), [1]);
    }

    #[test]
    fn an_inline_test_module_in_a_function_or_a_macro_body_is_caught() {
        let in_function = "fn work() {\n    #[cfg(test)]\n    mod tests {\n    }\n}\n";
        assert_eq!(inline_test_modules(&snippet(in_function)), [2]);
        let in_macro = "gated! {\n    #[cfg(test)]\n    mod tests {\n    }\n}\n";
        assert_eq!(inline_test_modules(&snippet(in_macro)), [2]);
    }

    #[test]
    fn a_test_module_named_in_a_comment_or_a_string_is_not_one() {
        let text = "// #[cfg(test)]\n// mod tests {\nfn text() -> &'static str {\n    \"#[cfg(test)] mod tests {}\"\n}\n";
        assert!(inline_test_modules(&snippet(text)).is_empty());
    }

    #[test]
    fn an_any_cfg_with_a_production_operand_is_not_a_test_cfg() {
        for cfg in [
            "#[cfg(any(test, target_os = \"macos\"))]",
            "#[cfg(any(test, feature = \"test-support\", target_os = \"macos\"))]",
        ] {
            let text = format!("{cfg}\nmod hotkey_ledger {{\n}}\n");
            assert!(inline_test_modules(&snippet(&text)).is_empty(), "{cfg}");
        }
    }

    #[test]
    fn a_test_module_declared_as_a_file_passes() {
        let text = "#[cfg(test)]\n#[path = \"view_tests.rs\"]\nmod tests;\n";
        assert!(inline_test_modules(&snippet(text)).is_empty());
    }

    #[test]
    fn a_module_that_is_not_gated_on_test_passes() {
        let text = "#[cfg(not(test))]\nmod live {\n}\n";
        assert!(inline_test_modules(&snippet(text)).is_empty());
    }

    #[test]
    fn a_test_gated_helper_function_passes() {
        let text = "#[cfg(test)]\nfn helper() {\n}\n#[cfg(test)]\nuse std::fmt;\n";
        assert!(inline_test_modules(&snippet(text)).is_empty());
    }

    #[test]
    fn a_screenshot_module_gated_only_by_test_is_caught() {
        let text = "pub mod results;\n#[cfg(test)]\nmod screenshots;\n";
        assert_eq!(ungated_screenshot_modules(&snippet(text)), [3]);
    }

    #[test]
    fn a_screenshot_module_without_any_attribute_or_with_visibility_is_caught() {
        assert_eq!(
            ungated_screenshot_modules(&snippet("mod screenshots;\n")),
            [1]
        );
        assert_eq!(
            ungated_screenshot_modules(&snippet("pub(crate) mod screenshots;\n")),
            [1]
        );
    }

    #[test]
    fn a_screenshot_module_behind_the_visual_tests_feature_passes() {
        for gate in [
            "#[cfg(all(test, feature = \"visual-tests\"))]",
            "#[cfg(all(feature = \"visual-tests\", test))]",
        ] {
            let text = format!("{gate}\nmod screenshots;\n");
            assert!(
                ungated_screenshot_modules(&snippet(&text)).is_empty(),
                "{gate}"
            );
        }
    }

    /// The model crate is shared by the host and every gadget, which
    /// build it for `wasm32-wasip2`: it may depend on no other crate of
    /// the workspace and on no GPUI crate.
    #[test]
    fn the_model_crate_depending_on_core_the_ui_crate_or_gpui_is_caught() {
        let graph = graph(&[
            ("torchsnap-gadget-ui", "torchsnap-core"),
            ("torchsnap-gadget-ui", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = dependency_violations(&graph, CRATE_RULES);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-gadget-ui depends on gpui (banned: gpui*)",
                "torchsnap-gadget-ui depends on torchsnap-core (banned: torchsnap-*)",
            ]
        );
    }

    #[test]
    fn the_sql_rules_crate_depending_on_core_or_gpui_is_caught() {
        let graph = graph(&[
            ("torchsnap-gadget-sql", "torchsnap-core"),
            ("torchsnap-gadget-sql", "torchsnap-gadget-ui"),
            ("torchsnap-gadget-sql", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = dependency_violations(&graph, CRATE_RULES);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-gadget-sql depends on gpui (banned: gpui*)",
                "torchsnap-gadget-sql depends on torchsnap-core (banned: torchsnap-core)",
            ]
        );
    }

    #[test]
    fn the_manifest_rules_crate_depending_on_core_or_gpui_is_caught() {
        let graph = graph(&[
            ("torchsnap-gadget-manifest", "torchsnap-core"),
            ("torchsnap-gadget-manifest", "torchsnap-gadget-ui"),
            ("torchsnap-gadget-manifest", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = dependency_violations(&graph, CRATE_RULES);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-gadget-manifest depends on gpui (banned: gpui*)",
                "torchsnap-gadget-manifest depends on torchsnap-core (banned: torchsnap-*)",
                "torchsnap-gadget-manifest depends on torchsnap-gadget-ui (banned: torchsnap-*)",
            ]
        );
    }

    #[test]
    fn a_transitive_gpui_dependency_of_core_is_caught() {
        let graph = graph(&[("torchsnap-core", "helper"), ("helper", "gpui_macos")]);
        let violations = dependency_violations(&graph, CRATE_RULES);
        assert_eq!(
            violations,
            ["torchsnap-core depends on gpui_macos (banned: gpui*)"]
        );
    }

    #[test]
    fn a_normal_dependency_with_test_support_is_caught() {
        let manifest = "[dependencies]\ngpui = { workspace = true, features = [\"test-support\"] }\n\n[dev-dependencies]\ngpui = { workspace = true, features = [\"test-support\"] }\n";
        assert_eq!(test_support_violations("planted", manifest).len(), 1);
    }

    #[test]
    fn a_default_feature_with_the_screenshot_renderer_is_caught() {
        let manifest = "[features]\ndefault = [\"window-screenshot\"]\nwindow-screenshot = [\"gpui/test-support\"]\n";
        assert_eq!(test_support_violations("planted", manifest).len(), 1);
    }

    #[test]
    fn test_support_behind_a_named_feature_and_in_dev_dependencies_passes() {
        let manifest = "[features]\ntest-support = [\"gpui/test-support\"]\n\n[dependencies]\ngpui = \"1\"\n\n[dev-dependencies]\ngpui = { features = [\"test-support\"] }\n";
        assert!(test_support_violations("planted", manifest).is_empty());
    }

    #[test]
    fn platform_depending_on_core_is_caught() {
        let graph = graph(&[("torchsnap-platform", "torchsnap-core")]);
        assert_eq!(dependency_violations(&graph, CRATE_RULES).len(), 1);
    }

    #[test]
    fn objc2_is_banned_for_ui_directly_but_not_through_gpui() {
        let through_gpui = graph(&[("torchsnap-ui", "gpui"), ("gpui", "objc2")]);
        assert!(dependency_violations(&through_gpui, CRATE_RULES).is_empty());
        let direct = graph(&[("torchsnap-app", "objc2-app-kit")]);
        assert_eq!(
            dependency_violations(&direct, CRATE_RULES),
            ["torchsnap-app depends directly on objc2-app-kit (banned: objc2*)"]
        );
    }

    #[test]
    fn ui_depending_on_another_torchsnap_crate_is_caught() {
        let graph = graph(&[("torchsnap-ui", "torchsnap-core")]);
        assert_eq!(dependency_violations(&graph, CRATE_RULES).len(), 1);
    }

    /// Core and the ui crate both use the Markdown crate, so it may use
    /// neither them nor GPUI.
    #[test]
    fn the_markdown_crate_depending_on_gpui_or_another_torchsnap_crate_is_caught() {
        let graph = graph(&[
            ("torchsnap-markdown", "torchsnap-gadget-ui"),
            ("torchsnap-markdown", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = crate_rule_violations(&graph);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-markdown depends on gpui (banned: gpui*)",
                "torchsnap-markdown depends on torchsnap-gadget-ui (banned: torchsnap-*)",
            ]
        );
    }

    #[test]
    fn ui_may_depend_on_the_markdown_crate() {
        let graph = graph(&[("torchsnap-ui", "torchsnap-markdown")]);
        assert!(crate_rule_violations(&graph).is_empty());
    }

    #[test]
    fn ui_depending_on_the_model_crate_is_caught() {
        let graph = graph(&[("torchsnap-ui", "torchsnap-gadget-ui")]);
        assert_eq!(
            crate_rule_violations(&graph),
            ["torchsnap-ui depends on torchsnap-gadget-ui (banned: torchsnap-gadget-ui)"]
        );
    }

    /// The named bans do not catch a crate they do not name, so a new
    /// `torchsnap-*` crate fails until it is sorted into the bans or into
    /// `UI_MAY_USE`, whether the ui crate uses it or not.
    #[test]
    fn a_new_torchsnap_crate_fails_until_the_ui_rule_names_it() {
        // The rule of the SQL rules crate names its bans too.
        let gaps = [
            "torchsnap-foo is neither banned for torchsnap-gadget-sql nor in SQL_RULES_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-gadget-tool nor in GADGET_TOOL_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-ui nor in UI_MAY_USE",
        ];
        for user in ["torchsnap-ui", "torchsnap-app"] {
            let mut violations = crate_rule_violations(&graph(&[(user, "torchsnap-foo")]));
            violations.sort();
            assert_eq!(violations, gaps, "used by {user}");
        }
    }

    /// The rule of the SQL rules crate names its bans as well, so a new
    /// `torchsnap-*` crate fails until it is banned there or put into
    /// `SQL_RULES_MAY_USE`.
    #[test]
    fn a_new_torchsnap_crate_fails_until_the_sql_rules_crate_s_rule_names_it() {
        let graph = graph(&[("torchsnap-core", "torchsnap-foo")]);
        let mut violations = crate_rule_violations(&graph);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-foo is neither banned for torchsnap-gadget-sql nor in SQL_RULES_MAY_USE",
                "torchsnap-foo is neither banned for torchsnap-gadget-tool nor in GADGET_TOOL_MAY_USE",
                "torchsnap-foo is neither banned for torchsnap-ui nor in UI_MAY_USE",
            ]
        );
    }

    /// The author tool may take the manifest rules and nothing else of the
    /// product.
    #[test]
    fn the_author_tool_may_use_the_manifest_rules_only() {
        let allowed = graph(&[("torchsnap-gadget-tool", "torchsnap-gadget-manifest")]);
        assert!(crate_rule_violations(&allowed).is_empty());
        let banned = graph(&[("torchsnap-gadget-tool", "torchsnap-core")]);
        assert_eq!(
            crate_rule_violations(&banned),
            ["torchsnap-gadget-tool depends on torchsnap-core (banned: torchsnap-core)"]
        );
    }

    #[test]
    fn a_window_naming_another_window_is_caught() {
        let windows = ["launcher".to_owned(), "settings".to_owned()];
        let violations = |text: &str| window_violations("settings", &windows, &snippet(text));
        assert_eq!(
            violations("use crate::windows::launcher::Launcher;"),
            ["1: windows::launcher"]
        );
        assert_eq!(
            violations("use super::super::launcher::x;"),
            ["1: super::super::launcher"]
        );
        assert_eq!(
            violations("fn open() {\n    crate::windows::launcher::open();\n}"),
            ["2: windows::launcher"]
        );
        assert!(
            window_violations(
                "launcher",
                &windows,
                &snippet("use crate::windows::launcher::x;")
            )
            .is_empty()
        );
    }

    /// The text rule missed a name inside a `use` group and took a window
    /// named like the start of another for it.
    #[test]
    fn a_window_in_a_use_group_is_caught_and_a_longer_name_is_not_taken_for_it() {
        let windows = [
            "launcher".to_owned(),
            "launcher_parts".to_owned(),
            "settings".to_owned(),
        ];
        let violations = |text: &str| window_violations("settings", &windows, &snippet(text));
        assert_eq!(
            violations("use crate::windows::{launcher::X, settings::Y};"),
            ["1: windows::launcher"]
        );
        assert_eq!(
            violations("use crate::windows::launcher_parts::X;"),
            ["1: windows::launcher_parts"]
        );
    }

    #[test]
    fn a_window_naming_the_adapters_or_the_bridge_is_caught() {
        let windows = ["launcher".to_owned()];
        let violations = |text: &str| window_violations("launcher", &windows, &snippet(text));
        assert_eq!(
            violations("use crate::bridge::main_thread::MainThread;"),
            ["1: crate::bridge"]
        );
        assert_eq!(
            violations("use crate::adapters::core;"),
            ["1: crate::adapters"]
        );
        assert_eq!(
            violations("fn f() {\n    log::info!(\"{}\", crate::bridge::busy());\n}"),
            ["2: crate::bridge"]
        );
        assert_eq!(
            violations("odd! { => crate::adapters::core }"),
            ["0: crate::adapters"]
        );
    }

    /// A comment, a doc link or a string that names a path is no path.
    #[test]
    fn a_path_in_a_comment_a_doc_link_or_a_string_is_no_import() {
        let windows = ["launcher".to_owned(), "settings".to_owned()];
        let text = "/// See [`crate::bridge::MainThread`].\n\
                    // crate::adapters::core\n\
                    fn name() -> &'static str {\n    \"crate::windows::launcher\"\n}\n";
        assert!(window_violations("settings", &windows, &snippet(text)).is_empty());
        assert!(shared_violations(&snippet(text)).is_empty());
    }

    #[test]
    fn shared_naming_a_window_the_adapters_or_the_bridge_is_caught() {
        assert_eq!(
            shared_violations(&snippet("use crate::windows::launcher::Launcher;")),
            ["1: crate::windows"]
        );
        assert_eq!(
            shared_violations(&snippet("use crate::{adapters::core, shared::Row};")),
            ["1: crate::adapters"]
        );
        assert_eq!(
            shared_violations(&snippet("use crate::bridge::call;")),
            ["1: crate::bridge"]
        );
        assert!(shared_violations(&snippet("use crate::shared::Row;")).is_empty());
    }

    #[test]
    fn a_re_export_of_any_visibility_is_caught() {
        for re_export in [
            "pub use a::b;",
            "pub(crate) use a::b;",
            "pub(super) use a::*;",
        ] {
            assert_eq!(
                re_exports(&snippet(&format!("mod a {{}}\n{re_export}\n"))),
                [2]
            );
        }
        assert!(re_exports(&snippet("use a::b;\n// pub use c::d;\n")).is_empty());
    }

    #[test]
    fn a_window_root_call_is_found_but_a_bare_div_and_a_comment_are_not() {
        let root = |text: &str| starts_from_window_root(&[snippet(text)]);
        assert!(root("fn view() {\n    theme::window_root(cx);\n}"));
        assert!(root("fn view() {\n    window_root(cx);\n}"));
        assert!(root(
            "fn view() {\n    let rows = vec![window_root(cx)];\n}"
        ));
        assert!(root("odd! { => window_root(cx) }"));
        assert!(!root("fn view() {\n    div();\n}"));
        assert!(!root(
            "// window_root(cx)\nfn view() {\n    let f = window_root;\n}"
        ));
    }

    #[test]
    fn a_background_task_of_either_spelling_is_counted_over_line_breaks() {
        let code = "fn start(cx: &mut App) {\n\
                    cx.background_spawn(async move { a() });\n\
                    cx.background_executor()\n    .spawn(async move { b() });\n\
                    cx.background_executor().timer(delay);\n\
                    }";
        assert_eq!(background_spawn_sites(&snippet(code)), 2);
    }

    #[test]
    fn a_background_task_started_as_a_function_call_is_counted() {
        let code = "fn start(cx: &mut App) {\n    App::background_spawn(cx, task);\n}";
        assert_eq!(background_spawn_sites(&snippet(code)), 1);
    }

    #[test]
    fn a_comment_or_a_string_that_names_a_background_task_is_not_counted() {
        let code = "/// Runs on `cx.background_spawn(` once.\n\
                    // background_executor().spawn(x)\n\
                    fn text() -> &'static str {\n    \"cx.background_spawn(x)\"\n}\n";
        assert_eq!(background_spawn_sites(&snippet(code)), 0);
    }

    #[test]
    fn a_background_task_in_a_macro_body_is_counted() {
        let as_arguments =
            "fn start(cx: &mut App) {\n    log::info!(\"{:?}\", cx.background_spawn(x));\n}";
        assert_eq!(background_spawn_sites(&snippet(as_arguments)), 1);
        let as_tokens = "fn start(cx: &mut App) {\n    odd! { => cx.background_spawn(x); cx.background_executor().spawn(y) }\n}";
        assert_eq!(background_spawn_sites(&snippet(as_tokens)), 2);
    }

    #[test]
    fn a_test_file_is_known_by_its_name() {
        for name in ["tests.rs", "view_tests.rs", "src/shell/registry_tests.rs"] {
            assert!(is_test_file_name(Path::new(name)), "{name}");
        }
        for name in ["view.rs", "tests_view.rs", "contests.rs", "tests/mod.rs"] {
            assert!(!is_test_file_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_file_counts_as_a_test_file_only_when_its_parent_declares_it_for_tests() {
        let declared = snippet("#[cfg(test)]\nmod tests;\nmod body;\n");
        assert!(declared_for_tests(&declared, "tests"));
        assert!(!declared_for_tests(&declared, "body"));
        assert!(!declared_for_tests(&snippet("mod tests;\n"), "tests"));
        let between = snippet("#[cfg(test)]\n#[path = \"x.rs\"]\npub(crate) mod tests;\n");
        assert!(declared_for_tests(&between, "tests"));
        let inline = snippet("#[cfg(test)]\nmod tests {\n}\n");
        assert!(!declared_for_tests(&inline, "tests"));
    }

    #[test]
    fn a_selectable_text_type_is_caught_in_every_form_and_a_longer_name_is_not() {
        for definition in [
            "pub struct SelectableText {}",
            "enum SelectableText {}",
            "union SelectableText { a: u8 }",
            "type SelectableText = String;",
            "trait SelectableText {}",
        ] {
            let text = format!("fn work() {{}}\n{definition}\n");
            assert_eq!(
                selectable_text_definitions(&snippet(&text)),
                [2],
                "{definition}"
            );
        }
        let nested = "fn work() {\n    struct SelectableText;\n}\n";
        assert_eq!(selectable_text_definitions(&snippet(nested)), [2]);
        let in_macro = "gen! {\n    struct SelectableText;\n}\n";
        assert_eq!(selectable_text_definitions(&snippet(in_macro)), [2]);
    }

    #[test]
    fn selectable_text_in_a_comment_a_string_or_a_longer_name_is_not_a_definition() {
        let text = "// struct SelectableText;\n\
                    struct SelectableTextRun;\n\
                    fn text() -> &'static str {\n    \"struct SelectableText\"\n}\n";
        assert!(selectable_text_definitions(&snippet(text)).is_empty());
    }

    #[test]
    fn a_quoted_system_font_name_is_caught_and_the_word_in_prose_is_not() {
        let font = |text: &str| system_font_names(&snippet(text));
        assert_eq!(font("fn f() {\n    gpui::font(\"Menlo\");\n}"), [2]);
        assert_eq!(
            font("fn f() {\n    let name = format!(\"{}\", \"Menlo\");\n}"),
            [2]
        );
        assert_eq!(font("odd! { => font(\"Menlo\") }"), [1]);
        assert!(font("// not the system font \"Menlo\"\nfn f() {}").is_empty());
        assert!(font("fn f() {\n    let words = \"Menlo Bold\";\n}").is_empty());
    }

    #[test]
    fn an_order_out_is_caught_as_a_call_a_selector_and_inside_a_macro() {
        let names = |text: &str| order_out_names(&snippet(text));
        assert_eq!(names("fn f() {\n    window.orderOut(None);\n}"), [2]);
        assert_eq!(names("fn f() {\n    let s = \"orderOut:\";\n}"), [2]);
        assert_eq!(
            names("fn f() {\n    msg_send![window, orderOut: nil];\n}"),
            [2]
        );
        assert_eq!(names("fn f() {\n    let s = sel!(orderOut:);\n}"), [2]);
        assert!(names("// window.orderOut(None)\nfn f() {}").is_empty());
        assert!(names("fn f() {\n    window.order_front();\n}").is_empty());
    }

    #[test]
    fn a_source_with_a_header_passes_and_one_without_is_caught() {
        assert!(!has_mpl_header("//! A module without its header.\n"));
        assert!(has_mpl_header(
            "#!/usr/bin/env run-cargo-script\n\
             // This Source Code Form is subject to the terms of the Mozilla Public\n\
             // License, v. 2.0. If a copy of the MPL was not distributed with this\n\
             // file, You can obtain one at https://mozilla.org/MPL/2.0/.\n"
        ));
    }

    #[test]
    fn terminal_prints_are_found_but_comments_and_names_are_not() {
        let prints = |text: &str| prints_to_a_terminal(&snippet(text));
        assert!(prints("fn f() {\n    eprintln!(\"x\");\n}"));
        assert!(prints("fn f() {\n    println!(\"x\")\n}"));
        assert!(prints("fn f() {\n    print!(\"x\");\n}"));
        assert!(prints("fn f() {\n    eprint!(\"x\");\n}"));
        assert!(prints("fn f() {\n    let v = dbg!(x);\n}"));
        assert!(prints("fn f() {\n    std::println!(\"x\");\n}"));
        assert!(prints("fn f() {\n    log::info!(\"{:?}\", dbg!(x));\n}"));
        assert!(prints(
            "macro_rules! shout {\n    () => {\n        println!(\"x\")\n    };\n}"
        ));
        assert!(!prints("// eprintln!(\"x\")\nfn f() {}"));
        assert!(!prints("fn f() {\n    let s = \"println!(x)\";\n}"));
        assert!(!prints("fn f() {\n    log::error!(\"x\");\n}"));
        assert!(!prints("fn f() {\n    my_println!(\"x\");\n}"));
    }

    #[test]
    fn a_product_word_in_the_ui_crate_is_caught_but_part_of_a_word_is_not() {
        assert_eq!(product_word_lines("// the launcher opens it").len(), 1);
        assert_eq!(product_word_lines("//! Torchsnap's components").len(), 1);
        assert_eq!(product_word_lines("// ported from React").len(), 1);
        assert_eq!(product_word_lines("// the Gadgets page").len(), 1);
        assert!(product_word_lines("// the strip reacts to the pointer").is_empty());
    }

    #[test]
    fn a_product_word_in_code_is_caught_in_a_name_a_string_and_a_macro_body() {
        let lines = |text: &str| product_word_lines(text);
        assert_eq!(
            lines("fn open(gadget_id: u8) {}"),
            ["1: fn open(gadget_id: u8) {}"]
        );
        assert_eq!(
            lines("fn f() {\n    let label = \"Open the launcher\";\n}"),
            ["2: let label = \"Open the launcher\";"]
        );
        assert_eq!(lines("odd! { => gadget() }"), ["1: odd! { => gadget() }"]);
        assert!(lines("fn open(id: u8) {\n    let label = \"Open\";\n}").is_empty());
    }

    #[test]
    fn a_product_word_in_a_block_comment_is_caught_on_its_own_line() {
        let text = "/* first\n   the launcher\n   last */\nfn f() {}";
        assert_eq!(product_word_lines(text), ["2: the launcher"]);
    }

    /// The ui crate names the crates of `UI_MAY_USE` in its imports, and
    /// only those names are exempt.
    #[test]
    fn a_crate_the_ui_crate_may_use_is_no_product_word() {
        assert!(product_word_lines("use torchsnap_markdown::{Block, Document};").is_empty());
        assert!(product_word_lines("//! Draws a [`torchsnap_markdown::Document`].").is_empty());
        assert_eq!(product_word_lines("use torchsnap_core::icons;").len(), 1);
        assert_eq!(
            product_word_lines("use torchsnap_markdown::parse; // the launcher").len(),
            1
        );
    }

    #[test]
    fn a_comment_marker_in_a_literal_starts_no_comment() {
        let comments = |text: &str| -> Vec<String> {
            comment_lines(text)
                .into_iter()
                .map(|(_, text)| text)
                .collect()
        };
        assert_eq!(comments("let a = \"// no\"; // yes"), ["// yes"]);
        assert_eq!(
            comments("let a = \"say \\\"// no\\\"\"; // yes"),
            ["// yes"]
        );
        assert_eq!(
            comments("let a = r#\"// no \" // still no\"#; // yes"),
            ["// yes"]
        );
        assert_eq!(comments("let a = br\"// no\"; // yes"), ["// yes"]);
        assert_eq!(comments("let a = r\"\\\"; // yes"), ["// yes"]);
        assert_eq!(comments("let a = '\"'; // yes"), ["// yes"]);
        assert_eq!(comments("let a = '\\''; // yes"), ["// yes"]);
        assert_eq!(comments("fn f<'a>(x: &'a str) {} // yes"), ["// yes"]);
        assert_eq!(
            comments("/* a /* nested */ still */ code // yes"),
            ["/* a /* nested */ still */", "// yes"]
        );
        assert_eq!(comments("/// doc\n//! inner"), ["/// doc", "//! inner"]);
    }

    #[test]
    fn comment_lines_know_their_line_numbers() {
        let text = "let a = \"two\nlines\"; // third\n/* fourth\nfifth */\n// sixth\n";
        let lines: Vec<usize> = comment_lines(text)
            .into_iter()
            .map(|(line, _)| line)
            .collect();
        assert_eq!(lines, [2, 3, 4, 5]);
    }

    #[test]
    fn shared_naming_a_port_or_model_is_caught() {
        assert!(names_the_domain(&snippet(
            "use crate::ports::launcher::Action;"
        )));
        assert!(names_the_domain(&snippet(
            "use crate::models::gadgets::GadgetsModel;"
        )));
        assert!(names_the_domain(&snippet(
            "use crate::{models::gadgets::GadgetsModel};"
        )));
        assert!(names_the_domain(&snippet(
            "fn f() -> crate::ports::launcher::Action {\n    todo()\n}"
        )));
        assert!(!names_the_domain(&snippet("use crate::shared::Row;")));
        assert!(!names_the_domain(&snippet(
            "/// See [`crate::models::gadgets`].\nfn f() {}"
        )));
    }

    #[test]
    fn a_port_naming_gpui_or_the_ui_crate_is_caught() {
        assert!(names_a_ui_type(&snippet("use gpui::RenderImage;")));
        assert!(names_a_ui_type(&snippet("use gpui_platform::current;")));
        assert!(names_a_ui_type(&snippet(
            "use torchsnap_ui::theme::Colors;"
        )));
        assert!(!names_a_ui_type(&snippet(
            "use torchsnap_core::icons::IconCache;"
        )));
        assert!(!names_a_ui_type(&snippet(
            "// gpui is not named here\nfn f() {}"
        )));
    }

    #[test]
    fn raw_sizes_count_numbers_but_not_names() {
        let text = "fn f() {\n    div().text_size(px(12.)).rounded(px(4.)).text_size(px(SIZE)).rounded(px(r));\n}";
        assert_eq!(raw_size_sites(&snippet(text)), 2);
    }

    #[test]
    fn a_raw_size_is_counted_over_line_breaks_and_in_a_macro_body() {
        let split = "fn f() {\n    div()\n        .text_size(\n            px(12.),\n        );\n}";
        assert_eq!(raw_size_sites(&snippet(split)), 1);
        let in_arguments = "fn f() {\n    let row = vec![div().text_size(px(9.))];\n}";
        assert_eq!(raw_size_sites(&snippet(in_arguments)), 1);
        let in_tokens = "fn f() {\n    odd! { => div().rounded(px(3.)) }\n}";
        assert_eq!(raw_size_sites(&snippet(in_tokens)), 1);
    }

    #[test]
    fn a_size_that_starts_with_a_number_is_raw_and_one_that_does_not_is_not() {
        let raw = "fn f() {\n    div().text_size(px(12. * scale));\n}";
        assert_eq!(raw_size_sites(&snippet(raw)), 1);
        let named = "fn f() {\n    div().text_size(px(scale * 12.)).rounded(px(-1.));\n}";
        assert_eq!(raw_size_sites(&snippet(named)), 0);
    }

    #[test]
    fn a_comment_or_a_string_that_names_a_raw_size_is_not_counted() {
        let text =
            "// .text_size(px(12.))\nfn text() -> &'static str {\n    \"rounded(px(3.))\"\n}\n";
        assert_eq!(raw_size_sites(&snippet(text)), 0);
    }
}
