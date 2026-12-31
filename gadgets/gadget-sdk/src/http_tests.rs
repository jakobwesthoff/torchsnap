// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_http_builder_fills_every_field() {
    let wit = Request::post("https://a.test/x")
        .header("accept", "text/plain")
        .header("x-two", "2")
        .body(b"payload".to_vec())
        .timeout(Duration::from_millis(1500))
        .max_body_bytes(4096)
        .insecure_tls(true)
        .into_wit();

    assert_eq!(wit.url, "https://a.test/x");
    assert!(matches!(wit.method, wit::HttpMethod::Post));
    assert_eq!(
        wit.headers,
        [
            ("accept".to_owned(), "text/plain".to_owned()),
            ("x-two".to_owned(), "2".to_owned())
        ]
    );
    assert_eq!(wit.body.as_deref(), Some(&b"payload"[..]));
    assert_eq!(wit.timeout_ms, Some(1500));
    assert_eq!(wit.max_body_bytes, Some(4096));
    assert!(wit.insecure_tls);
}

#[test]
fn a_plain_request_leaves_the_optional_fields_to_the_host() {
    let wit = Request::get("https://a.test/").into_wit();

    assert!(matches!(wit.method, wit::HttpMethod::Get));
    assert!(wit.headers.is_empty());
    assert_eq!(wit.body, None);
    assert_eq!(wit.timeout_ms, None);
    assert_eq!(wit.max_body_bytes, None);
    assert!(
        !wit.insecure_tls,
        "TLS is checked unless the gadget says not"
    );
}

#[test]
fn a_timeout_beyond_the_wire_range_is_the_largest_one() {
    let wit = Request::get("https://a.test/")
        .timeout(Duration::from_secs(u64::MAX / 1000))
        .into_wit();
    assert_eq!(wit.timeout_ms, Some(u32::MAX));
}

#[test]
fn a_response_for_a_test_is_built_from_a_status_and_a_body() {
    let response = HttpResponse::new(503, "down");
    assert_eq!(response.status, 503);
    assert_eq!(response.body, b"down");
    assert!(response.headers.is_empty());
    let wit = wit::HttpResponse::from(response.header("etag", "x"));
    assert_eq!(wit.headers, [("etag".to_owned(), "x".to_owned())]);
}

#[test]
fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
    let cases = [
        (
            wit::HttpError::Denied("a".into()),
            HttpError::Denied("a".into()),
        ),
        (
            wit::HttpError::ConnectionRefused("b".into()),
            HttpError::ConnectionRefused("b".into()),
        ),
        (wit::HttpError::TimedOut, HttpError::TimedOut),
        (
            wit::HttpError::DnsFailed("c".into()),
            HttpError::DnsFailed("c".into()),
        ),
        (
            wit::HttpError::TlsFailed("d".into()),
            HttpError::TlsFailed("d".into()),
        ),
        (
            wit::HttpError::Other("e".into()),
            HttpError::Other("e".into()),
        ),
    ];
    for (host, ours) in cases {
        assert_eq!(HttpError::from(host), ours.clone());
        assert_eq!(HttpError::from(wit::HttpError::from(ours.clone())), ours);
    }
}

#[test]
fn a_method_converts_both_ways_and_a_request_reads_back_from_the_host_record() {
    for method in [
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
        HttpMethod::Other("PROPFIND".into()),
    ] {
        assert_eq!(
            HttpMethod::from(wit::HttpMethod::from(method.clone())),
            method
        );
    }
    let request = Request::post("https://a.test/")
        .header("a", "b")
        .body("x")
        .timeout(Duration::from_millis(1500))
        .max_body_bytes(9)
        .insecure_tls(true);
    assert_eq!(Request::from(request.clone().into_wit()), request);
}

#[test]
fn a_failure_says_what_went_wrong() {
    assert_eq!(HttpError::TimedOut.to_string(), "the request timed out");
    assert_eq!(
        HttpError::ConnectionRefused("down".into()).to_string(),
        "connection refused: down"
    );
}

#[test]
fn each_shortcut_sends_its_method() {
    let url = "https://a.test/";
    let shortcuts = [
        (Request::get(url), HttpMethod::Get),
        (Request::post(url), HttpMethod::Post),
        (Request::put(url), HttpMethod::Put),
        (Request::patch(url), HttpMethod::Patch),
        (Request::delete(url), HttpMethod::Delete),
        (Request::head(url), HttpMethod::Head),
    ];
    for (request, method) in shortcuts {
        assert_eq!(request, Request::new(method, url));
    }
}

fn header(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

#[test]
fn a_json_request_carries_the_value_and_says_that_it_is_json() {
    let request = Request::put("https://a.test/")
        .header("accept", "text/plain")
        .json(&[1, 2])
        .expect("numbers encode");

    assert_eq!(request.body.as_deref(), Some(&b"[1,2]"[..]));
    assert_eq!(
        request.headers,
        [
            header("accept", "text/plain"),
            header("Content-Type", "application/json")
        ]
    );
}

#[test]
fn a_content_type_named_before_json_is_the_only_one() {
    let request = Request::post("https://a.test/")
        .header("content-TYPE", "application/problem+json")
        .json(&1)
        .expect("a number encodes");

    assert_eq!(
        request.headers,
        [header("content-TYPE", "application/problem+json")]
    );
}

/// The testing fakes record a request as the host read it.
#[test]
fn a_json_request_reads_back_from_the_host_record_as_it_was_built() {
    let request = Request::post("https://a.test/")
        .json(&1)
        .expect("a number encodes");

    assert_eq!(Request::from(request.clone().into_wit()), request);
}

#[test]
fn a_value_that_has_no_json_form_is_an_error() {
    // A JSON object takes only text as its keys.
    let value = std::collections::BTreeMap::from([((1, 2), 3)]);

    let error = Request::post("https://a.test/")
        .json(&value)
        .expect_err("a pair is no key");

    assert!(
        error.to_string().contains("key must be a string"),
        "{error}"
    );
}

#[test]
fn a_response_body_reads_as_text_whatever_the_status() {
    assert_eq!(
        HttpResponse::new(500, "caf\u{e9}").text().expect("UTF-8"),
        "caf\u{e9}"
    );

    let error = HttpResponse::new(200, vec![b'a', 0xff])
        .text()
        .expect_err("no UTF-8");
    assert_eq!(error.utf8_error().valid_up_to(), 1);
}

#[test]
fn a_response_body_reads_as_json_whatever_the_status() {
    let response = HttpResponse::new(404, "[1,2]");
    assert_eq!(response.json::<Vec<u8>>().expect("JSON"), [1, 2]);

    let error = HttpResponse::new(200, "<html>")
        .json::<Vec<u8>>()
        .expect_err("no JSON");
    assert!(error.is_syntax(), "{error}");
}
