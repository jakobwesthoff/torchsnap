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

/// The list names each scheme. The other entries are spellings TOML decodes
/// to the same `*`.
#[test]
fn the_wildcard_is_refused_and_the_message_asks_for_the_schemes() {
    for schemes in [
        r#"["*"]"#,
        "['*']",
        r#"["\u002A"]"#,
        r#"["https", "*"]"#,
        r#"["*", "https"]"#,
    ] {
        let message = parse_schemes(schemes).expect_err(schemes).to_string();
        assert!(message.contains("list each scheme"), "{schemes}: {message}");
    }
}

#[test]
fn the_file_scheme_is_refused_and_the_message_names_open_path() {
    for scheme in ["file", "FILE", "File"] {
        let message = parse_schemes(&format!(r#"["https", "{scheme}"]"#))
            .expect_err(scheme)
            .to_string();
        assert!(
            message.contains("schemes[1]") && message.contains("open-path"),
            "{scheme}: {message}"
        );
    }
}

/// An older gadget is refused by its API version, so the list it was
/// written with is not judged.
#[test]
fn a_gadget_for_an_older_api_is_not_refused_for_its_wildcard() {
    let source = minimal("[permissions.opener]\nschemes = [\"*\"]");
    let api = format!("api = \"{}\"", crate::api::GADGET_PACKAGE_API.track());
    assert!(source.contains(&api), "{source}");

    Manifest::parse(&source.replace(&api, "api = \"0.1\"")).expect("parses");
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
        "**",
        " *",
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
