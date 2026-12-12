// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn binary_plist(value: plist::Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    value
        .to_writer_binary(&mut bytes)
        .expect("plist serializes");
    bytes
}

fn where_froms(urls: &[&str]) -> Vec<u8> {
    binary_plist(plist::Value::Array(
        urls.iter()
            .map(|url| plist::Value::String(url.to_string()))
            .collect(),
    ))
}

/// What [`MacDownloads`] reads for `file`. Reading never fails: a
/// missing file or attribute is a file without an origin.
fn origin_of(file: &Path) -> Option<DownloadOrigin> {
    MacDownloads
        .origin(file)
        .expect("reading the attributes does not fail")
}

fn set_xattr(path: &Path, name: &str, value: &[u8]) {
    let path = CString::new(path.as_os_str().as_bytes()).expect("path has no NUL");
    let name = CString::new(name).expect("name has no NUL");
    // SAFETY: both strings are NUL-terminated and outlive the call;
    // `value` points to `value.len()` readable bytes.
    let result = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    assert_eq!(result, 0, "setxattr failed");
}

// =========================================================
// kMDItemWhereFroms
// =========================================================

#[test]
fn where_froms_yields_download_and_referrer_urls() {
    let urls = parse_where_froms(&where_froms(&[
        "https://github.com/acme/weather/releases/download/v1/weather.torchsnap",
        "https://github.com/acme/weather/releases",
    ]));

    assert_eq!(
        urls,
        vec![
            "https://github.com/acme/weather/releases/download/v1/weather.torchsnap",
            "https://github.com/acme/weather/releases",
        ]
    );
}

#[test]
fn where_froms_skips_empty_and_non_string_entries() {
    let urls = parse_where_froms(&binary_plist(plist::Value::Array(vec![
        plist::Value::String(String::new()),
        plist::Value::Integer(7.into()),
        plist::Value::String("https://example.com/a.torchsnap".to_string()),
    ])));

    assert_eq!(urls, vec!["https://example.com/a.torchsnap"]);
}

#[test]
fn where_froms_of_the_wrong_plist_type_or_garbage_is_empty() {
    assert!(parse_where_froms(&binary_plist(plist::Value::String("x".into()))).is_empty());
    assert!(parse_where_froms(b"not a plist").is_empty());
    assert!(parse_where_froms(b"").is_empty());
}

// =========================================================
// com.apple.quarantine
// =========================================================

#[test]
fn quarantine_yields_the_downloading_agent() {
    assert_eq!(
        parse_quarantine(b"0083;66f2a1b0;Safari;8C1D2F4E-0000-0000-0000-000000000000"),
        Some("Safari".to_string())
    );
}

#[test]
fn quarantine_without_an_agent_or_malformed_is_none() {
    assert_eq!(parse_quarantine(b"0083;66f2a1b0;;"), None);
    assert_eq!(parse_quarantine(b"0083"), None);
    assert_eq!(parse_quarantine(&[0xff, 0xfe]), None);
}

// =========================================================
// Reading from a file
// =========================================================

#[test]
fn a_file_without_attributes_has_no_origin() {
    let file = tempfile::NamedTempFile::new().expect("create temp file");

    assert_eq!(origin_of(file.path()), None);
}

#[test]
fn a_missing_file_has_no_origin() {
    assert_eq!(origin_of(Path::new("/nonexistent/x.torchsnap")), None);
}

#[test]
fn a_downloaded_file_reports_where_it_came_from() {
    let file = tempfile::NamedTempFile::new().expect("create temp file");
    set_xattr(
        file.path(),
        WHERE_FROMS_ATTRIBUTE,
        &where_froms(&[
            "https://github.com/acme/weather/releases/download/v1/weather.torchsnap",
            "https://github.com/acme/weather/releases",
        ]),
    );
    set_xattr(
        file.path(),
        QUARANTINE_ATTRIBUTE,
        b"0083;66f2a1b0;Safari;8C1D2F4E-0000-0000-0000-000000000000",
    );

    assert_eq!(
        origin_of(file.path()),
        Some(DownloadOrigin {
            download_url: Some(
                "https://github.com/acme/weather/releases/download/v1/weather.torchsnap"
                    .to_string()
            ),
            referrer_url: Some("https://github.com/acme/weather/releases".to_string()),
            downloaded_by: Some("Safari".to_string()),
        })
    );
}

#[test]
fn a_large_attribute_is_read_completely() {
    let file = tempfile::NamedTempFile::new().expect("create temp file");
    let long_url = format!("https://example.com/{}", "a".repeat(4000));
    set_xattr(
        file.path(),
        WHERE_FROMS_ATTRIBUTE,
        &where_froms(&[&long_url]),
    );

    let origin = origin_of(file.path()).expect("the file has an origin");

    assert_eq!(origin.download_url, Some(long_url));
}
