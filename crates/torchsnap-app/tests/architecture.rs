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

/// The Rust files of the [`source_crate_dirs`]: sources, tests, examples,
/// build scripts and the core fixture crates.
fn all_crate_files() -> Vec<PathBuf> {
    source_crate_dirs()
        .iter()
        .flat_map(|dir| rust_files(dir))
        .collect()
}

#[test]
fn only_the_registry_removes_windows() {
    let app = crate_dir("torchsnap-app");
    let registry = app.join(REGISTRY);
    // The registry's tests call it too, from `registry_tests.rs`.
    let registry_tests = registry.with_file_name("registry_tests.rs");
    let offenders: Vec<PathBuf> = rust_files(&app.join("src"))
        .into_iter()
        .filter(|file| *file != registry && *file != registry_tests)
        .filter(|file| calls_remove_window(&read(file)))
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

/// A system font looked up by name makes a reference image depend on the
/// macOS that drew it. The text of the UI is set in embedded fonts.
fn names_a_system_font(text: &str) -> bool {
    text.contains("\"Menlo\"")
}

#[test]
fn no_source_names_a_system_font() {
    // This file names the font in its planted tests.
    let this_file = crate_dir("torchsnap-app").join("tests/architecture.rs");
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| *file != this_file && names_a_system_font(&read(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// The attribute that keeps a window's pixel-exact screenshot tests out
/// of `cargo test --workspace`: they run only from `just test-visual`.
const SCREENSHOT_GATE: &str = "#[cfg(all(test, feature = \"visual-tests\"))]";

/// The `mod screenshots;` declarations of `text` whose line above is not
/// the [`SCREENSHOT_GATE`], as 1-based line numbers.
fn ungated_screenshot_modules(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim() == "mod screenshots;")
        .filter(|(index, _)| {
            index
                .checked_sub(1)
                .is_none_or(|above| lines[above].trim() != SCREENSHOT_GATE)
        })
        .map(|(index, _)| index + 1)
        .collect()
}

#[test]
fn every_screenshot_module_of_the_app_sits_behind_the_visual_tests_feature() {
    let offenders: Vec<String> = rust_files(&crate_dir("torchsnap-app").join("src"))
        .into_iter()
        .flat_map(|file| {
            ungated_screenshot_modules(&read(&file))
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
        .filter(|file| prints_to_a_terminal(&read(file)))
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

/// The lines of `text` (a file that is not a test file) that hold a
/// product word as a whole word. The name of a crate in `UI_MAY_USE`, as
/// code spells it (`torchsnap_markdown`), does not count.
fn product_word_lines(text: &str) -> Vec<String> {
    let allowed: Vec<String> = UI_MAY_USE
        .iter()
        .map(|name| name.replace('-', "_"))
        .collect();
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            let line = allowed
                .iter()
                .fold((*line).to_owned(), |line, name| line.replace(name, ""));
            line.split(|c: char| !c.is_ascii_alphabetic())
                .any(|word| PRODUCT_WORDS.contains(&word.to_ascii_lowercase().as_str()))
        })
        .map(|(index, line)| format!("{}: {}", index + 1, line.trim()))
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

fn names_the_domain(text: &str) -> bool {
    text.contains("crate::ports") || text.contains("crate::models")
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
        if names_the_domain(&read(&file)) && !allowed {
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
            names_the_domain(&read(&shared.join(name))),
            "{name} no longer names a port or model, so it leaves the list ({reason})"
        );
    }
}

// =========================================================
// Rule: ports take plain data
// =========================================================

fn names_a_ui_type(text: &str) -> bool {
    text.contains("torchsnap_ui") || text.contains("gpui")
}

#[test]
fn ports_name_neither_the_ui_crate_nor_gpui() {
    let offenders: Vec<_> = rust_files(&crate_dir("torchsnap-app").join("src/ports"))
        .into_iter()
        .filter(|file| !is_test_file_name(file))
        .filter(|file| names_a_ui_type(&read(file)))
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
/// not count. The earlier count of 47 skipped every line after a
/// `#[cfg(test)]` line followed by `mod tests;`, which hid 13 sites of
/// production code, 11 of them in `welcome/mod.rs`.
const RAW_SIZE_CEILING: usize = 60;

fn raw_size_sites(text: &str) -> usize {
    ["text_size(px(", "rounded(px("]
        .iter()
        .map(|pattern| {
            text.match_indices(pattern)
                .filter(|(at, _)| {
                    text[at + pattern.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_digit())
                })
                .count()
        })
        .sum()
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
            let count = raw_size_sites(&read(&file));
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

/// The ways a window starts a task on GPUI's background executor.
/// GPUI's macOS dispatcher does not catch a panic in such a task, so a
/// port call that can run gadget code or hand a link or a path to the
/// platform's opener goes through a model onto core's blocking pool, and
/// one that decodes bytes a gadget supplied onto the image pool (ADR 0102,
/// ADR 0106).
const BACKGROUND_SPAWNS: [&str; 2] = ["background_spawn(", "background_executor().spawn("];

/// The files of `src/windows` that may start one, each with how many and
/// why. A new one in a listed file fails the count too.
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

/// How many background tasks the code of `text` starts. Comments do not
/// count, and a call split over lines does.
fn background_spawn_sites(text: &str) -> usize {
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect();
    BACKGROUND_SPAWNS
        .iter()
        .map(|pattern| code.matches(pattern).count())
        .sum()
}

/// Whether `parent`, the text of the module file that holds the file
/// `module`, declares it right after `#[cfg(test)]`.
fn declared_for_tests(parent: &str, module: &str) -> bool {
    let lines: Vec<&str> = parent.lines().collect();
    lines.iter().enumerate().any(|(index, line)| {
        line.trim() == "#[cfg(test)]"
            && lines.get(index + 1).is_some_and(|next| {
                let next = next.trim();
                [
                    format!("mod {module};"),
                    format!("pub mod {module};"),
                    format!("pub(crate) mod {module};"),
                ]
                .contains(&next.to_owned())
            })
    })
}

/// Whether the file at `path` is a test module of its parent: the module
/// file of its directory (`mod.rs`) or the file named like the directory
/// declares it under `#[cfg(test)]`.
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
        .any(|parent| declared_for_tests(&read(parent), module))
}

#[test]
fn windows_start_no_background_task_outside_the_allowlist() {
    let root = crate_dir("torchsnap-app").join("src/windows");
    let mut found = BTreeMap::new();
    for file in rust_files(&root) {
        if is_test_file_name(&file) || is_test_file(&file) {
            continue;
        }
        let sites = background_spawn_sites(&read(&file));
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

/// Whether `line` is an attribute that gates the item below it on a test
/// build only: `cfg(test)`, `cfg(all(test, ...))`, or `cfg(any(test, ...))`
/// whose other operands are test features such as `feature = "test-support"`.
/// An `any` with another operand, `target_os = "macos"` for one, builds in
/// production too.
fn is_test_cfg(line: &str) -> bool {
    let line = line.trim();
    if line == "#[cfg(test)]" || line.starts_with("#[cfg(all(test,") {
        return true;
    }
    line.strip_prefix("#[cfg(any(test,")
        .and_then(|rest| rest.strip_suffix("))]"))
        .is_some_and(|operands| {
            operands
                .split(',')
                .map(str::trim)
                .filter(|operand| !operand.is_empty())
                .all(|operand| operand.starts_with("feature = \"") && operand.contains("test"))
        })
}

/// Whether `line` opens a module with a body, `mod name {`, whatever its
/// visibility. A `mod name;` line declares a file and does not match.
fn opens_inline_module(line: &str) -> bool {
    let line = line.trim();
    let line = match line.strip_prefix("pub(") {
        Some(rest) => rest.split_once(')').map_or(line, |(_, after)| after.trim()),
        None => line.strip_prefix("pub ").unwrap_or(line),
    };
    line.starts_with("mod ") && line.ends_with('{')
}

/// The inline modules under a test cfg in `text`, as 1-based line numbers
/// of the attribute. Further attributes may sit between the cfg and the
/// `mod`.
fn inline_test_modules(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_test_cfg(line))
        .filter(|(index, _)| {
            lines[index + 1..]
                .iter()
                .find(|line| !line.trim_start().starts_with("#["))
                .is_some_and(|item| opens_inline_module(item))
        })
        .map(|(index, _)| index + 1)
        .collect()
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
            inline_test_modules(&read(&file))
                .into_iter()
                .map(move |line| format!("{}:{line}", relative.display()))
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// The files of the app that may build a `UserActivation`, the proof a
/// view's action needs: its definition, the launcher's key handler and
/// the view's click handler. A view's action then runs only for a key
/// press or a click (ADR 0124). Test files count as well, so no test
/// shortcut grows into a path that runs an action unasked.
const ACTIVATION_FILES: &[&str] = &[
    "src/views/activation.rs",
    "src/windows/launcher/actions.rs",
    "src/windows/launcher/view.rs",
];

/// Whether the code of `text` builds a `UserActivation`. Comments do not
/// count, and a call split over lines does.
fn builds_an_activation(text: &str) -> bool {
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect();
    // Split, so this file's own pattern is no call.
    code.contains(concat!("from_user_input", "("))
}

#[test]
fn only_the_key_and_click_handlers_build_a_user_activation() {
    let app = crate_dir("torchsnap-app");
    let found: Vec<String> = all_crate_files()
        .into_iter()
        .filter(|file| builds_an_activation(&read(file)))
        .map(|file| {
            file.strip_prefix(&app)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let mut found = found;
    found.sort();
    assert_eq!(found, ACTIVATION_FILES);
}

// =========================================================
// Planted violations
// =========================================================

mod planted {
    use super::*;

    #[test]
    fn an_activation_built_anywhere_is_found_but_one_named_in_a_comment_is_not() {
        // The call is put together here, or this file would build one.
        let call = format!("UserActivation::{}(stamp)", "from_user_input");
        let test = format!("#[test]\nfn runs() {{\n    let activation =\n        {call};\n}}\n");
        assert!(builds_an_activation(&test));
        assert!(!builds_an_activation(&format!("// {call}\n")));
        assert!(!builds_an_activation(
            "fn activate(activation: UserActivation) {}\n"
        ));
    }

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
    fn a_quoted_system_font_name_is_caught_and_the_word_in_prose_is_not() {
        assert!(names_a_system_font("gpui::font(\"Menlo\")"));
        assert!(!names_a_system_font("// not the system font Menlo"));
    }

    #[test]
    fn an_inline_test_module_is_caught_in_each_cfg_form() {
        for cfg in [
            "#[cfg(test)]",
            "#[cfg(all(test, feature = \"visual-tests\"))]",
            "#[cfg(any(test, feature = \"test-support\"))]",
        ] {
            let text = format!("fn work() {{}}\n{cfg}\nmod tests {{\n}}\n");
            assert_eq!(inline_test_modules(&text), [2], "{cfg}");
        }
    }

    #[test]
    fn an_inline_test_module_behind_more_attributes_or_with_visibility_is_caught() {
        let text = "#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod helpers {\n}\n";
        assert_eq!(inline_test_modules(text), [1]);
    }

    #[test]
    fn an_any_cfg_with_a_production_operand_is_not_a_test_cfg() {
        assert!(!is_test_cfg("#[cfg(any(test, target_os = \"macos\"))]"));
        assert!(!is_test_cfg(
            "#[cfg(any(test, feature = \"test-support\", target_os = \"macos\"))]"
        ));
        let text = "#[cfg(any(test, target_os = \"macos\"))]\nmod hotkey_ledger {\n}\n";
        assert!(inline_test_modules(text).is_empty());
    }

    #[test]
    fn a_test_module_declared_as_a_file_passes() {
        let text = "#[cfg(test)]\n#[path = \"view_tests.rs\"]\nmod tests;\n";
        assert!(inline_test_modules(text).is_empty());
    }

    #[test]
    fn a_module_that_is_not_gated_on_test_passes() {
        let text = "#[cfg(not(test))]\nmod live {\n}\n";
        assert!(inline_test_modules(text).is_empty());
    }

    #[test]
    fn a_test_gated_helper_function_passes() {
        let text = "#[cfg(test)]\nfn helper() {\n}\n#[cfg(test)]\nuse std::fmt;\n";
        assert!(inline_test_modules(text).is_empty());
    }

    #[test]
    fn a_screenshot_module_gated_only_by_test_is_caught() {
        let text = "pub mod results;\n#[cfg(test)]\nmod screenshots;\n";
        assert_eq!(ungated_screenshot_modules(text), [3]);
    }

    #[test]
    fn a_screenshot_module_without_any_attribute_is_caught() {
        assert_eq!(ungated_screenshot_modules("mod screenshots;\n"), [1]);
    }

    #[test]
    fn a_screenshot_module_behind_the_visual_tests_feature_passes() {
        let text = format!("{SCREENSHOT_GATE}\nmod screenshots;\n");
        assert!(ungated_screenshot_modules(&text).is_empty());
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
    fn a_background_task_of_either_spelling_is_counted_over_line_breaks() {
        let code = "cx.background_spawn(async move { a() });\n\
                    cx.background_executor()\n    .spawn(async move { b() });\n\
                    cx.background_executor().timer(delay).await;";
        assert_eq!(background_spawn_sites(code), 2);
    }

    #[test]
    fn a_comment_that_names_a_background_task_is_not_counted() {
        let code = "/// Runs on `cx.background_spawn(` once.\n// background_executor().spawn(x)\n";
        assert_eq!(background_spawn_sites(code), 0);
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
        let declared = "#[cfg(test)]\nmod tests;\nmod body;\n";
        assert!(declared_for_tests(declared, "tests"));
        assert!(!declared_for_tests(declared, "body"));
        assert!(!declared_for_tests("mod tests;\n", "tests"));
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

    #[test]
    fn a_product_word_in_the_ui_crate_is_caught_but_part_of_a_word_is_not() {
        assert_eq!(product_word_lines("// the launcher opens it").len(), 1);
        assert_eq!(product_word_lines("//! Torchsnap's components").len(), 1);
        assert_eq!(product_word_lines("// ported from React").len(), 1);
        assert_eq!(product_word_lines("// the Gadgets page").len(), 1);
        assert!(product_word_lines("// the strip reacts to the pointer").is_empty());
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
    fn shared_naming_a_port_or_model_is_caught() {
        assert!(names_the_domain("use crate::ports::launcher::Action;"));
        assert!(names_the_domain(
            "use crate::models::gadgets::GadgetsModel;"
        ));
        assert!(!names_the_domain("use crate::shared::Row;"));
    }

    #[test]
    fn a_port_naming_gpui_or_the_ui_crate_is_caught() {
        assert!(names_a_ui_type("use gpui::RenderImage;"));
        assert!(names_a_ui_type("use torchsnap_ui::theme::Colors;"));
        assert!(!names_a_ui_type("use torchsnap_core::icons::IconCache;"));
    }

    #[test]
    fn raw_sizes_count_numbers_but_not_names() {
        let text = "div().text_size(px(12.)).rounded(px(4.)).text_size(px(SIZE)).rounded(px(r))";
        assert_eq!(raw_size_sites(text), 2);
    }
}
