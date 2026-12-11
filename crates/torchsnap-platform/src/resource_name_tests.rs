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

/// The lines of a packaging list or manifest without comments and blanks.
fn packaging_lines(path: &str) -> Vec<String> {
    std::fs::read_to_string(format!(
        "{}/../../packaging/linux/{path}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the packaging file exists in the checkout")
    .lines()
    .map(str::trim)
    .filter(|line| !line.is_empty() && !line.starts_with('#'))
    .map(str::to_owned)
    .collect()
}

/// The Linux bundle keeps the resource names below `share/torchsnap`
/// (ADR 78), the emoji font included.
fn linux_path(name: ResourceName) -> String {
    format!("share/torchsnap/{}", name.bundle_path())
}

#[test]
fn every_name_is_required_by_the_linux_bundle_check() {
    let required = packaging_lines("required-files.txt");
    for name in [ResourceName::EmojiFont]
        .into_iter()
        .chain(ResourceName::ALL)
    {
        let path = linux_path(name);
        let covered = required.iter().any(|entry| {
            entry.trim_end_matches('/') == path || entry.starts_with(&format!("{path}/"))
        });
        assert!(covered, "{name:?} is not in required-files.txt");
    }
}

#[test]
fn every_name_has_a_destination_in_the_linux_manifest() {
    let destinations: Vec<String> = packaging_lines("resources.manifest")
        .iter()
        .filter_map(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .collect();
    for name in [ResourceName::EmojiFont]
        .into_iter()
        .chain(ResourceName::ALL)
    {
        let path = linux_path(name);
        let has_line = destinations.iter().any(|destination| {
            *destination == path || destination.starts_with(&format!("{path}/"))
        });
        assert!(
            has_line,
            "{name:?} has no destination in the Linux resources.manifest"
        );
    }
}
