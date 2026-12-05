// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dependency direction of the crates, from `cargo metadata`.

use crate::workspace::*;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// The normal dependencies of each package in the resolve graph, by
/// package name. Dev-dependencies do not ship, and build-dependencies run
/// on the build machine only.
type Graph = BTreeMap<String, BTreeSet<String>>;

/// The targets Torchsnap ships for. The graph is resolved per target:
/// GPUI pulls `tauri-winrt-notification` on Windows only, which Torchsnap
/// does not build for.
const SHIPPED_TARGETS: &[&str] = &["aarch64-apple-darwin"];

fn resolve_graph(target: &str) -> Graph {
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

/// What every crate split out of core bans, as core itself does: no UI
/// toolkit and none of the crates that sit above core (ADR 73).
const CORE_FAMILY_BANS: &[&str] = &[
    "gpui*",
    "tauri*",
    "torchsnap-platform",
    "torchsnap-ui",
    "torchsnap-app",
];

/// What the crates of the core family may not link themselves: the
/// operating system's frameworks come in through `torchsnap-platform`
/// and the app (ADR 73). `gpui` depends on `objc2` itself, which is why
/// this is a direct ban.
const CORE_FAMILY_DIRECT_BANS: &[&str] = &["objc2*"];

/// Table 4.1 of the architecture and ADR 73. `gpui` itself depends on
/// `objc2`, so `objc2` is banned only as a direct dependency.
const CRATE_RULES: &[CrateRule] = &[
    CrateRule {
        name: "torchsnap-core",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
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
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-app",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-ui-host",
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
    // The model crate is shared by the host and every gadget, which build
    // it for `wasm32-wasip2`. It may use the kit its trees are made of and
    // names every other `torchsnap-*` crate as banned; `rule_gaps` fails on
    // a crate the list does not name.
    CrateRule {
        name: "torchsnap-gadget-ui",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-gadget-ui-host",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-tool",
            "torchsnap-sign-update",
        ],
        direct_bans: &[],
    },
    // The primitives, the `Ui` trait and the shared components, which the
    // model crate, the GPUI backend and every gadget build on, so it
    // depends on no other `torchsnap-*` crate and on no GPUI crate.
    CrateRule {
        name: "torchsnap-ui-kit",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    // The host's side of gadget UI reads what the model crate writes and
    // nothing else of the product, so it names every other `torchsnap-*`
    // crate as banned; `rule_gaps` fails on a crate the list does not
    // name. No gadget may depend on it (ADR 106): the root graph holds no
    // gadget, so `manifests.rs` checks the gadgets' manifests for that.
    CrateRule {
        name: "torchsnap-gadget-ui-host",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-tool",
            "torchsnap-sign-update",
        ],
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
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-gadget-ui-host",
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
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-markdown",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-ui-host",
            "torchsnap-gadget-sql",
            "torchsnap-sign-update",
            "torchsnap-ui-kit",
            "torchsnap-link",
        ],
        direct_bans: &[],
    },
    // The Markdown crate may use the link rule and names every other
    // `torchsnap-*` crate as banned; `rule_gaps` fails on a crate the list
    // does not name.
    CrateRule {
        name: "torchsnap-markdown",
        transitive_bans: &[
            "gpui*",
            "tauri*",
            "torchsnap-test-support",
            "torchsnap-architecture",
            "torchsnap-updates",
            "torchsnap-control",
            "torchsnap-install",
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-storage",
            "torchsnap-settings",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-gadget-source",
            "torchsnap-caps",
            "torchsnap-gadget-runtime",
            "torchsnap-builtin-gadgets",
            "torchsnap-gadget-host",
            "torchsnap-core",
            "torchsnap-platform",
            "torchsnap-ui",
            "torchsnap-app",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-ui-host",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-tool",
            "torchsnap-sign-update",
            "torchsnap-ui-kit",
        ],
        direct_bans: &[],
    },
    // The link rule is compiled into every gadget through the model crate
    // and into the Markdown crate, so it depends on no other
    // `torchsnap-*` crate and on no GPUI crate.
    CrateRule {
        name: "torchsnap-link",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    // The helpers of the tests depend on no other `torchsnap-*` crate, so
    // any crate can take them as a dev-dependency.
    CrateRule {
        name: "torchsnap-test-support",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    // The architecture rules read the workspace as files and as `cargo
    // metadata` output, so they need no other crate of it.
    CrateRule {
        name: "torchsnap-architecture",
        transitive_bans: &["gpui*", "tauri*", "torchsnap-*"],
        direct_bans: &[],
    },
    CrateRule {
        name: "torchsnap-updates",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-control",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-install",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-base",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-console",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-storage",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-settings",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-host-api",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-images",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-network",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-gadget-source",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-caps",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: CORE_FAMILY_DIRECT_BANS,
    },
    CrateRule {
        name: "torchsnap-gadget-runtime",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: &[],
    },
    CrateRule {
        name: "torchsnap-builtin-gadgets",
        transitive_bans: CORE_FAMILY_BANS,
        direct_bans: &[],
    },
    CrateRule {
        name: "torchsnap-gadget-host",
        transitive_bans: CORE_FAMILY_BANS,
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

/// The `torchsnap-*` crates that `torchsnap-ui` may depend on: crates free
/// of GPUI and of the product's domain, the kit whose `Ui` trait it
/// implements among them. The Markdown crate brings the link rule in.
pub(crate) const UI_MAY_USE: &[&str] =
    &["torchsnap-link", "torchsnap-markdown", "torchsnap-ui-kit"];

/// The `torchsnap-*` crates that the model crate may depend on: the kit
/// its trees are made of and the link rule.
pub(crate) const MODEL_MAY_USE: &[&str] = &["torchsnap-link", "torchsnap-ui-kit"];

/// The `torchsnap-*` crates that the Markdown crate may depend on: the
/// link rule.
pub(crate) const MARKDOWN_MAY_USE: &[&str] = &["torchsnap-link"];

/// The `torchsnap-*` crates that the SQL rules crate may depend on: the
/// model crate, whose limits it shares, and the crates below it.
pub(crate) const SQL_RULES_MAY_USE: &[&str] =
    &["torchsnap-gadget-ui", "torchsnap-link", "torchsnap-ui-kit"];

/// The `torchsnap-*` crates that the host's side of gadget UI may depend
/// on: the model crate it reads and the crates below it.
pub(crate) const UI_HOST_MAY_USE: &[&str] =
    &["torchsnap-gadget-ui", "torchsnap-link", "torchsnap-ui-kit"];

/// The `torchsnap-*` crates that the author tool may depend on: the
/// manifest rules, which are what it checks a gadget against.
pub(crate) const GADGET_TOOL_MAY_USE: &[&str] = &["torchsnap-gadget-manifest"];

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
        "torchsnap-gadget-ui",
        MODEL_MAY_USE,
        "MODEL_MAY_USE",
    ));
    violations.extend(rule_gaps(
        graph,
        CRATE_RULES,
        "torchsnap-markdown",
        MARKDOWN_MAY_USE,
        "MARKDOWN_MAY_USE",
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
        "torchsnap-gadget-ui-host",
        UI_HOST_MAY_USE,
        "UI_HOST_MAY_USE",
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

/// The crates that depend on `torchsnap-test-support` outside their
/// dev-dependencies. The graph holds normal dependencies only.
fn test_support_users(graph: &Graph) -> Vec<String> {
    graph
        .iter()
        .filter(|(_, deps)| deps.contains("torchsnap-test-support"))
        .map(|(name, _)| {
            format!("{name} depends on torchsnap-test-support outside dev-dependencies")
        })
        .collect()
}

/// The `torchsnap-*` crates each crate of the core family may depend on
/// directly, which is the layering of ADR 73: `base` at the bottom, the
/// foundation (`console`, `storage`, `settings`) above it, then the host
/// contract (`host-api`), the services built on it (`images`, `network`,
/// `caps`), the runtime and the built-in gadgets, the gadget host and, on
/// top of all, the `torchsnap-core` facade. `updates`, `control` and
/// `install` are leaves that nothing in the family depends on. A crate
/// may not depend on one that sits above it, and a dependency that is not
/// listed is a new edge that needs a decision.
const CORE_FAMILY_LAYERS: &[(&str, &[&str])] = &[
    ("torchsnap-base", &["torchsnap-gadget-manifest"]),
    ("torchsnap-console", &["torchsnap-base"]),
    (
        "torchsnap-storage",
        &[
            "torchsnap-base",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-sql",
        ],
    ),
    (
        "torchsnap-gadget-source",
        &["torchsnap-base", "torchsnap-gadget-manifest"],
    ),
    (
        "torchsnap-settings",
        &[
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
        ],
    ),
    (
        "torchsnap-host-api",
        &[
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-ui-host",
            "torchsnap-markdown",
            "torchsnap-settings",
            "torchsnap-storage",
            "torchsnap-ui-kit",
        ],
    ),
    (
        "torchsnap-images",
        &[
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-host-api",
            "torchsnap-storage",
        ],
    ),
    (
        "torchsnap-network",
        &[
            "torchsnap-base",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-settings",
            "torchsnap-storage",
            "torchsnap-ui-kit",
        ],
    ),
    (
        "torchsnap-caps",
        &[
            "torchsnap-base",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-source",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-ui",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-settings",
            "torchsnap-storage",
        ],
    ),
    (
        "torchsnap-gadget-runtime",
        &[
            "torchsnap-base",
            "torchsnap-caps",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-source",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-ui",
            "torchsnap-gadget-ui-host",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-markdown",
            "torchsnap-network",
            "torchsnap-settings",
            "torchsnap-storage",
            "torchsnap-ui-kit",
        ],
    ),
    (
        "torchsnap-builtin-gadgets",
        &[
            "torchsnap-base",
            "torchsnap-caps",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-ui",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-settings",
            "torchsnap-storage",
            "torchsnap-ui-kit",
        ],
    ),
    (
        "torchsnap-gadget-host",
        &[
            "torchsnap-base",
            "torchsnap-caps",
            "torchsnap-console",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-runtime",
            "torchsnap-gadget-source",
            "torchsnap-gadget-ui",
            // The gadget host checks every gadget's stats tree, WASM or
            // native, at one point.
            "torchsnap-gadget-ui-host",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-network",
            "torchsnap-settings",
            "torchsnap-storage",
            "torchsnap-ui-kit",
        ],
    ),
    (
        "torchsnap-core",
        &[
            "torchsnap-base",
            "torchsnap-builtin-gadgets",
            "torchsnap-caps",
            "torchsnap-console",
            "torchsnap-gadget-host",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-runtime",
            "torchsnap-gadget-source",
            "torchsnap-gadget-sql",
            "torchsnap-gadget-ui",
            "torchsnap-host-api",
            "torchsnap-images",
            "torchsnap-markdown",
            "torchsnap-network",
            "torchsnap-settings",
            "torchsnap-storage",
        ],
    ),
    (
        "torchsnap-updates",
        &["torchsnap-base", "torchsnap-settings"],
    ),
    (
        "torchsnap-control",
        &[
            "torchsnap-base",
            "torchsnap-gadget-manifest",
            "torchsnap-settings",
        ],
    ),
    (
        "torchsnap-install",
        &[
            "torchsnap-base",
            "torchsnap-caps",
            "torchsnap-gadget-manifest",
            "torchsnap-gadget-source",
            "torchsnap-host-api",
            "torchsnap-network",
            "torchsnap-settings",
        ],
    ),
];

/// The direct normal dependencies of a crate of the core family that its
/// row in [`CORE_FAMILY_LAYERS`] does not list.
fn layering_violations(graph: &Graph, layers: &[(&str, &[&str])]) -> Vec<String> {
    let mut violations = Vec::new();
    for (name, allowed) in layers {
        for dep in graph.get(*name).into_iter().flatten() {
            if dep.starts_with("torchsnap-") && !allowed.contains(&dep.as_str()) {
                violations.push(format!(
                    "{name} depends on {dep}, which its layer does not allow"
                ));
            }
        }
    }
    violations
}

/// Every rule over the resolved graph of each shipped target: the
/// layering of the core family, test support as a dev-dependency only, and
/// the allowed direction between crates. One test checks all three because
/// resolving the workspace's graph takes about a second, and each test runs
/// in a process of its own. Each violation names the rule it breaks.
#[test]
fn the_resolved_graph_keeps_every_dependency_rule() {
    let mut violations = Vec::new();
    for target in SHIPPED_TARGETS {
        let graph = resolve_graph(target);
        let in_workspace = CORE_FAMILY_LAYERS
            .iter()
            .map(|(name, _)| *name)
            .chain(CRATE_RULES.iter().map(|rule| rule.name));
        for name in in_workspace {
            if !graph.contains_key(name) {
                violations.push(format!("{target}: {name} is not in the workspace"));
            }
        }
        let rules = [
            ("layering", layering_violations(&graph, CORE_FAMILY_LAYERS)),
            ("test support", test_support_users(&graph)),
            ("direction", crate_rule_violations(&graph)),
        ];
        for (rule, broken) in rules {
            violations.extend(
                broken
                    .into_iter()
                    .map(|violation| format!("{target}, {rule}: {violation}")),
            );
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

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

    /// The model crate is shared by the host and every gadget, which
    /// build it for `wasm32-wasip2`: it may depend on no crate of the
    /// workspace but the kit, and on no GPUI crate.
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
                "torchsnap-gadget-ui depends on torchsnap-core (banned: torchsnap-core)",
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
    fn a_normal_dependency_on_test_support_is_caught() {
        let graph = graph(&[("torchsnap-storage", "torchsnap-test-support")]);
        assert_eq!(test_support_users(&graph).len(), 1);
    }

    #[test]
    fn a_dependency_against_the_layering_is_caught() {
        let graph = graph(&[("torchsnap-base", "torchsnap-caps")]);
        assert_eq!(
            layering_violations(&graph, CORE_FAMILY_LAYERS),
            ["torchsnap-base depends on torchsnap-caps, which its layer does not allow"]
        );
    }

    #[test]
    fn a_core_family_crate_linking_objc2_directly_is_caught() {
        let graph = graph(&[("torchsnap-caps", "objc2-app-kit")]);
        assert_eq!(
            dependency_violations(&graph, CRATE_RULES),
            ["torchsnap-caps depends directly on objc2-app-kit (banned: objc2*)"]
        );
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
                "torchsnap-markdown depends on torchsnap-gadget-ui (banned: torchsnap-gadget-ui)",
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
        // The rules of the model crate, the Markdown crate, the SQL rules
        // crate, the host's side and the author tool name their bans too.
        let gaps = [
            "torchsnap-foo is neither banned for torchsnap-gadget-sql nor in SQL_RULES_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-gadget-tool nor in GADGET_TOOL_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-gadget-ui nor in MODEL_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-gadget-ui-host nor in UI_HOST_MAY_USE",
            "torchsnap-foo is neither banned for torchsnap-markdown nor in MARKDOWN_MAY_USE",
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
                "torchsnap-foo is neither banned for torchsnap-gadget-ui nor in MODEL_MAY_USE",
                "torchsnap-foo is neither banned for torchsnap-gadget-ui-host nor in UI_HOST_MAY_USE",
                "torchsnap-foo is neither banned for torchsnap-markdown nor in MARKDOWN_MAY_USE",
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

    /// The host's side of gadget UI reads the model crate and nothing
    /// else of the product, and no GPUI crate.
    #[test]
    fn the_host_side_of_gadget_ui_may_use_the_model_crate_only() {
        let allowed = graph(&[("torchsnap-gadget-ui-host", "torchsnap-gadget-ui")]);
        assert!(crate_rule_violations(&allowed).is_empty());
        let banned = graph(&[
            ("torchsnap-gadget-ui-host", "torchsnap-core"),
            ("torchsnap-gadget-ui-host", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = crate_rule_violations(&banned);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-gadget-ui-host depends on gpui (banned: gpui*)",
                "torchsnap-gadget-ui-host depends on torchsnap-core (banned: torchsnap-core)",
            ]
        );
    }

    /// The model crate is what a gadget links, so it may not reach the
    /// validator that only the host runs.
    #[test]
    fn the_model_crate_depending_on_the_host_side_is_caught() {
        let graph = graph(&[("torchsnap-gadget-ui", "torchsnap-gadget-ui-host")]);
        assert_eq!(
            crate_rule_violations(&graph),
            [
                "torchsnap-gadget-ui depends on torchsnap-gadget-ui-host (banned: torchsnap-gadget-ui-host)"
            ]
        );
    }

    #[test]
    fn the_model_crate_and_the_ui_crate_may_depend_on_the_kit() {
        let graph = graph(&[
            ("torchsnap-gadget-ui", "torchsnap-ui-kit"),
            ("torchsnap-ui", "torchsnap-ui-kit"),
        ]);
        assert!(crate_rule_violations(&graph).is_empty());
    }

    /// The kit is built into every gadget and into the GPUI-free model
    /// crate, so it may reach neither GPUI nor the crates built on it.
    #[test]
    fn the_kit_depending_on_gpui_or_the_model_crate_is_caught() {
        let graph = graph(&[
            ("torchsnap-ui-kit", "torchsnap-gadget-ui"),
            ("torchsnap-ui-kit", "gpui"),
        ]);
        let mut violations = dependency_violations(&graph, CRATE_RULES);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-ui-kit depends on gpui (banned: gpui*)",
                "torchsnap-ui-kit depends on torchsnap-gadget-ui (banned: torchsnap-*)",
            ]
        );
    }

    /// The link rule is compiled into every gadget and into the Markdown
    /// crate, so it may reach neither GPUI nor any other crate of the
    /// product.
    #[test]
    fn the_link_rule_depending_on_gpui_or_another_torchsnap_crate_is_caught() {
        let graph = graph(&[
            ("torchsnap-link", "torchsnap-ui-kit"),
            ("torchsnap-link", "helper"),
            ("helper", "gpui"),
        ]);
        let mut violations = dependency_violations(&graph, CRATE_RULES);
        violations.sort();
        assert_eq!(
            violations,
            [
                "torchsnap-link depends on gpui (banned: gpui*)",
                "torchsnap-link depends on torchsnap-ui-kit (banned: torchsnap-*)",
            ]
        );
    }

    /// The Markdown crate, the model crate and everything above them take
    /// the link rule, and the crates that name their bans do not ban it.
    #[test]
    fn the_crates_that_apply_the_link_rule_may_depend_on_it() {
        let graph = graph(&[
            ("torchsnap-markdown", "torchsnap-link"),
            ("torchsnap-gadget-ui", "torchsnap-link"),
            ("torchsnap-ui", "torchsnap-markdown"),
            ("torchsnap-gadget-sql", "torchsnap-gadget-ui"),
            ("torchsnap-gadget-ui-host", "torchsnap-gadget-ui"),
        ]);
        assert!(crate_rule_violations(&graph).is_empty());
    }

    /// The author tool checks manifests and has no use for the link rule.
    #[test]
    fn the_author_tool_depending_on_the_link_rule_is_caught() {
        let graph = graph(&[("torchsnap-gadget-tool", "torchsnap-link")]);
        assert_eq!(
            crate_rule_violations(&graph),
            ["torchsnap-gadget-tool depends on torchsnap-link (banned: torchsnap-link)"]
        );
    }
}
