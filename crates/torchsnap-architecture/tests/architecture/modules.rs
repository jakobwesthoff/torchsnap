// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rules about modules and test files.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Delimiter;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall, ItemMod, Macro};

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

mod planted {
    use super::*;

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
}
