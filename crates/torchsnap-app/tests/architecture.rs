// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules of ADR 0073 that the compiler does not enforce: which crate
//! may depend on which, which module of the app may name which, and a few
//! source-wide bans.
//!
//! The source rules read text. A string match can be fooled by a
//! re-export, so `windows/mod.rs` declares the window modules and
//! re-exports nothing. Each rule is a function over plain data, and the
//! `planted` tests at the end feed it a violation to show it fires.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn crate_dir(name: &str) -> PathBuf {
    workspace_root().join("crates").join(name)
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

/// Table 4.1 of the architecture. `gpui` itself depends on `objc2`, so
/// `objc2` is banned only as a direct dependency.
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
    CrateRule {
        name: "torchsnap-ui",
        transitive_bans: &["tauri*", "torchsnap-*"],
        direct_bans: &["objc2*"],
    },
    CrateRule {
        name: "torchsnap-app",
        transitive_bans: &["tauri*"],
        direct_bans: &["objc2*"],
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
        let violations = dependency_violations(&graph, CRATE_RULES);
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
    for name in [
        "torchsnap-core",
        "torchsnap-platform",
        "torchsnap-ui",
        "torchsnap-app",
    ] {
        let manifest = read(&crate_dir(name).join("Cargo.toml"));
        let violations = test_support_violations(name, &manifest);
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

/// Names in `text`, a file of the window `window`, that reach another
/// window, the adapters or the bridge.
fn window_violations(window: &str, windows: &[String], text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for other in windows.iter().filter(|other| other.as_str() != window) {
        for pattern in [
            format!("windows::{other}"),
            format!("super::super::{other}"),
        ] {
            if text.contains(&pattern) {
                found.push(pattern);
            }
        }
    }
    for pattern in ["crate::adapters", "crate::bridge"] {
        if text.contains(pattern) {
            found.push(pattern.to_owned());
        }
    }
    found
}

fn shared_violations(text: &str) -> Vec<String> {
    ["crate::windows", "crate::adapters", "crate::bridge"]
        .into_iter()
        .filter(|pattern| text.contains(pattern))
        .map(str::to_owned)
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
            for found in window_violations(window, &windows, &read(&file)) {
                violations.push(format!("{}: {found}", file.display()));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn shared_imports_no_window_adapter_or_bridge() {
    let mut violations = Vec::new();
    for file in rust_files(&crate_dir("torchsnap-app").join("src/shared")) {
        for found in shared_violations(&read(&file)) {
            violations.push(format!("{}: {found}", file.display()));
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn windows_mod_re_exports_nothing() {
    let text = read(&crate_dir("torchsnap-app").join("src/windows/mod.rs"));
    assert!(!text.contains("pub use"), "windows/mod.rs re-exports");
}

/// Whether the window directory's sources start the window from
/// `window_root`, which sets Inter as the text family. A root built from
/// a bare `div()` draws in the system font.
fn starts_from_window_root(sources: &[String]) -> bool {
    sources.iter().any(|text| text.contains("window_root("))
}

#[test]
fn every_window_starts_from_the_window_root() {
    let windows = window_names();
    let mut missing = Vec::new();
    for window in &windows {
        let dir = crate_dir("torchsnap-app").join("src/windows").join(window);
        let sources: Vec<String> = rust_files(&dir).iter().map(|file| read(file)).collect();
        if !starts_from_window_root(&sources) {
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

/// The one file allowed to call GPUI's `remove_window`.
const REGISTRY: &str = "src/shell/registry.rs";

fn calls_remove_window(text: &str) -> bool {
    text.contains(".remove_window()")
}

fn names_order_out(text: &str) -> bool {
    text.contains("orderOut")
}

fn defines_selectable_text(text: &str) -> bool {
    [
        "struct SelectableText",
        "enum SelectableText",
        "type SelectableText",
        "trait SelectableText",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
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

/// Whether the code (comments aside) writes to a terminal by macro.
/// Output goes through the `log` crate (ADR 0073, D19) so the console
/// and the logger's level rules see it.
fn prints_to_a_terminal(text: &str) -> bool {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .any(|line| {
            ["eprintln!", "println!", "eprint!", "print!", "dbg!"]
                .iter()
                .any(|mac| {
                    line.match_indices(mac).any(|(at, _)| {
                        // `println!` also ends `eprintln!`; compare the whole word.
                        !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    })
                })
        })
}

/// The single-instance guard runs before the logger is installed, so
/// its one `report` helper writes to stderr directly.
const PRE_LOGGER_PATHS: &[&str] = &["src/single_instance.rs"];

/// The Rust files of the four crates: sources, tests, examples, build
/// scripts and the core fixture crates.
fn all_crate_files() -> Vec<PathBuf> {
    [
        "torchsnap-core",
        "torchsnap-platform",
        "torchsnap-ui",
        "torchsnap-app",
    ]
    .iter()
    .flat_map(|name| rust_files(&crate_dir(name)))
    .collect()
}

#[test]
fn only_the_registry_removes_windows() {
    let app = crate_dir("torchsnap-app");
    let registry = app.join(REGISTRY);
    let offenders: Vec<PathBuf> = rust_files(&app.join("src"))
        .into_iter()
        .filter(|file| *file != registry && calls_remove_window(&read(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
    assert!(calls_remove_window(&read(&registry)));
}

#[test]
fn no_gpui_crate_orders_a_window_out() {
    let offenders: Vec<PathBuf> = ["torchsnap-platform", "torchsnap-ui", "torchsnap-app"]
        .iter()
        .flat_map(|name| rust_files(&crate_dir(name).join("src")))
        .filter(|file| names_order_out(&read(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn no_selectable_text_type_exists() {
    // This file names the type in its planted tests.
    let this_file = crate_dir("torchsnap-app").join("tests/architecture.rs");
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| *file != this_file && defines_selectable_text(&read(file)))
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
            let in_src = [
                "torchsnap-core",
                "torchsnap-platform",
                "torchsnap-ui",
                "torchsnap-app",
            ]
            .iter()
            .any(|name| file.starts_with(crate_dir(name).join("src")));
            let pre_logger = PRE_LOGGER_PATHS.iter().any(|path| *file == app.join(path));
            in_src && !pre_logger
        })
        .filter(|file| prints_to_a_terminal(&read(file)))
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

    #[test]
    fn a_window_naming_another_window_is_caught() {
        let windows = ["launcher".to_owned(), "settings".to_owned()];
        assert_eq!(
            window_violations(
                "settings",
                &windows,
                "use crate::windows::launcher::Launcher;"
            ),
            ["windows::launcher"]
        );
        assert_eq!(
            window_violations("settings", &windows, "use super::super::launcher::x;"),
            ["super::super::launcher"]
        );
        assert!(
            window_violations("launcher", &windows, "use crate::windows::launcher::x;").is_empty()
        );
    }

    #[test]
    fn a_window_naming_the_adapters_or_the_bridge_is_caught() {
        let windows = ["launcher".to_owned()];
        assert_eq!(
            window_violations(
                "launcher",
                &windows,
                "crate::bridge::main_thread::MainThread"
            ),
            ["crate::bridge"]
        );
        assert_eq!(
            window_violations("launcher", &windows, "use crate::adapters::core;"),
            ["crate::adapters"]
        );
    }

    #[test]
    fn shared_naming_a_window_is_caught() {
        assert_eq!(
            shared_violations("use crate::windows::launcher::Launcher;"),
            ["crate::windows"]
        );
    }

    #[test]
    fn the_source_bans_fire() {
        assert!(calls_remove_window("window.remove_window();"));
        assert!(names_order_out("window.orderOut(None);"));
        assert!(defines_selectable_text("pub struct SelectableText {"));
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
        assert!(prints_to_a_terminal("    eprintln!(\"x\");"));
        assert!(prints_to_a_terminal("println!(\"x\")"));
        assert!(prints_to_a_terminal("let v = dbg!(x);"));
        assert!(!prints_to_a_terminal("// eprintln!(\"x\")"));
        assert!(!prints_to_a_terminal("log::error!(\"x\")"));
        assert!(!prints_to_a_terminal("my_println!(\"x\")"));
    }
}
