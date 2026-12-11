// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::Manifest;
use crate::test_helpers::minimal;

use GadgetPlatform::{Linux, Macos};

/// `platforms` sits in `[gadget]`, so the test manifest puts it there by
/// replacing the `api` line the helper ends the table with.
fn with_platforms(value: &str) -> String {
    minimal("").replacen("api = ", &format!("platforms = {value}\napi = "), 1)
}

#[test]
fn a_manifest_without_platforms_runs_on_every_system() {
    let manifest = Manifest::parse(&minimal("")).expect("the minimal manifest parses");
    assert!(manifest.gadget.platforms.is_empty());
    assert!(runs_on(&manifest.gadget.platforms, Some(Macos)));
    assert!(runs_on(&manifest.gadget.platforms, Some(Linux)));
    assert!(runs_on(&manifest.gadget.platforms, None));
}

#[test]
fn a_manifest_names_the_systems_it_runs_on() {
    let manifest = Manifest::parse(&with_platforms(r#"["macos", "linux"]"#)).expect("both parse");
    assert_eq!(manifest.gadget.platforms, vec![Macos, Linux]);
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}

#[test]
fn an_empty_list_is_refused() {
    let error = Manifest::parse(&with_platforms("[]")).expect_err("a gadget that runs nowhere");
    assert!(
        format!("{error:?}").contains("names no system"),
        "the refusal says what is wrong: {error:?}"
    );
}

#[test]
fn an_unknown_system_is_refused() {
    let error = Manifest::parse(&with_platforms(r#"["macos", "windows"]"#))
        .expect_err("windows is no system a gadget runs on");
    assert!(
        format!("{error:?}").contains("windows"),
        "the refusal names the value: {error:?}"
    );
}

#[test]
fn a_gadget_runs_only_on_the_systems_it_names() {
    let only_macos = [Macos];
    assert!(runs_on(&only_macos, Some(Macos)));
    assert!(!runs_on(&only_macos, Some(Linux)));
    assert!(!runs_on(&only_macos, None), "a system no name covers");
}

#[test]
fn the_refusal_names_the_systems_in_words() {
    assert_eq!(in_words(&[Macos]), "macOS");
    assert_eq!(in_words(&[Linux]), "Linux");
    assert_eq!(in_words(&[Macos, Linux]), "macOS and Linux");
}

#[test]
fn the_current_system_is_the_one_this_build_targets() {
    let expected = if cfg!(target_os = "macos") {
        Some(Macos)
    } else if cfg!(target_os = "linux") {
        Some(Linux)
    } else {
        None
    };
    assert_eq!(GadgetPlatform::current(), expected);
}
