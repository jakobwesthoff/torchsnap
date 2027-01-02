// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a release must not contain and what a gadget may not name: manifests
//! and `just` recipes.

use crate::workspace::*;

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

/// The crate that checks the tree of an untrusted gadget. It is the
/// host's: a gadget's dependency tree for `wasm32-wasip2` holds no
/// validator, and a gadget cannot name a validator type (ADR 129).
const HOST_SIDE_CRATE: &str = "torchsnap-gadget-ui-host";

/// How a manifest names the host's side of gadget UI: the dependency lines
/// of every table that names it.
fn host_side_users(manifest: &str) -> Vec<String> {
    let mut tables: Vec<&str> = Vec::new();
    let mut current = "";
    let mut users = Vec::new();
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            current = trimmed;
            tables.push(current);
        } else if trimmed.starts_with(HOST_SIDE_CRATE) {
            users.push(format!("{current}: {trimmed}"));
        }
    }
    users
}

/// What a crate's manifest may do with the host's side of gadget UI. A
/// gadget names it nowhere. The SDK names it as an optional dependency
/// that its `testing` feature turns on, so a gadget's tests validate as
/// the host does and its `.wasm` does not contain the validator.
fn host_side_violations(crate_dir: &str, manifest: &str) -> Vec<String> {
    let users = host_side_users(manifest);
    if crate_dir == "gadget-sdk" {
        let mut violations = Vec::new();
        for user in &users {
            let in_dependencies = user.starts_with("[dependencies]:");
            if in_dependencies && !user.contains("optional = true") {
                violations.push(format!("{crate_dir}: not optional: {user}"));
            } else if !in_dependencies {
                violations.push(format!("{crate_dir}: outside [dependencies]: {user}"));
            }
        }
        let features = manifest_section(manifest, "features");
        let testing_turns_it_on = features.iter().any(|line| {
            line.trim_start().starts_with("testing")
                && line.contains(&format!("dep:{HOST_SIDE_CRATE}"))
        });
        let other_feature_turns_it_on = features.iter().any(|line| {
            !line.trim_start().starts_with("testing")
                && line.contains(&format!("dep:{HOST_SIDE_CRATE}"))
        });
        if users.is_empty() || !testing_turns_it_on {
            violations.push(format!(
                "{crate_dir}: the `testing` feature does not turn on dep:{HOST_SIDE_CRATE}"
            ));
        }
        if other_feature_turns_it_on {
            violations.push(format!(
                "{crate_dir}: a feature besides `testing` turns on dep:{HOST_SIDE_CRATE}"
            ));
        }
        violations
    } else {
        users
            .into_iter()
            .map(|user| format!("{crate_dir}: {user}"))
            .collect()
    }
}

#[test]
fn no_gadget_depends_on_the_host_side_of_gadget_ui() {
    let gadgets = workspace_root().join("gadgets");
    let mut checked = Vec::new();
    for entry in std::fs::read_dir(&gadgets).expect("the gadgets directory") {
        let dir = entry.expect("a directory entry").path();
        let manifest = dir.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let name = dir
            .file_name()
            .expect("a crate directory has a name")
            .to_string_lossy()
            .into_owned();
        checked.push(name.clone());
        // The host's own manifest and the model crate it reads have no
        // such dependency to check.
        if name == "gadget-ui-host" {
            continue;
        }
        let violations = host_side_violations(&name, &read(&manifest));
        assert!(violations.is_empty(), "{violations:#?}");
    }
    for expected in ["app-torchsnap-calculator", "gadget-sdk"] {
        assert!(
            checked.iter().any(|name| name == expected),
            "the test reads the manifest of {expected}: {checked:?}"
        );
    }
}

/// The SDK is the one crate besides the host's side itself that names it,
/// so the test cannot pass because the dependency was dropped.
#[test]
fn the_sdk_names_the_host_side_of_gadget_ui_behind_its_testing_feature() {
    let manifest = read(&workspace_root().join("gadgets/gadget-sdk/Cargo.toml"));
    assert!(
        !host_side_users(&manifest).is_empty(),
        "the SDK's `testing` feature validates as the host does"
    );
}

mod planted {
    use super::*;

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

    const SDK_MANIFEST: &str = "[dependencies]\ntorchsnap-gadget-ui-host = { version = \"0.17.0\", path = \"../gadget-ui-host\", optional = true }\n\n[features]\ntesting = [\"dep:torchsnap-gadget-ui-host\"]\n";

    #[test]
    fn a_gadget_naming_the_host_side_in_any_table_is_caught() {
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            let manifest = format!(
                "[{table}]\ntorchsnap-gadget-ui-host = {{ path = \"../gadget-ui-host\" }}\n"
            );
            assert_eq!(
                host_side_violations("app-torchsnap-calculator", &manifest).len(),
                1,
                "{table}"
            );
        }
    }

    #[test]
    fn a_gadget_without_the_host_side_passes() {
        let manifest = "[dependencies]\ntorchsnap-gadget-sdk = { path = \"../gadget-sdk\" }\n";
        assert!(host_side_violations("app-torchsnap-calculator", manifest).is_empty());
    }

    #[test]
    fn the_sdk_naming_it_as_an_optional_dependency_of_testing_passes() {
        assert!(host_side_violations("gadget-sdk", SDK_MANIFEST).is_empty());
    }

    #[test]
    fn the_sdk_naming_it_as_a_required_dependency_is_caught() {
        let manifest = SDK_MANIFEST.replace(", optional = true", "");
        assert_eq!(host_side_violations("gadget-sdk", &manifest).len(), 1);
    }

    #[test]
    fn the_sdk_naming_it_as_a_dev_dependency_is_caught() {
        let manifest = SDK_MANIFEST.replace("[dependencies]", "[dev-dependencies]");
        assert_eq!(host_side_violations("gadget-sdk", &manifest).len(), 1);
    }

    #[test]
    fn a_default_feature_of_the_sdk_turning_it_on_is_caught() {
        let manifest = format!("{SDK_MANIFEST}default = [\"dep:torchsnap-gadget-ui-host\"]\n");
        assert_eq!(host_side_violations("gadget-sdk", &manifest).len(), 1);
    }

    #[test]
    fn the_sdk_without_the_host_side_behind_testing_is_caught() {
        let manifest = "[dependencies]\nserde = \"1\"\n\n[features]\ntesting = []\n";
        assert_eq!(host_side_violations("gadget-sdk", manifest).len(), 1);
    }
}
