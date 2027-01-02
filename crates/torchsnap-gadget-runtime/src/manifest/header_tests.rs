// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The order in which the header is judged, and the refused
//! `[gadget] prefixes` key behind it.

use torchsnap_gadget_manifest::{Manifest, ManifestError, api};
use torchsnap_gadget_services::gadget_source::test_helpers::minimal;

/// The `api` of a host one minor ahead of this one.
fn newer() -> String {
    api::GADGET_PACKAGE_API.newer_track()
}

const UNKNOWN_PAGE_ITEM: &str = r#"
    [[settings-page.section]]
    title = "General"
    [[settings-page.section.item]]
    type = "no-such-item"
"#;

#[test]
fn a_page_error_does_not_hide_another_api() {
    let m = Manifest::parse(&minimal(&format!(
        "api = \"{}\"\n{UNKNOWN_PAGE_ITEM}",
        newer()
    )))
    .expect("the page problem waits behind the api");
    assert_eq!(m.settings_page, None);
    assert!(m.check_gadget_api().is_err());
}

#[test]
fn a_page_error_is_reported_when_the_header_matches() {
    let current = api::GADGET_PACKAGE_API.track();
    Manifest::parse(&minimal(&format!(
        "api = \"{current}\"\n{UNKNOWN_PAGE_ITEM}"
    )))
    .expect_err("a supported gadget with a broken page still fails");
    Manifest::parse(&minimal(UNKNOWN_PAGE_ITEM)).expect_err("no header claim, broken page");
}

#[test]
fn a_manifest_with_prefixes_and_a_newer_api_reports_the_api() {
    let m = Manifest::parse(&minimal(&format!(
        "api = \"{}\"\nprefixes = [\"g\"]",
        newer()
    )))
    .expect("the prefixes key waits behind the api");
    let message = m
        .check_gadget_api()
        .expect_err("the next minor is newer")
        .to_string();
    assert!(
        message.contains(&format!("API {}", newer())) && message.contains("update Torchsnap"),
        "{message}"
    );
}

#[test]
fn a_manifest_with_prefixes_and_an_older_api_reports_the_api() {
    let m = Manifest::parse(&minimal("api = \"0.3\"\nprefixes = [\"g\"]"))
        .expect("the prefixes key waits behind the api");
    let message = m
        .check_gadget_api()
        .expect_err("api 0.3 is older")
        .to_string();
    assert!(
        message.contains("API 0.3") && message.contains("rebuild the gadget"),
        "{message}"
    );
}

/// Manifest parts that a later gadget API may add or relax and that this
/// host refuses: an argv matcher kind, a `[schedules]` table, a path variable
/// in a permission.
const NEWER_API_PARTS: [(&str, &str); 3] = [
    (
        "an unknown argv matcher kind",
        r#"
        [[permissions.command]]
        binary = "mdfind"
        argv = [{ kind = "no-such-kind" }]
        "#,
    ),
    (
        "a schedules table",
        r#"
        [schedules.sync]
        cron = "@every 5m"
        "#,
    ),
    (
        "an unknown path variable in a permission",
        r#"
        [permissions.filesystem]
        read = ["${no-such-variable}/notes"]
        "#,
    ),
];

#[test]
fn a_newer_api_reaches_the_version_refusal_whatever_else_the_manifest_holds() {
    let header = format!("api = \"{}\"", newer());
    for (part, toml) in NEWER_API_PARTS {
        let m = Manifest::parse(&minimal(&format!("{header}\n{toml}")))
            .unwrap_or_else(|error| panic!("{part}: {error}"));
        let refusal = m
            .check_gadget_api()
            .expect_err("the header is newer than this host")
            .user_message(&m.gadget.name);
        assert_eq!(
            refusal, "Test Gadget needs a newer version of Torchsnap. Update Torchsnap.",
            "{part}"
        );
    }
}

#[test]
fn the_same_parts_fail_the_parse_under_the_hosts_api() {
    for (part, toml) in NEWER_API_PARTS {
        Manifest::parse(&minimal(toml)).expect_err(part);
    }
}

#[test]
fn a_refused_manifest_keeps_the_header_and_declares_nothing_else() {
    let source = minimal(&format!(
        r#"api = "{}"
        prefixes = ["g"]
        [settings]
        flag = true
        [shortcuts.open]
        label = "Open"
        default = "CmdOrCtrl+Shift+O"
        [schedules.sync]
        cron = "0 * * * *"
        [permissions]
        clipboard = true
        "#,
        newer()
    ));
    let m = Manifest::parse(&source).expect("the version refusal waits for enable");

    assert_eq!(m.gadget.id.as_str(), "test-gadget");
    assert_eq!(m.gadget.name, "Test Gadget");
    assert_eq!(m.gadget.wasm, "test.wasm");
    assert_eq!(m.gadget.api, newer());
    assert!(m.settings.is_empty());
    assert!(m.shortcuts.is_empty());
    assert!(m.permissions.is_none());
    assert!(m.storage.is_none());
    assert!(m.settings_page.is_none());
}

#[test]
fn a_refused_manifest_still_refuses_a_path_outside_the_gadget() {
    let source = format!(
        r#"
        [gadget]
        id = "test-gadget"
        name = "Test Gadget"
        description = "A test gadget"
        version = "0.1.0"
        wasm = "../outside.wasm"
        icon = "heroicons:beaker"
        api = "{}"
    "#,
        newer()
    );
    let error = Manifest::parse(&source).expect_err("the wasm path leaves the gadget");
    assert!(
        matches!(error, ManifestError::InvalidPath { .. }),
        "{error:?}"
    );
}

#[test]
fn a_broken_gadget_table_fails_the_parse_even_with_a_newer_api() {
    let source = format!(
        r#"
        [gadget]
        id = "test-gadget"
        api = "{}"
    "#,
        newer()
    );
    let error = Manifest::parse(&source).expect_err("the name is missing");
    assert!(matches!(error, ManifestError::NotToml { .. }), "{error:?}");
}

#[test]
fn a_platform_of_a_newer_api_reaches_the_version_refusal() {
    let m = Manifest::parse(&minimal(&format!(
        "api = \"{}\"\nplatforms = [\"macos\", \"windows\"]",
        newer()
    )))
    .expect("the unknown platform waits behind the api");
    let refusal = m
        .check_gadget_api()
        .expect_err("the header is newer than this host")
        .user_message(&m.gadget.name);
    assert_eq!(
        refusal,
        "Test Gadget needs a newer version of Torchsnap. Update Torchsnap."
    );
}

#[test]
fn known_platforms_are_kept_under_another_api() {
    let m = Manifest::parse(&minimal(&format!(
        "api = \"{}\"\nplatforms = [\"macos\"]",
        newer()
    )))
    .expect("the version refusal waits for enable");
    assert_eq!(
        m.gadget.platforms,
        [torchsnap_gadget_manifest::GadgetPlatform::Macos]
    );
}

#[test]
fn an_unknown_platform_fails_the_parse_under_the_hosts_api() {
    Manifest::parse(&minimal("platforms = [\"windows\"]")).expect_err("no such platform");
}
