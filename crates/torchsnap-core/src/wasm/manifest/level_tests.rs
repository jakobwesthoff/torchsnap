// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[gadget] level`, the order in which the header is judged, and the
//! refused `[gadget] prefixes` key behind it.

use super::*;
use torchsnap_gadget_source::test_helpers::minimal;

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
fn level_is_optional() {
    let m = Manifest::parse(&minimal("")).expect("parses");
    assert_eq!(m.gadget.level, None);
    assert_eq!(m.check_gadget_api(), Ok(()));
}

#[test]
fn level_one_passes() {
    let m = Manifest::parse(&minimal("level = 1")).expect("parses");
    assert_eq!(m.gadget.level, Some(1));
    assert_eq!(m.check_gadget_api(), Ok(()));
}

#[test]
fn a_higher_level_is_refused_as_newer() {
    let m = Manifest::parse(&minimal("level = 2")).expect("parses");
    let mismatch = m.check_gadget_api().expect_err("level 2 is unknown");
    assert_eq!(
        mismatch.to_string(),
        "built for gadget level 2, this Torchsnap supports up to 1, update Torchsnap"
    );
    assert!(
        mismatch
            .user_message("Gadget")
            .contains("newer version of Torchsnap"),
        "{}",
        mismatch.user_message("Gadget")
    );
}

#[test]
fn a_level_that_is_no_positive_whole_number_fails_the_parse() {
    for level in ["0", "-1", "\"one\"", "1.5"] {
        Manifest::parse(&minimal(&format!("level = {level}"))).expect_err(level);
    }
}

#[test]
fn a_level_beyond_u32_fails_the_parse_and_the_largest_u32_is_a_newer_level() {
    Manifest::parse(&minimal("level = 4294967296")).expect_err("one past u32::MAX");
    let m = Manifest::parse(&minimal("level = 4294967295")).expect("u32::MAX parses");
    assert!(m.check_gadget_api().is_err());
}

#[test]
fn the_api_is_judged_before_the_level() {
    let m =
        Manifest::parse(&minimal(&format!("api = \"{}\"\nlevel = 2", newer()))).expect("parses");
    assert!(
        m.check_gadget_api()
            .expect_err("api first")
            .to_string()
            .contains(&format!("API {}", newer()))
    );
}

#[test]
fn a_page_error_does_not_hide_a_newer_level() {
    let m = Manifest::parse(&minimal(&format!("level = 2\n{UNKNOWN_PAGE_ITEM}")))
        .expect("the page problem waits behind the level");
    assert_eq!(m.settings_page, None);
    assert!(m.check_gadget_api().is_err());
}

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
    Manifest::parse(&minimal(&format!("level = 1\n{UNKNOWN_PAGE_ITEM}")))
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

#[test]
fn a_manifest_with_prefixes_and_a_newer_level_reports_the_level() {
    let m = Manifest::parse(&minimal("level = 2\nprefixes = [\"g\"]"))
        .expect("the prefixes key waits behind the level");
    assert!(m.check_gadget_api().is_err());
}

/// Manifest parts that a later gadget API may add or relax and that this
/// host refuses: an argv matcher kind, a schedule form, a path variable in
/// a permission.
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
        "an unknown schedule form",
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
    for header in [format!("api = \"{}\"", newer()), "level = 2".to_owned()] {
        for (part, toml) in NEWER_API_PARTS {
            let m = Manifest::parse(&minimal(&format!("{header}\n{toml}")))
                .unwrap_or_else(|error| panic!("{header}, {part}: {error}"));
            let refusal = m
                .check_gadget_api()
                .expect_err("the header is newer than this host")
                .user_message(&m.gadget.name);
            assert_eq!(
                refusal, "Test Gadget needs a newer version of Torchsnap. Update Torchsnap.",
                "{header}, {part}"
            );
        }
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
    assert_eq!(m.gadget.api.as_deref(), Some(newer().as_str()));
    assert!(m.settings.is_empty());
    assert!(m.shortcuts.is_empty());
    assert!(m.schedules.is_empty());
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
