// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every Heroicon a shipped gadget names is in the embedded set. A name
//! that is not falls back to the command-line icon without a sign, so a
//! typo or a renamed icon would pass every other test.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use torchsnap_ui::assets::HeroIconAssets;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The names written as `heroicons:<name>` or `HeroIcon("<name>"`.
fn icon_names(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for marker in ["heroicons:", "HeroIcon(\""] {
        for (at, _) in source.match_indices(marker) {
            let rest = &source[at + marker.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
                .unwrap_or(rest.len());
            if end > 0 {
                names.insert(rest[..end].to_owned());
            }
        }
    }
    names
}

fn files_below(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let skip = path
                .file_name()
                .is_some_and(|name| name == "target" || name == "node_modules");
            if !skip {
                files_below(&path, extensions, found);
            }
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext))
        {
            found.push(path);
        }
    }
}

fn bundled_ids() -> Vec<String> {
    let list = std::fs::read_to_string(repo().join("gadgets/bundled.toml"))
        .expect("the bundled list exists");
    list.lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_name_scan_reads_both_spellings() {
    let found = icon_names(r#"icon = "heroicons:cog-8-tooth" EntryIcon::HeroIcon("bolt".into())"#);
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        ["bolt", "cog-8-tooth"]
    );
}

#[test]
fn every_icon_of_a_shipped_gadget_is_embedded() {
    let mut files = Vec::new();
    for id in bundled_ids() {
        files_below(
            &repo().join("gadgets").join(id),
            &["toml", "rs"],
            &mut files,
        );
    }
    files_below(
        &repo().join("crates/torchsnap-builtin-gadgets/src"),
        &["rs"],
        &mut files,
    );
    assert!(files.len() > 5, "the scan found the gadget sources");

    let embedded: BTreeSet<&str> = HeroIconAssets::names().collect();
    let mut used = BTreeSet::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("a readable source file");
        used.extend(icon_names(&source));
    }
    assert!(used.len() >= 5, "the scan found icon names: {used:?}");
    let missing: Vec<_> = used
        .iter()
        .filter(|name| !embedded.contains(name.as_str()))
        .collect();
    assert!(missing.is_empty(), "not embedded: {missing:?}");
}
