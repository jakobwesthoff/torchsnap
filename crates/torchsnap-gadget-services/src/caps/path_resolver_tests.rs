// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::path::{Path, PathBuf};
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
    PathResolverCap::new(Arc::new(test_gadget_paths()))
}

// ─── Delegation through trait object ──────────────────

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

// ─── Trait object behavior ────────────────────────────

#[test]
fn works_with_any_path_resolver_impl() {
    struct CustomResolver;
    impl PathResolver for CustomResolver {
        fn is_recognized(&self, name: &str) -> bool {
            name == "custom"
        }
        fn resolve(&self, name: &str) -> Option<&Path> {
            if name == "custom" {
                Some(Path::new("/custom/path"))
            } else {
                None
            }
        }
    }

    let cap = PathResolverCap::new(Arc::new(CustomResolver));
    let custom = cap.substitute_variables("${custom}/x").expect("resolve");
    assert_eq!(custom, "/custom/path/x");
    let err = cap.substitute_variables("${home}").unwrap_err();
    assert!(matches!(err, ResolveError::UnknownVariable(_)));
}
