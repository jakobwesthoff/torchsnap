// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::test_helpers::minimal;

// =====================================================
// Permissions: origin normalization
// =====================================================

#[test]
fn normalize_trailing_slash_in_origin() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["https://example.com/"]"#,
    ))
    .expect("should parse");
    let origins = m.permissions.unwrap().http.unwrap().origins;
    assert_eq!(origins[0], "https://example.com");
}

#[test]
fn normalize_uppercase_scheme_in_origin() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["HTTPS://example.com"]"#,
    ))
    .expect("should parse");
    let origins = m.permissions.unwrap().http.unwrap().origins;
    assert_eq!(origins[0], "https://example.com");
}

#[test]
fn normalize_default_port_in_origin() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["https://example.com:443"]"#,
    ))
    .expect("should parse");
    let origins = m.permissions.unwrap().http.unwrap().origins;
    assert_eq!(origins[0], "https://example.com");
}

#[test]
fn preserve_non_default_port_in_origin() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["https://example.com:8443"]"#,
    ))
    .expect("should parse");
    let origins = m.permissions.unwrap().http.unwrap().origins;
    assert_eq!(origins[0], "https://example.com:8443");
}

#[test]
fn preserve_wildcard_as_is() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["*"]"#,
    ))
    .expect("should parse");
    let origins = m.permissions.unwrap().http.unwrap().origins;
    assert_eq!(origins[0], "*");
}

fn parse_origins(origins: &str) -> anyhow::Result<Vec<String>> {
    let m = Manifest::parse(&minimal(&format!(
        "[permissions.http]\norigins = {origins}"
    )))?;
    Ok(m.permissions.unwrap().http.unwrap().origins)
}

// A non-tuple scheme has an opaque origin, which serializes as
// `null`. Storing that would keep a grant nobody wrote.
#[test]
fn reject_origin_without_host() {
    for origin in [
        "file:///etc",
        "data:text/plain,hi",
        "mailto:jane@example.com",
    ] {
        let err =
            parse_origins(&format!(r#"["https://example.com", "{origin}"]"#)).expect_err(origin);
        let msg = err.to_string();
        assert!(msg.contains(origin), "{origin}: {msg}");
        assert!(msg.contains("scheme and host"), "{origin}: {msg}");
    }
}

// Grants are per origin. A path would read as narrowing the grant
// while the whole host is granted.
#[test]
fn reject_origin_with_path_query_or_fragment() {
    for origin in [
        "https://api.example.com/v1/only",
        "https://api.example.com/?key=1",
        "https://api.example.com/#top",
    ] {
        let err = parse_origins(&format!(r#"["{origin}"]"#)).expect_err(origin);
        let msg = err.to_string();
        assert!(msg.contains(origin), "{origin}: {msg}");
        assert!(msg.contains("path, query or fragment"), "{origin}: {msg}");
    }
}

#[test]
fn accept_origin_with_port_and_loopback() {
    assert_eq!(
        parse_origins(r#"["http://127.0.0.1:9993", "https://example.com/"]"#).unwrap(),
        vec!["http://127.0.0.1:9993", "https://example.com"]
    );
}

#[test]
fn reject_http_permission_with_empty_origins() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = []"#,
    ))
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("permissions.http") && msg.contains("origins"),
        "error should mention both fields: {msg}"
    );
}

// =====================================================
// Permissions: local-network
// =====================================================

fn parse_local_network(origins: &str, local: &str) -> anyhow::Result<Vec<String>> {
    let m = Manifest::parse(&minimal(&format!(
        "[permissions.http]\norigins = {origins}\nlocal-network = {local}"
    )))?;
    Ok(m.permissions
        .unwrap()
        .http
        .unwrap()
        .local_network
        .unwrap_or_default())
}

#[test]
fn local_network_is_normalized_like_origins() {
    assert_eq!(
        parse_local_network(
            r#"["http://nas.lan:8123", "https://api.example.com"]"#,
            r#"["HTTP://NAS.lan:8123/"]"#
        )
        .unwrap(),
        vec!["http://nas.lan:8123"]
    );
}

#[test]
fn local_network_is_absent_without_the_key() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["http://nas.lan:8123"]"#,
    ))
    .expect("should parse");
    assert!(m.permissions.unwrap().http.unwrap().local_network.is_none());
}

#[test]
fn reject_local_network_entry_not_in_origins() {
    let msg = parse_local_network(r#"["http://nas.lan:8123"]"#, r#"["http://nas.lan:9000"]"#)
        .expect_err("not in origins")
        .to_string();
    assert!(
        msg.contains("http://nas.lan:9000") && msg.contains("not in `origins`"),
        "{msg}"
    );
}

#[test]
fn reject_local_network_wildcard() {
    let msg = parse_local_network(r#"["*"]"#, r#"["*"]"#)
        .expect_err("a wildcard")
        .to_string();
    assert!(
        msg.contains("local-network") && msg.contains("\"*\""),
        "{msg}"
    );
}

#[test]
fn reject_local_network_entry_with_path() {
    let msg = parse_local_network(
        r#"["http://nas.lan:8123"]"#,
        r#"["http://nas.lan:8123/ui"]"#,
    )
    .expect_err("a path")
    .to_string();
    assert!(msg.contains("path, query or fragment"), "{msg}");
}

#[test]
fn reject_empty_local_network() {
    let msg = parse_local_network(r#"["http://nas.lan:8123"]"#, "[]")
        .expect_err("an empty list")
        .to_string();
    assert!(msg.contains("empty `local-network`"), "{msg}");
}

#[test]
fn reject_malformed_origin() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["not-a-url"]"#,
    ))
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("not-a-url"),
        "error should mention the offending value: {msg}"
    );
}
