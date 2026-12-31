// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::path::PathBuf;
use std::sync::Arc;
use torchsnap_base::paths::{GadgetPaths, PlatformPaths};

fn test_gadget_paths() -> GadgetPaths {
    GadgetPaths {
        platform: Arc::new(PlatformPaths {
            home: PathBuf::from("/home/user"),
            xdg_config: PathBuf::from("/home/user/.config"),
            xdg_data: PathBuf::from("/home/user/.local/share"),
        }),
        gadget_data: PathBuf::from("/data/my-gadget"),
        gadget_archive: PathBuf::from("/archive/my-gadget"),
    }
}

fn test_cap() -> PathResolverCap {
    PathResolverCap::new(test_gadget_paths())
}

#[test]
fn substitute_resolves_platform_variable() {
    let cap = test_cap();
    let result = cap.substitute_variables("${home}/docs").expect("resolve");
    assert_eq!(result, "/home/user/docs");
}

#[test]
fn substitute_resolves_gadget_variable() {
    let cap = test_cap();
    let result = cap
        .substitute_variables("${gadget-data}/db")
        .expect("resolve");
    assert_eq!(result, "/data/my-gadget/db");
}

#[test]
fn substitute_resolves_multiple_variables() {
    let cap = test_cap();
    let result = cap
        .substitute_variables("${home}/a/${gadget-data}/b")
        .expect("resolve");
    assert_eq!(result, "/home/user/a//data/my-gadget/b");
}

#[test]
fn substitute_passes_through_plain_text() {
    let cap = test_cap();
    let result = cap
        .substitute_variables("/plain/path/no/vars")
        .expect("resolve");
    assert_eq!(result, "/plain/path/no/vars");
}

#[test]
fn substitute_rejects_unknown_variable() {
    let cap = test_cap();
    let err = cap.substitute_variables("${unknown}").unwrap_err();
    assert!(matches!(err, ResolveError::UnknownVariable(_)));
}

#[test]
fn substitute_rejects_unterminated_variable() {
    let cap = test_cap();
    let err = cap.substitute_variables("${home").unwrap_err();
    assert!(matches!(err, ResolveError::Unterminated(_)));
}
