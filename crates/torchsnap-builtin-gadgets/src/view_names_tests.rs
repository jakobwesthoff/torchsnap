// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_manifest::validate_entry_id;

/// The names of the views the app itself defines, found by their
/// `const NAME` in the sources, follow the rule gadget views must.
#[test]
fn every_native_view_name_follows_the_id_rule() {
    fn scan(dir: &std::path::Path, names: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("the directory reads") {
            let path = entry.expect("the entry reads").path();
            if path.is_dir() {
                scan(&path, names);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).expect("the source reads");
                for line in text.lines() {
                    if let Some(rest) = line.trim().strip_prefix("const NAME: &'static str = \"")
                        && let Some(name) = rest.strip_suffix("\";")
                    {
                        names.push(name.to_owned());
                    }
                }
            }
        }
    }
    let mut names = Vec::new();
    scan(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut names,
    );
    assert!(names.contains(&"history".to_owned()), "{names:?}");
    for name in names {
        validate_entry_id("view", &name).unwrap_or_else(|error| panic!("{error}"));
    }
}
