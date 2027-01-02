// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which module of the app may name which.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::{Delimiter, Ident};
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ItemUse, Macro, Path as SynPath, UseTree, Visibility};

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
/// segments the source writes, and the app writes them from `crate::`.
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

/// The one module a window lends to the others: the pieces the launcher is
/// drawn from (ADR 138). Only the spelling from `crate::` counts.
const LAUNCHER_PARTS: &[&str] = &["crate", "windows", "launcher", "parts"];

/// The paths of `file`, a file of the window `window`, that reach
/// another window, the adapters or the bridge, as `line: path`.
fn window_violations(window: &str, windows: &[String], file: &syn::File) -> Vec<String> {
    let mut found = Vec::new();
    for (line, path) in paths_of(file) {
        let lent = path.len() >= LAUNCHER_PARTS.len()
            && has_run(&path[..LAUNCHER_PARTS.len()], LAUNCHER_PARTS);
        for other in windows.iter().filter(|other| other.as_str() != window) {
            if has_run(&path, &["windows", other]) && !lent {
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

/// The files of `src/shared` that name `crate::ports` or `crate::models`
/// outside their tests, each with the reason. The list may only shrink: a
/// new shared component takes plain data, as the ui crate's do.
const SHARED_DOMAIN_FILES: &[(&str, &str)] = &[
    ("icons.rs", "the cache is keyed by the port's entry icon"),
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

mod planted {
    use super::*;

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

    #[test]
    fn a_window_may_name_the_launcher_parts_and_nothing_else_of_the_launcher() {
        let windows = ["launcher".to_owned(), "welcome".to_owned()];
        let violations = |text: &str| window_violations("welcome", &windows, &snippet(text));
        for allowed in [
            "use crate::windows::launcher::parts::LauncherMascot;",
            "use crate::windows::launcher::parts::{mascot, search_row};",
            "use crate::windows::{launcher::parts::mascot::MascotPlacement};",
            "use crate::windows::launcher::parts::*;",
            "fn f() {\n    crate::windows::launcher::parts::search_row();\n}",
        ] {
            assert!(violations(allowed).is_empty(), "{allowed}");
        }
        for refused in [
            "use crate::windows::launcher::view::X;",
            "use crate::windows::launcher;",
            "use crate::windows::launcher::*;",
            "use crate::windows::launcher::{self, parts::X};",
            "use crate::windows::launcher::parts_of_another_kind::X;",
        ] {
            assert_eq!(violations(refused), ["1: windows::launcher"], "{refused}");
        }
        for refused in [
            "use super::super::launcher::view::X;",
            "use super::super::launcher::parts::X;",
        ] {
            assert_eq!(
                violations(refused),
                ["1: super::super::launcher"],
                "{refused}"
            );
        }
    }

    /// Only the launcher lends pieces: a `parts` module of another window
    /// stays its own.
    #[test]
    fn a_window_naming_the_parts_of_a_window_other_than_the_launcher_is_caught() {
        let windows = ["settings".to_owned(), "welcome".to_owned()];
        assert_eq!(
            window_violations(
                "welcome",
                &windows,
                &snippet("use crate::windows::settings::parts::X;")
            ),
            ["1: windows::settings"]
        );
    }

    /// The text rule missed a name inside a `use` group and took a window
    /// named like the start of another for it.
    #[test]
    fn a_window_in_a_use_group_is_caught_and_a_longer_name_is_not_taken_for_it() {
        let windows = [
            "launcher".to_owned(),
            "launcher_extra".to_owned(),
            "settings".to_owned(),
        ];
        let violations = |text: &str| window_violations("settings", &windows, &snippet(text));
        assert_eq!(
            violations("use crate::windows::{launcher::X, settings::Y};"),
            ["1: windows::launcher"]
        );
        assert_eq!(
            violations("use crate::windows::launcher_extra::X;"),
            ["1: windows::launcher_extra"]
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
            "use torchsnap_gadget_services::images::icons::IconCache;"
        )));
        assert!(!names_a_ui_type(&snippet(
            "// gpui is not named here\nfn f() {}"
        )));
    }
}
