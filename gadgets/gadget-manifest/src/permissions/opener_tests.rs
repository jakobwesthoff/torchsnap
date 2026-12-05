// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::test_helpers::minimal;

// ─── Scheme validation ──────────────────────────────────

fn parse_schemes(schemes: &str) -> anyhow::Result<Vec<String>> {
    let manifest = Manifest::parse(&minimal(&format!(
        "[permissions.opener]\nschemes = {schemes}"
    )))?;
    Ok(manifest
        .permissions
        .expect("permissions")
        .opener
        .expect("opener")
        .schemes)
}

#[test]
fn schemes_are_lowercased_and_deduplicated() {
    let schemes =
        parse_schemes(r#"["HTTPS", "http", "https", "Mailto", "x-my.app+v2"]"#).expect("parse");
    assert_eq!(schemes, vec!["https", "http", "mailto", "x-my.app+v2"]);
}

#[test]
fn wildcard_scheme_is_kept() {
    assert_eq!(parse_schemes(r#"["*"]"#).expect("parse"), vec!["*"]);
}

#[test]
fn malformed_schemes_are_rejected() {
    for bad in [
        "",
        "https://",
        "https:",
        " https",
        "ht tps",
        "1password",
        "-x",
        "*https",
    ] {
        let err = parse_schemes(&format!(r#"["https", "{bad}"]"#)).expect_err(bad);
        let message = err.to_string();
        assert!(message.contains("schemes[1]"), "{bad:?}: {message}");
        assert!(
            message.contains("not a valid URL scheme"),
            "{bad:?}: {message}"
        );
    }
}
