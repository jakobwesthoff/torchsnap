// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn required_resources_equal_the_packaging_list() {
    let file = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/macos/required-resources.txt"
    ))
    .expect("the packaging list exists in the checkout");
    let listed: Vec<&str> = file
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(listed, REQUIRED_RESOURCES);
}

#[test]
fn every_name_is_required_by_the_bundle_check() {
    for name in ResourceName::ALL {
        let covered = REQUIRED_RESOURCES.iter().any(|required| {
            required.trim_end_matches('/') == name.bundle_path()
                || required.starts_with(&format!("{}/", name.bundle_path()))
        });
        assert!(covered, "{name:?} is not in REQUIRED_RESOURCES");
    }
}

#[test]
fn bundle_paths_equal_the_destinations_of_the_manifest() {
    let manifest = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/macos/resources.manifest"
    ))
    .expect("the manifest exists in the checkout");
    for name in ResourceName::ALL {
        let has_line = manifest
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_whitespace().nth(1))
            .any(|destination| {
                // A directory is the destination itself, a single file lands
                // below it.
                destination == name.bundle_path()
                    || destination.starts_with(&format!("{}/", name.bundle_path()))
            });
        assert!(
            has_line,
            "{name:?} has no destination in resources.manifest"
        );
    }
}
