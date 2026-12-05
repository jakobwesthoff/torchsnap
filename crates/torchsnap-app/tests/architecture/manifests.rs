// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! No test support in a release: manifests and `just` recipes.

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
}
