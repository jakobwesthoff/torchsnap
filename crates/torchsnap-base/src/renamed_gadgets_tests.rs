// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashSet;
use std::path::PathBuf;

use torchsnap_gadget_manifest::{GadgetId, Manifest};

use super::*;

fn gadgets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../gadgets")
}

#[test]
fn every_id_of_the_table_follows_the_id_rule() {
    for (old, new) in RENAMED_GADGETS {
        assert!(GadgetId::new(old).is_ok(), "{old}");
        assert!(GadgetId::new(new).is_ok(), "{new}");
    }
}

/// A new id that is also an old one would be moved on at the next start.
#[test]
fn every_id_appears_once_and_no_new_id_is_an_old_one() {
    let olds: HashSet<&str> = RENAMED_GADGETS.iter().map(|(old, _)| *old).collect();
    let news: HashSet<&str> = RENAMED_GADGETS.iter().map(|(_, new)| *new).collect();
    assert_eq!(olds.len(), RENAMED_GADGETS.len());
    assert_eq!(news.len(), RENAMED_GADGETS.len());
    assert!(olds.is_disjoint(&news), "{:?}", olds.intersection(&news));
}

#[test]
fn an_old_id_names_its_new_id() {
    assert_eq!(renamed_to("calculator"), Some("app-torchsnap-calculator"));
    assert_eq!(renamed_to("app-launcher"), Some("app-torchsnap-launcher"));
}

#[test]
fn a_new_id_and_an_unknown_id_name_none() {
    assert_eq!(renamed_to("app-torchsnap-calculator"), None);
    assert_eq!(renamed_to("weather"), None);
    assert_eq!(renamed_to("calculator-pro"), None);
}

/// ZeroTier and the template changed their ids without a move.
#[test]
fn zerotier_and_the_template_have_no_row() {
    assert_eq!(renamed_to("zerotier"), None);
    assert_eq!(renamed_to("template"), None);
}

/// Every gadget under `gadgets/` lives in a directory named by its id,
/// and none of them still carries an old id.
#[test]
fn every_gadget_of_the_repository_carries_its_directory_name_and_no_old_id() {
    let mut checked = Vec::new();
    for entry in std::fs::read_dir(gadgets_dir()).expect("the gadgets directory") {
        let dir = entry.expect("a directory entry").path();
        let Ok(text) = std::fs::read_to_string(dir.join("manifest.toml")) else {
            continue;
        };
        let manifest = Manifest::parse(&text)
            .unwrap_or_else(|error| panic!("{} does not parse: {error}", dir.display()));
        let id = manifest.gadget.id.as_str().to_owned();
        let folder = dir
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a directory name in UTF-8");
        assert_eq!(id, folder);
        assert_eq!(renamed_to(&id), None, "{id}");
        checked.push(id);
    }
    // A listing that found nothing would pass the loop above.
    assert!(
        checked.contains(&"app-torchsnap-hello-world".to_owned()),
        "{checked:?}"
    );
}

/// The new id of every gadget of `gadgets/` in the table names a gadget
/// there.
#[test]
fn every_new_id_of_a_repository_gadget_has_its_directory() {
    let repository_gadgets = [
        "app-torchsnap-calculator",
        "app-torchsnap-emoji-picker",
        "app-torchsnap-bangs",
        "app-torchsnap-open-url",
        "app-torchsnap-awake",
        "app-torchsnap-dictionary",
        "app-torchsnap-calendar",
        "app-torchsnap-hello-world",
        "app-torchsnap-builtin-commands",
        "app-torchsnap-system-commands",
        "app-torchsnap-system-preferences",
        "app-torchsnap-launcher",
        "app-torchsnap-clipboard-manager",
    ];
    for new in repository_gadgets {
        assert!(
            RENAMED_GADGETS.iter().any(|(_, to)| *to == new),
            "{new} is in the table"
        );
        assert!(
            gadgets_dir().join(new).join("manifest.toml").is_file(),
            "gadgets/{new}/manifest.toml"
        );
    }
}
