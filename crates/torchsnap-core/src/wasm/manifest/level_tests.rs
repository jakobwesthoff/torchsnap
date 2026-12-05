// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[gadget] level`, the order in which the header is judged, and the
//! prefix rules at parse.

use super::test_helpers::minimal;
use super::*;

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
    let m = Manifest::parse(&minimal("api = \"0.9\"\nlevel = 2")).expect("parses");
    assert!(
        m.check_gadget_api()
            .expect_err("api first")
            .to_string()
            .contains("API 0.9")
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
    let m = Manifest::parse(&minimal(&format!("api = \"0.9\"\n{UNKNOWN_PAGE_ITEM}")))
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
fn prefixes_that_break_the_rules_fail_the_parse() {
    for prefixes in [
        r#"["g"]"#,
        r#"["pass"]"#,
        r#"["1"]"#,
        r#"[""]"#,
        r#"[":", ":"]"#,
    ] {
        let error =
            Manifest::parse(&minimal(&format!("prefixes = {prefixes}"))).expect_err(prefixes);
        assert!(
            matches!(error, ManifestError::Prefix(_)),
            "{prefixes}: {error:?}"
        );
    }
}

#[test]
fn a_prefix_problem_does_not_hide_a_newer_api() {
    let m = Manifest::parse(&minimal("api = \"0.9\"\nprefixes = [\"g\"]"))
        .expect("the prefix problem waits behind the api");
    let message = m
        .check_gadget_api()
        .expect_err("api 0.9 is newer")
        .to_string();
    assert!(
        message.contains("API 0.9") && message.contains("update Torchsnap"),
        "{message}"
    );
}

#[test]
fn a_prefix_problem_does_not_hide_an_older_api() {
    let m = Manifest::parse(&minimal("api = \"0.3\"\nprefixes = [\"g\"]"))
        .expect("the prefix problem waits behind the api");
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
fn a_prefix_problem_does_not_hide_a_newer_level() {
    let m = Manifest::parse(&minimal("level = 2\nprefixes = [\"g\"]"))
        .expect("the prefix problem waits behind the level");
    assert!(m.check_gadget_api().is_err());
}

#[test]
fn prefixes_that_follow_the_rules_parse() {
    let m =
        Manifest::parse(&minimal(r#"prefixes = ["=", ":", "!", "gh ", "tpl:"]"#)).expect("parses");
    assert_eq!(m.gadget.prefixes.len(), 5);
}
