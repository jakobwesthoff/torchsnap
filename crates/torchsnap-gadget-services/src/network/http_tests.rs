// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn new_creates_client_with_defaults() {
    let http = Http::new();
    assert_eq!(http.default_timeout, DEFAULT_TIMEOUT);
    assert_eq!(http.default_max_size, DEFAULT_MAX_BODY_BYTES);
}

#[test]
fn builder_overrides_defaults() {
    let http = Http::builder()
        .default_timeout(Duration::from_secs(10))
        .max_size(1024)
        .user_agent("custom-agent/1.0")
        .build()
        .expect("build custom Http");

    assert_eq!(http.default_timeout, Duration::from_secs(10));
    assert_eq!(http.default_max_size, 1024);
}

#[test]
fn request_builder_accumulates_headers() {
    let http = Http::new();
    let req = http
        .get("https://example.com")
        .header("Accept", "text/html")
        .header("X-Custom", "value");

    assert_eq!(req.headers.len(), 2);
    assert_eq!(
        req.headers[0],
        ("Accept".to_string(), "text/html".to_string())
    );
    assert_eq!(
        req.headers[1],
        ("X-Custom".to_string(), "value".to_string())
    );
}

#[test]
fn request_builder_json_sets_content_type() {
    let http = Http::new();
    let req = http
        .post("https://example.com")
        .json(&serde_json::json!({"key": "value"}))
        .expect("serialize json");

    assert!(req.body.is_some());
    assert!(
        req.headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v == "application/json")
    );
}

#[test]
fn request_builder_per_request_overrides() {
    let http = Http::new();
    let req = http
        .get("https://example.com")
        .timeout(Duration::from_secs(5))
        .max_size(2048);

    assert_eq!(req.timeout, Some(Duration::from_secs(5)));
    assert_eq!(req.max_size, Some(2048));
}

#[test]
fn http_response_header_lookup_is_case_insensitive() {
    let resp = HttpResponse {
        status: 200,
        headers: vec![
            ("Content-Type".to_string(), "text/html".to_string()),
            ("X-Request-Id".to_string(), "abc123".to_string()),
        ],
        inner: None,
        buffer: Vec::new(),
        max_size: DEFAULT_MAX_BODY_BYTES,
    };

    assert_eq!(resp.header("content-type"), Some("text/html"));
    assert_eq!(resp.header("CONTENT-TYPE"), Some("text/html"));
    assert_eq!(resp.header("Content-Type"), Some("text/html"));
    assert_eq!(resp.header("x-request-id"), Some("abc123"));
    assert_eq!(resp.header("nonexistent"), None);
}

#[test]
fn http_response_accumulated_empty_without_reads() {
    let resp = HttpResponse {
        status: 200,
        headers: Vec::new(),
        inner: None,
        buffer: Vec::new(),
        max_size: DEFAULT_MAX_BODY_BYTES,
    };

    assert!(resp.accumulated().is_empty());
}

#[test]
fn http_response_read_chunk_returns_none_when_aborted() {
    let mut resp = HttpResponse {
        status: 200,
        headers: Vec::new(),
        inner: None,
        buffer: vec![1, 2, 3],
        max_size: DEFAULT_MAX_BODY_BYTES,
    };

    // No inner stream → read_chunk returns None.
    assert!(resp.read_chunk().expect("no error").is_none());
    // Buffer is still accessible.
    assert_eq!(resp.accumulated(), &[1, 2, 3]);
}

#[test]
fn abort_preserves_buffer() {
    let mut resp = HttpResponse {
        status: 200,
        headers: Vec::new(),
        inner: None,
        buffer: vec![10, 20, 30],
        max_size: DEFAULT_MAX_BODY_BYTES,
    };

    resp.abort();
    assert_eq!(resp.accumulated(), &[10, 20, 30]);
    assert!(resp.read_chunk().expect("no error").is_none());
}
