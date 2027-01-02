// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::net::IpAddr;

use super::*;

/// A test's blocking view of `start`: runs the request to its end.
trait FetchForTests {
    fn fetch(&self, request: HttpRequest) -> Result<HttpResponse, HttpCapError>;
}

impl FetchForTests for HttpCap {
    fn fetch(&self, request: HttpRequest) -> Result<HttpResponse, HttpCapError> {
        let future = self.start(request)?;
        tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(future))
    }
}

fn cap_with_origins(origins: &[&str]) -> HttpCap {
    HttpCap::new(origins.iter().map(|s| s.to_string()).collect())
}

/// What `prepare` does with a request URL before anything else: parse
/// it, then check it against the grant.
fn check_origin(allowed: &[String], url: &str) -> Result<(), HttpCapError> {
    let url = Url::parse(url).map_err(HttpCapError::InvalidUrl)?;
    Ok(Grant::new(allowed.to_vec(), Vec::new(), true).check_hop(&url, None)?)
}

// ─── Origin checking ─────────────────────────────────────

#[test]
fn exact_origin_match_passes() {
    assert!(check_origin(&["https://example.com".into()], "https://example.com/path").is_ok());
}

#[test]
fn non_matching_origin_denied() {
    let err = check_origin(&["https://example.com".into()], "https://other.com/x").unwrap_err();
    assert!(matches!(err, HttpCapError::Denied(_)));
}

#[test]
fn wildcard_allows_any_origin() {
    assert!(check_origin(&["*".into()], "https://any-host.example/path").is_ok());
}

#[test]
fn empty_origins_denies_everything() {
    assert!(check_origin(&[], "https://example.com").is_err());
}

#[test]
fn non_default_port_included_in_origin() {
    assert!(
        check_origin(
            &["https://example.com:8443".into()],
            "https://example.com:8443/api"
        )
        .is_ok()
    );
}

#[test]
fn default_port_stripped_from_origin() {
    assert!(
        check_origin(
            &["https://example.com".into()],
            "https://example.com:443/api"
        )
        .is_ok()
    );
}

#[test]
fn wrong_port_is_different_origin() {
    let err = check_origin(
        &["https://example.com".into()],
        "https://example.com:8080/api",
    )
    .unwrap_err();
    assert!(matches!(err, HttpCapError::Denied(_)));
}

#[test]
fn unparseable_url_returns_invalid_url() {
    let err = check_origin(&["https://example.com".into()], "not-a-url").unwrap_err();
    assert!(matches!(err, HttpCapError::InvalidUrl(_)));
}

// ─── Method conversion ───────────────────────────────────

#[test]
fn named_methods_map_correctly() {
    assert_eq!(
        to_reqwest_method(HttpMethod::Get).unwrap(),
        reqwest::Method::GET
    );
    assert_eq!(
        to_reqwest_method(HttpMethod::Post).unwrap(),
        reqwest::Method::POST
    );
    assert_eq!(
        to_reqwest_method(HttpMethod::Put).unwrap(),
        reqwest::Method::PUT
    );
    assert_eq!(
        to_reqwest_method(HttpMethod::Patch).unwrap(),
        reqwest::Method::PATCH
    );
    assert_eq!(
        to_reqwest_method(HttpMethod::Delete).unwrap(),
        reqwest::Method::DELETE
    );
    assert_eq!(
        to_reqwest_method(HttpMethod::Head).unwrap(),
        reqwest::Method::HEAD
    );
}

#[test]
fn other_valid_method() {
    let m = to_reqwest_method(HttpMethod::Other("PROPFIND".into())).unwrap();
    assert_eq!(m.as_str(), "PROPFIND");
}

#[test]
fn other_invalid_method() {
    assert!(to_reqwest_method(HttpMethod::Other("BAD METHOD".into())).is_err());
}

// ─── Error classification ────────────────────────────────

#[test]
fn error_display_includes_message() {
    let err = HttpCapError::Denied("test-origin".into());
    assert!(err.to_string().contains("test-origin"));

    let err = HttpCapError::InvalidUrl(url::ParseError::RelativeUrlWithoutBase);
    assert!(err.guest_message().contains("relative URL"));
}

// ─── HttpCap construction ────────────────────────────────

#[test]
fn new_creates_with_origins() {
    let cap = cap_with_origins(&["https://example.com"]);
    assert_eq!(
        cap.settings.grant.origins,
        vec!["https://example.com".to_string()]
    );
}

// ─── Insecure client lazy init ───────────────────────────

#[test]
fn an_insecure_client_that_cannot_be_built_is_a_transport_error_not_a_panic() {
    let mut cap = cap_with_origins(&["*"]);
    cap.insecure_builder = |_| Err(anyhow::anyhow!("no TLS backend available"));

    let error = cap
        .fetch(HttpRequest {
            url: "https://example.com/".into(),
            method: HttpMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: true,
        })
        .expect_err("the client cannot be built");

    assert!(matches!(error, HttpCapError::Other(_)), "{error:?}");
    assert_eq!(error.guest_message(), "no TLS backend available");
    assert!(
        cap.insecure_client.get().is_none(),
        "a failed build leaves the cell empty so the next request tries again"
    );
}

#[test]
fn insecure_client_not_initialized_until_needed() {
    let cap = cap_with_origins(&["*"]);
    assert!(
        cap.insecure_client.get().is_none(),
        "insecure client should not exist before first insecure request"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn insecure_client_initialized_on_first_insecure_request() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/test");
        then.status(200).body("ok");
    });

    let cap = HttpCap::new(vec![server.base_url()]);

    assert!(cap.insecure_client.get().is_none());

    torchsnap_base::best_effort::discard(
        cap.fetch(HttpRequest {
            url: server.url("/test"),
            method: HttpMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: true,
        }),
        "the test looks at the side effect, not at the result",
    );

    assert!(
        cap.insecure_client.get().is_some(),
        "insecure client should be initialized after insecure request"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn normal_request_does_not_init_insecure_client() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/test");
        then.status(200).body("ok");
    });

    let cap = HttpCap::new(vec![server.base_url()]);

    torchsnap_base::best_effort::discard(
        cap.fetch(HttpRequest {
            url: server.url("/test"),
            method: HttpMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: false,
        }),
        "the test looks at the side effect, not at the result",
    );

    assert!(
        cap.insecure_client.get().is_none(),
        "insecure client should not be initialized for normal requests"
    );
}

// ─── Timed-out forwarding ──────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn timeout_ms_causes_timeout_error_on_slow_server() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/slow");
        then.status(200)
            .body("ok")
            .delay(std::time::Duration::from_secs(5));
    });

    let cap = HttpCap::new(vec![server.base_url()]);

    let result = cap.fetch(HttpRequest {
        url: server.url("/slow"),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(50),
        max_body_bytes: None,
        insecure_tls: false,
    });

    assert!(
        matches!(result, Err(HttpCapError::TimedOut)),
        "expected TimedOut error, got {result:?}"
    );
}

// ─── Max body size forwarding ────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn max_body_bytes_limits_response() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let large_body = "x".repeat(10_000);
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/large");
        then.status(200).body(&large_body);
    });

    let cap = HttpCap::new(vec![server.base_url()]);

    let result = cap.fetch(HttpRequest {
        url: server.url("/large"),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: None,
        max_body_bytes: Some(100),
        insecure_tls: false,
    });

    assert!(
        result.is_err(),
        "should fail when response exceeds max_body_bytes"
    );
}

// ─── The host's response cap ─────────────────────────────

#[test]
fn a_guest_limit_only_lowers_the_response_cap() {
    let cases = [
        (None, MAX_HTTP_BODY_BYTES),
        (Some(0), 0),
        (Some(100), 100),
        (Some(MAX_HTTP_BODY_BYTES), MAX_HTTP_BODY_BYTES),
        (Some(MAX_HTTP_BODY_BYTES + 1), MAX_HTTP_BODY_BYTES),
        (Some(u64::MAX), MAX_HTTP_BODY_BYTES),
    ];
    for (guest, expected) in cases {
        assert_eq!(
            effective_max_body(guest, MAX_HTTP_BODY_BYTES),
            expected,
            "guest limit {guest:?}"
        );
    }
}

#[test]
fn the_response_cap_is_16_mib() {
    assert_eq!(MAX_HTTP_BODY_BYTES, 16 * 1024 * 1024);
    assert_eq!(HttpCap::new(vec![]).max_body, MAX_HTTP_BODY_BYTES);
}

/// The cap that stands in for [`MAX_HTTP_BODY_BYTES`] where a body is
/// transferred.
const SMALL_CAP: u64 = 64 * 1024;

/// Fetches a body of `len` bytes with the guest's `max_body_bytes` through
/// a cap of [`SMALL_CAP`].
fn fetch_body_of(len: usize, max_body_bytes: Option<u64>) -> Result<HttpResponse, HttpCapError> {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/body");
        then.status(200).body(vec![b'x'; len]);
    });
    let cap = HttpCap::new(vec![server.base_url()]).with_max_body(SMALL_CAP);
    cap.fetch(HttpRequest {
        url: server.url("/body"),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(20_000),
        max_body_bytes,
        insecure_tls: false,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_over_the_cap_is_refused_without_a_guest_limit() {
    let result = fetch_body_of(SMALL_CAP as usize + 1, None);
    assert!(result.is_err(), "a body over the cap must be refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_limit_above_the_cap_does_not_raise_it() {
    let result = fetch_body_of(SMALL_CAP as usize + 1, Some(u64::MAX));
    assert!(result.is_err(), "the guest cannot raise the cap");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_at_the_cap_is_delivered() {
    let response = fetch_body_of(SMALL_CAP as usize, None).expect("at the cap");
    assert_eq!(response.body.len(), SMALL_CAP as usize);
}

// ─── What a gadget sees, and what the host keeps ─────────

/// A request to a local port nothing listens on, so the connection is
/// refused.
fn refused_request() -> (HttpCap, HttpRequest) {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a port");
        listener.local_addr().expect("local address").port()
    };
    let cap = HttpCap::new(vec![format!("http://127.0.0.1:{port}")]);
    let request = HttpRequest {
        url: format!("http://127.0.0.1:{port}/"),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(2_000),
        max_body_bytes: None,
        insecure_tls: false,
    };
    (cap, request)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_connection_reaches_the_guest_as_the_outer_message() {
    let (cap, request) = refused_request();

    let error = cap.fetch(request).expect_err("nothing listens");

    assert!(
        matches!(error, HttpCapError::ConnectionRefused(_)),
        "{error:?}"
    );
    assert_eq!(error.guest_message(), "send HTTP request");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_connection_keeps_the_transport_error_as_its_source() {
    let (cap, request) = refused_request();

    let error = cap.fetch(request).expect_err("nothing listens");

    assert!(
        torchsnap_base::error::find_source::<reqwest::Error>(&error).is_some(),
        "{error:?} has no reqwest::Error among its sources"
    );
}

/// Serves `raw` to the first connection, whatever it asks, and returns
/// the URL of the server. Raw bytes let a test send a chunked body
/// without a `Content-Length` or cut it off.
fn serve_raw_once(raw: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a port");
    let port = listener.local_addr().expect("local address").port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a client connects");
        let mut request = [0u8; 2048];
        let _read = stream.read(&mut request).expect("read the request");
        stream.write_all(&raw).expect("write the response");
    });
    format!("http://127.0.0.1:{port}/")
}

fn get(url: String, max_body_bytes: Option<u64>) -> HttpRequest {
    HttpRequest {
        url,
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(2_000),
        max_body_bytes,
        insecure_tls: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_body_over_the_limit_reaches_the_guest_with_the_size_sentence() {
    let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n12c\r\n".to_vec();
    raw.extend_from_slice(&[b'x'; 300]);
    raw.extend_from_slice(b"\r\n0\r\n\r\n");
    let url = serve_raw_once(raw);
    let cap = HttpCap::new(vec![url.trim_end_matches('/').to_owned()]);

    let error = cap
        .fetch(get(url, Some(100)))
        .expect_err("the body is too big");

    assert!(matches!(error, HttpCapError::Other(_)), "{error:?}");
    assert_eq!(
        error.guest_message(),
        "response body (300 bytes so far) exceeds max size limit (100 bytes)"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_cut_off_mid_stream_reaches_the_guest_as_a_failed_chunk_read() {
    // The chunk header promises 300 bytes, the server closes after 5.
    let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n12c\r\n".to_vec();
    raw.extend_from_slice(b"hello");
    let url = serve_raw_once(raw);
    let cap = HttpCap::new(vec![url.trim_end_matches('/').to_owned()]);

    let error = cap.fetch(get(url, None)).expect_err("the body is cut off");

    assert!(
        matches!(
            error,
            HttpCapError::Other(_) | HttpCapError::ConnectionRefused(_)
        ),
        "{error:?}"
    );
    assert_eq!(error.guest_message(), "read response chunk");
}

#[test]
fn an_unparseable_url_reaches_the_guest_with_the_parse_error_and_keeps_it() {
    let error =
        check_origin(&["https://example.com".into()], "not-a-url").expect_err("is not a URL");

    assert!(
        torchsnap_base::error::find_source::<url::ParseError>(&error).is_some(),
        "{error:?} has no url::ParseError among its sources"
    );
    assert!(matches!(error, HttpCapError::InvalidUrl(_)));
    assert_eq!(
        error.guest_message(),
        "could not parse URL: relative URL without a base"
    );
}

#[test]
fn an_invalid_method_reaches_the_guest_as_other_and_keeps_the_cause() {
    let error = to_reqwest_method(HttpMethod::Other("BAD METHOD".into()))
        .expect_err("a space is not a token character");

    assert!(
        std::error::Error::source(&error).is_some(),
        "{error:?} keeps no cause"
    );
    assert!(
        matches!(error, HttpCapError::InvalidMethod { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.guest_message(),
        "invalid HTTP method `BAD METHOD`: invalid HTTP method"
    );
}

// ─── The awaited twin ────────────────────────────────────

fn awaiting_cap(origins: &[&str]) -> HttpCap {
    cap_with_origins(origins)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_awaited_request_returns_status_headers_and_body() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/hello");
        then.status(201).header("x-answer", "42").body("hello");
    });

    let response = awaiting_cap(&[&server.base_url()])
        .start(get(server.url("/hello"), None))
        .expect("the request starts")
        .await
        .expect("the request completes");

    assert_eq!(response.status, 201);
    assert_eq!(response.body, b"hello");
    assert!(
        response
            .headers
            .iter()
            .any(|(name, value)| name == "x-answer" && value == "42"),
        "{:?}",
        response.headers
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_request_sends_its_headers() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/hello")
            .header("x-torchsnap-test", "yes");
        then.status(200);
    });
    let mut request = get(server.url("/hello"), None);
    request.headers = vec![("x-torchsnap-test".into(), "yes".into())];

    awaiting_cap(&[&server.base_url()])
        .start(request)
        .expect("the request starts")
        .await
        .expect("the request completes");

    mock.assert();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_post_sends_its_body() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(POST).path("/submit").body("payload");
        then.status(200);
    });
    let mut request = get(server.url("/submit"), None);
    request.method = HttpMethod::Post;
    request.body = Some(b"payload".to_vec());

    awaiting_cap(&[&server.base_url()])
        .start(request)
        .expect("the request starts")
        .await
        .expect("the request completes");

    mock.assert();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_origin_off_the_list_is_refused_before_any_connection() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/hello");
        then.status(200);
    });

    let refused = awaiting_cap(&["https://example.com"]).start(get(server.url("/hello"), None));

    assert!(
        matches!(refused, Err(HttpCapError::Denied(_))),
        "an origin off the list must fail the start"
    );
    assert_eq!(mock.calls(), 0, "no connection may be made");
}

#[test]
fn an_invalid_method_and_an_invalid_url_are_start_errors() {
    let cap = awaiting_cap(&["http://127.0.0.1:1"]);
    let mut request = get("http://127.0.0.1:1/".into(), None);
    request.method = HttpMethod::Other("BAD METHOD".into());
    assert!(matches!(
        cap.start(request),
        Err(HttpCapError::InvalidMethod { .. })
    ));

    let cap = awaiting_cap(&["https://example.com"]);
    assert!(matches!(
        cap.start(get("not-a-url".into(), None)),
        Err(HttpCapError::InvalidUrl(_))
    ));
}

async fn awaited_body_of(
    len: usize,
    max_body_bytes: Option<u64>,
) -> Result<HttpResponse, HttpCapError> {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/body");
        then.status(200).body(vec![b'x'; len]);
    });
    let mut request = get(server.url("/body"), max_body_bytes);
    request.timeout_ms = Some(20_000);
    awaiting_cap(&[&server.base_url()])
        .with_max_body(SMALL_CAP)
        .start(request)
        .expect("the request starts")
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_awaited_body_over_the_cap_is_an_error() {
    let error = awaited_body_of(SMALL_CAP as usize + 1, None)
        .await
        .expect_err("a body over the cap must be refused");
    assert!(matches!(error, HttpCapError::Other(_)), "{error:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_limit_lowers_the_awaited_cap_and_cannot_raise_it() {
    awaited_body_of(1_000, Some(100))
        .await
        .expect_err("the guest lowered the limit");
    awaited_body_of(SMALL_CAP as usize + 1, Some(u64::MAX))
        .await
        .expect_err("the guest cannot raise the cap");
    let ok = awaited_body_of(SMALL_CAP as usize, None)
        .await
        .expect("a body at the cap is delivered");
    assert_eq!(ok.body.len(), SMALL_CAP as usize);
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_future_in_the_body_closes_the_connection() {
    use std::io::{Read, Write};
    use std::sync::mpsc;

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a port");
    let port = listener.local_addr().expect("local address").port();
    let (sent_tx, sent_rx) = mpsc::channel();
    let (closed_tx, closed_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a client connects");
        let mut request = [0u8; 2048];
        let _read = stream.read(&mut request).expect("read the request");
        // The chunk header promises 300 bytes, only 5 follow, and the
        // connection stays open: the body is in progress.
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n12c\r\nhello")
            .expect("write the partial response");
        sent_tx.send(()).expect("the test is listening");
        let mut sink = [0u8; 16];
        while stream.read(&mut sink).is_ok_and(|read| read > 0) {}
        closed_tx.send(()).expect("the test is listening");
    });

    let future = awaiting_cap(&[&format!("http://127.0.0.1:{port}")])
        .start(get(format!("http://127.0.0.1:{port}/"), None))
        .expect("the request starts");
    let task = tokio::spawn(future);
    sent_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the server sent the partial body");
    task.abort();

    closed_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the server saw the connection close");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_awaited_request_without_a_guest_timeout_uses_the_awaited_default() {
    use httpmock::prelude::*;
    let server = MockServer::start();
    let _mock = server.mock(|when, then| {
        when.method(GET).path("/slow");
        then.status(200).delay(Duration::from_secs(3));
    });
    let mut request = get(server.url("/slow"), None);
    request.timeout_ms = None;

    let result = awaiting_cap(&[&server.base_url()])
        .with_default_timeout(Duration::from_millis(100))
        .start(request)
        .expect("the request starts")
        .await;

    assert!(matches!(result, Err(HttpCapError::TimedOut)), "{result:?}");
}

// ─── Redirect hops ───────────────────────────────────────

/// Answers `path` on `server` with a `302` to `location`.
fn redirect<'a>(
    server: &'a httpmock::MockServer,
    path: &str,
    location: &str,
) -> httpmock::Mock<'a> {
    server.mock(|when, then| {
        when.method(httpmock::Method::GET).path(path);
        then.status(302).header("location", location);
    })
}

/// Answers `path` on `server` with a `200`.
fn page<'a>(server: &'a httpmock::MockServer, path: &str) -> httpmock::Mock<'a> {
    server.mock(|when, then| {
        when.method(httpmock::Method::GET).path(path);
        then.status(200);
    })
}

/// A gadget granted only server A asks A, which redirects to server
/// B. Returns the outcome, B's origin and how often B was asked.
fn redirect_off_the_list(
    insecure_tls: bool,
) -> (Result<HttpResponse, HttpCapError>, String, usize) {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let _hop = redirect(&a, "/start", &b.url("/x"));
    let target = page(&b, "/x");
    let mut request = get(a.url("/start"), None);
    request.insecure_tls = insecure_tls;

    let result = HttpCap::new(vec![a.base_url()]).fetch(request);

    (result, b.base_url(), target.calls())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_to_an_origin_off_the_list_is_refused_and_never_requested() {
    let (result, b_origin, b_calls) = redirect_off_the_list(false);

    match result {
        Err(HttpCapError::Denied(origin)) => assert_eq!(origin, b_origin),
        other => panic!("expected Denied for B, got {other:?}"),
    }
    assert_eq!(b_calls, 0, "the refused hop reached its server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_refusal_holds_on_the_insecure_tls_client() {
    let (result, b_origin, b_calls) = redirect_off_the_list(true);

    match result {
        Err(HttpCapError::Denied(origin)) => assert_eq!(origin, b_origin),
        other => panic!("expected Denied for B, got {other:?}"),
    }
    assert_eq!(b_calls, 0, "the refused hop reached its server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_refusal_reaches_the_guest_as_denied_with_the_hop_origin() {
    let (result, b_origin, _) = redirect_off_the_list(false);

    match result {
        Err(error @ HttpCapError::Denied(_)) => {
            assert_eq!(error.guest_message(), b_origin);
        }
        other => panic!("expected Denied, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_within_the_list_is_followed() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let _hop = redirect(&a, "/start", &b.url("/x"));
    let target = page(&b, "/x");

    let response = HttpCap::new(vec![a.base_url(), b.base_url()])
        .fetch(get(a.url("/start"), None))
        .expect("both hops are granted");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_to_another_scheme_is_refused_by_origin() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let https_b = format!("https://127.0.0.1:{}", b.port());
    let _hop = redirect(&a, "/start", &format!("{https_b}/x"));

    let result = HttpCap::new(vec![a.base_url()]).fetch(get(a.url("/start"), None));

    match result {
        Err(HttpCapError::Denied(origin)) => assert_eq!(origin, https_b),
        other => panic!("expected Denied for {https_b}, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_redirect_limit_stays_ten_hops() {
    let server = httpmock::MockServer::start();
    let _hops: Vec<_> = (0..11)
        .map(|hop| {
            redirect(
                &server,
                &format!("/r{hop}"),
                &server.url(format!("/r{}", hop + 1)),
            )
        })
        .collect();
    let last = page(&server, "/r11");
    let cap = HttpCap::new(vec![server.base_url()]);

    let error = cap
        .fetch(get(server.url("/r0"), None))
        .expect_err("eleven redirects are one too many");
    let chain = torchsnap_base::error::Chain(&error).to_string();
    assert!(chain.contains("too many redirects"), "{chain}");
    assert_eq!(last.calls(), 0, "the eleventh hop was followed");

    let response = cap
        .fetch(get(server.url("/r1"), None))
        .expect("ten redirects are followed");
    assert_eq!(response.status, 200);
    assert_eq!(last.calls(), 1);
}

#[test]
fn an_unparseable_url_is_refused_at_start_also_under_the_wildcard() {
    let started = HttpCap::new(vec!["*".into()]).start(get("not-a-url".into(), None));

    assert!(
        matches!(started, Err(HttpCapError::InvalidUrl(_))),
        "an unparseable URL must fail the start"
    );
}

#[test]
fn a_url_without_http_or_a_host_is_refused_at_start_also_under_the_wildcard() {
    let cap = HttpCap::new(vec!["*".into()]);
    let cases = [
        ("ftp://example.com/", "ftp://example.com"),
        ("data:text/plain,x", "null"),
        ("mailto:someone@example.com", "null"),
        ("file:///etc/passwd", "null"),
    ];
    for (url, refused) in cases {
        match cap.start(get(url.into(), None)) {
            Err(HttpCapError::Denied(origin)) => {
                assert_eq!(origin, refused, "{url}");
            }
            Err(other) => panic!("{url}: expected Denied, got {other:?}"),
            Ok(_) => panic!("{url}: the start must fail"),
        }
    }
}

// ─── Private destinations ────────────────────────────────

fn origins(entries: &[&str]) -> Vec<String> {
    entries.iter().map(|entry| entry.to_string()).collect()
}

fn url(text: &str) -> Url {
    Url::parse(text).expect("a test URL")
}

#[test]
fn check_hop_private_grants() {
    // `"*"` passes the origin step, so each case is decided by the
    // private step alone.
    let permitted: &[(&[&str], &str, Option<&str>)] = &[
        (&["*", "http://127.0.0.1"], "http://127.0.0.1/", None),
        (&["*", "http://127.0.0.1"], "http://127.0.0.1:80/", None),
        (&["*", "https://[::1]:8443"], "https://[::1]:8443/", None),
        (&["*", "https://[::1]"], "https://[::1]:443/", None),
        (&["*", "http://localhost"], "http://localhost/", None),
        (
            &["*", "http://127.0.0.1:9"],
            "http://[::ffff:127.0.0.1]:9/",
            None,
        ),
        (
            &["http://127.0.0.1:8", "http://127.0.0.1:9"],
            "http://127.0.0.1:9/",
            Some("http://127.0.0.1:8/"),
        ),
        (
            &["http://localhost:8", "http://127.0.0.1:9"],
            "http://127.0.0.1:9/",
            Some("http://localhost:8/"),
        ),
    ];
    for (entries, next, answered_by) in permitted {
        let grant = Grant::new(origins(entries), Vec::new(), true);
        let previous = answered_by.map(url);
        assert!(
            grant.check_hop(&url(next), previous.as_ref()).is_ok(),
            "{next} from {answered_by:?} under {entries:?} must pass"
        );
    }

    let refused: &[(&[&str], &str, Option<&str>)] = &[
        (&["*", "http://127.0.0.1"], "http://127.0.0.1:81/", None),
        (&["*", "http://127.0.0.1"], "https://127.0.0.1/", None),
        (&["*", "https://[::1]:8443"], "http://[::1]:8443/", None),
        (&["*", "https://[::1]:8443"], "https://[::1]/", None),
        (&["*", "http://localhost"], "http://localhost:8080/", None),
        (
            &["*", "http://127.0.0.1:9"],
            "http://127.0.0.1:9/",
            Some("https://public.example/"),
        ),
    ];
    for (entries, next, answered_by) in refused {
        let grant = Grant::new(origins(entries), Vec::new(), true);
        let previous = answered_by.map(url);
        assert!(
            matches!(
                grant.check_hop(&url(next), previous.as_ref()),
                Err(Refusal::PrivateHost { .. })
            ),
            "{next} from {answered_by:?} under {entries:?} must be refused"
        );
    }
}

#[test]
fn the_redirect_check_of_a_cap_refuses_a_public_hop_into_a_listed_private_one() {
    let grant = Arc::new(Grant::new(
        origins(&["*", "http://127.0.0.1:9"]),
        Vec::new(),
        true,
    ));
    let check = hop_check(&grant);

    let refusal = check(
        &url("http://127.0.0.1:9/"),
        Some(&url("https://public.example/")),
    )
    .expect_err("a public server may not lead into the local service");
    assert!(
        matches!(
            refusal.downcast_ref::<Refusal>(),
            Some(Refusal::PrivateHost { .. })
        ),
        "{refusal}"
    );

    check(
        &url("http://127.0.0.1:9/"),
        Some(&url("http://127.0.0.1:9/a")),
    )
    .expect("a hop within the local service passes");
}

/// Starts a request under `cap` and returns its start error.
fn start_error(cap: &HttpCap, request_url: &str) -> HttpCapError {
    match cap.start(get(request_url.into(), None)) {
        Err(error) => error,
        Ok(_) => panic!("{request_url}: the start must fail"),
    }
}

#[test]
fn a_private_destination_under_the_wildcard_is_refused_at_start() {
    let server = httpmock::MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(200);
    });
    let port = server.port();
    let cap = HttpCap::new(vec!["*".into()]);
    let cases = [
        (
            format!("http://127.0.0.1:{port}/"),
            format!("http://127.0.0.1:{port}"),
        ),
        (
            format!("http://[::1]:{port}/"),
            format!("http://[::1]:{port}"),
        ),
        (
            format!("http://[::ffff:127.0.0.1]:{port}/"),
            format!("http://[::ffff:7f00:1]:{port}"),
        ),
        (
            format!("http://localhost:{port}/"),
            format!("http://localhost:{port}"),
        ),
        ("http://10.0.0.1/".into(), "http://10.0.0.1".into()),
        (
            "http://169.254.169.254/".into(),
            "http://169.254.169.254".into(),
        ),
        (
            format!("http://2130706433:{port}/"),
            format!("http://127.0.0.1:{port}"),
        ),
    ];
    for (request_url, origin) in cases {
        match start_error(&cap, &request_url) {
            HttpCapError::PrivateAddress(message) => {
                assert_eq!(
                    message,
                    format!("{origin} is a private address"),
                    "{request_url}"
                );
            }
            other => panic!("{request_url}: expected PrivateAddress, got {other:?}"),
        }
    }
    assert_eq!(any.calls(), 0, "a refused request reached the server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_literal_is_reached_through_its_ipv4_mapped_spelling() {
    let server = httpmock::MockServer::start();
    let target = page(&server, "/x");
    let cap = HttpCap::new(vec!["*".into(), server.base_url()]);

    let response = cap
        .fetch(get(
            format!("http://[::ffff:127.0.0.1]:{}/x", server.port()),
            None,
        ))
        .expect("the mapped spelling is the listed address");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
}

#[test]
fn a_listed_literal_opens_no_other_port_or_scheme() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let cap = HttpCap::new(vec!["*".into(), a.base_url()]);

    for request_url in [
        format!("http://127.0.0.1:{}/", b.port()),
        format!("https://127.0.0.1:{}/", a.port()),
    ] {
        assert!(
            matches!(
                start_error(&cap, &request_url),
                HttpCapError::PrivateAddress(_)
            ),
            "{request_url}"
        );
    }
}

#[test]
fn a_listed_localhost_does_not_grant_its_addresses_by_literal() {
    let cap = HttpCap::new(origins(&["*", "http://localhost:9993"]));

    for request_url in ["http://127.0.0.1:9993/", "http://[::1]:9993/"] {
        assert!(
            matches!(
                start_error(&cap, request_url),
                HttpCapError::PrivateAddress(_)
            ),
            "{request_url}"
        );
    }
}

/// A lookup that answers every name with `answer` and counts its calls.
fn lookup_to(answer: &str) -> (Lookup, Arc<std::sync::atomic::AtomicUsize>) {
    let answer: IpAddr = answer.parse().expect("a test address");
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let lookup: Lookup = Arc::new(move |_host| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move { Ok(vec![answer]) })
    });
    (lookup, calls)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_localhost_is_reached_without_the_lookup() {
    let server = httpmock::MockServer::start();
    let target = page(&server, "/x");
    let (lookup, calls) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_lookup(vec![format!("http://localhost:{}", server.port())], lookup);

    let response = cap
        .fetch(get(format!("http://localhost:{}/x", server.port()), None))
        .expect("the listed localhost is reached");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "localhost went to DNS"
    );
}

/// Whether a connection to `127.0.0.1:<port>` is refused, so nothing
/// there can answer.
///
/// A connection that succeeds or does not answer in time counts as
/// "something may answer": on macOS a bound socket that never
/// listens leaves the connecting side waiting instead of refusing it.
fn ipv4_loopback_refuses(port: u16) -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    matches!(
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_millis(250)),
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused
    )
}

/// A listener on `[::1]` whose port number nothing answers on
/// `127.0.0.1`.
///
/// The client tries `127.0.0.1` before `::1`, so a foreign process
/// that listens on the port number on IPv4 would answer first. A port
/// number that has such a listener is skipped. A process that starts
/// listening on it after the check, within the test's few
/// milliseconds, is not excluded: that takes a port bound on both
/// families, which no test can reserve on macOS without leaving the
/// connecting side waiting.
fn ipv6_only_listener() -> std::net::TcpListener {
    for _ in 0..100 {
        let listener = std::net::TcpListener::bind("[::1]:0").expect("bind ::1");
        let port = listener.local_addr().expect("local address").port();
        if ipv4_loopback_refuses(port) {
            return listener;
        }
    }
    panic!("no port number is unanswered on IPv4 loopback");
}

#[test]
fn a_port_with_a_listener_on_ipv4_loopback_is_not_taken_as_unanswered() {
    let foreign = std::net::TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
    let taken = foreign.local_addr().expect("local address").port();
    assert!(!ipv4_loopback_refuses(taken));

    drop(foreign);

    assert!(ipv4_loopback_refuses(taken));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_localhost_reaches_a_service_on_ipv6_loopback_only() {
    use std::io::{Read, Write};
    let listener = ipv6_only_listener();
    let port = listener.local_addr().expect("local address").port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a client connects");
        let mut request = [0u8; 2048];
        let _read = stream.read(&mut request).expect("read the request");
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .expect("write the response");
    });
    let cap = HttpCap::new(vec![format!("http://localhost:{port}")]);

    let response = cap
        .fetch(get(format!("http://localhost:{port}/"), None))
        .expect("localhost falls back to ::1");

    assert_eq!(response.status, 200);
}

/// A gadget granted `origins`, whose names all resolve to `127.0.0.1`,
/// asks `path` on a server on loopback that answers it. Returns the
/// outcome and how often the server was asked.
fn fetch_through_rebinding(
    origins: impl FnOnce(u16) -> Vec<String>,
    request_url: impl FnOnce(u16) -> String,
    insecure_tls: bool,
) -> (Result<HttpResponse, HttpCapError>, usize) {
    let server = httpmock::MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(200);
    });
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_lookup(origins(server.port()), lookup);
    let mut request = get(request_url(server.port()), None);
    request.insecure_tls = insecure_tls;

    let result = cap.fetch(request);

    (result, any.calls())
}

const REBIND_REFUSAL: &str = "rebind.test resolves to the private address 127.0.0.1";

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_name_that_resolves_to_a_private_address_is_refused() {
    let (result, calls) = fetch_through_rebinding(
        |port| vec![format!("http://rebind.test:{port}")],
        |port| format!("http://rebind.test:{port}/x"),
        false,
    );

    match result {
        Err(HttpCapError::PrivateAddress(message)) => assert_eq!(message, REBIND_REFUSAL),
        other => panic!("expected PrivateAddress, got {other:?}"),
    }
    assert_eq!(calls, 0, "the refused address was reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebinding_refusal_holds_on_the_insecure_tls_client() {
    let (result, calls) = fetch_through_rebinding(
        |port| vec![format!("http://rebind.test:{port}")],
        |port| format!("http://rebind.test:{port}/x"),
        true,
    );

    match result {
        Err(HttpCapError::PrivateAddress(message)) => assert_eq!(message, REBIND_REFUSAL),
        other => panic!("expected PrivateAddress, got {other:?}"),
    }
    assert_eq!(calls, 0, "the refused address was reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_under_the_wildcard_that_resolves_private_is_refused() {
    let (result, calls) = fetch_through_rebinding(
        |_| vec!["*".into()],
        |port| format!("http://rebind.test:{port}/x"),
        false,
    );

    assert!(
        matches!(result, Err(HttpCapError::PrivateAddress(_))),
        "{result:?}"
    );
    assert_eq!(calls, 0, "the refused address was reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_to_a_name_that_resolves_private_is_refused() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let rebound = format!("http://rebind.test:{}", b.port());
    let _hop = redirect(&a, "/start", &format!("{rebound}/x"));
    let target = page(&b, "/x");
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_lookup(vec![a.base_url(), rebound], lookup);

    let result = cap.fetch(get(a.url("/start"), None));

    match result {
        Err(HttpCapError::PrivateAddress(message)) => assert_eq!(message, REBIND_REFUSAL),
        other => panic!("expected PrivateAddress, got {other:?}"),
    }
    assert_eq!(target.calls(), 0, "the refused address was reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_under_the_wildcard_to_a_private_destination_is_refused() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let any_b = b.mock(|when, then| {
        when.any_request();
        then.status(200);
    });
    let port = b.port();
    let targets = [
        format!("http://127.0.0.1:{port}/x"),
        format!("http://localhost:{port}/x"),
        format!("http://[::ffff:127.0.0.1]:{port}/x"),
        format!("http://2130706433:{port}/x"),
        format!("http://0x7f.1:{port}/x"),
        format!("http://127.0.0.1.:{port}/x"),
    ];
    let _hops: Vec<_> = targets
        .iter()
        .enumerate()
        .map(|(case, target)| redirect(&a, &format!("/r{case}"), target))
        .collect();
    let cap = HttpCap::new(vec![a.base_url(), "*".into()]);

    for (case, target) in targets.iter().enumerate() {
        let result = cap.fetch(get(a.url(format!("/r{case}")), None));
        assert!(
            matches!(result, Err(HttpCapError::PrivateAddress(_))),
            "{target}: {result:?}"
        );
    }
    assert_eq!(any_b.calls(), 0, "a refused hop reached its server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_cannot_be_resolved_is_still_a_dns_failure() {
    let lookup: Lookup = Arc::new(|_host| {
        Box::pin(async {
            Err(std::io::Error::other(
                "failed to lookup address information: nodename nor servname provided",
            ))
        })
    });
    let cap = HttpCap::with_lookup(vec!["http://nowhere.test".into()], lookup);

    let result = cap.fetch(get("http://nowhere.test/".into(), None));

    assert!(
        matches!(result, Err(HttpCapError::DnsFailed(_))),
        "{result:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_address_refusal_reaches_the_guest_as_denied() {
    let (result, _) = fetch_through_rebinding(
        |port| vec![format!("http://rebind.test:{port}")],
        |port| format!("http://rebind.test:{port}/x"),
        false,
    );
    match result {
        Err(error @ HttpCapError::PrivateAddress(_)) => {
            assert_eq!(error.guest_message(), REBIND_REFUSAL);
        }
        other => panic!("expected PrivateAddress, got {other:?}"),
    }

    let refused = start_error(&HttpCap::new(vec!["*".into()]), "http://10.0.0.1/");
    assert!(
        matches!(refused, HttpCapError::PrivateAddress(_)),
        "{refused:?}"
    );
    assert_eq!(
        refused.guest_message(),
        "http://10.0.0.1 is a private address"
    );
}

/// Run by `gadget_requests_ignore_the_proxy_variables` in a child
/// process whose environment names a proxy.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "run by gadget_requests_ignore_the_proxy_variables with proxy variables set"]
async fn proxy_child_fetches_a_granted_server_directly() {
    let url = serve_raw_once(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".to_vec());
    let cap = HttpCap::new(vec![url.trim_end_matches('/').to_owned()]);

    let response = cap
        .fetch(get(url, None))
        .expect("the granted server answers");

    assert_eq!(response.status, 200);
}

#[test]
fn gadget_requests_ignore_the_proxy_variables() {
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").expect("bind the proxy");
    proxy
        .set_nonblocking(true)
        .expect("a non-blocking listener");
    let proxy_url = format!("http://{}", proxy.local_addr().expect("local address"));

    let status =
        std::process::Command::new(std::env::current_exe().expect("a test binary knows its path"))
            .args([
                "--ignored",
                "--exact",
                "caps::http::tests::proxy_child_fetches_a_granted_server_directly",
            ])
            .env("HTTP_PROXY", &proxy_url)
            .env("HTTPS_PROXY", &proxy_url)
            .env("ALL_PROXY", &proxy_url)
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            // hyper-util ignores `HTTP_PROXY` when it runs as a CGI script.
            .env_remove("REQUEST_METHOD")
            .status()
            .expect("run the child test");

    let proxied = std::iter::from_fn(|| proxy.accept().ok()).count();
    assert_eq!(proxied, 0, "the gadget request went through the proxy");
    assert!(status.success(), "the child test failed: {status}");
}

// ─── The local-network grant ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_local_network_name_that_resolves_private_is_reached() {
    let server = httpmock::MockServer::start();
    let target = page(&server, "/x");
    let nas = format!("http://nas.test:{}", server.port());
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_local_network(vec![nas.clone()], vec![nas.clone()], lookup);

    let response = cap
        .fetch(get(format!("{nas}/x"), None))
        .expect("the local name reaches its private address");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
}

#[test]
fn a_local_network_host_on_another_origin_is_refused_at_start() {
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_local_network(
        origins(&["*", "http://nas.test:8123"]),
        origins(&["http://nas.test:8123"]),
        lookup,
    );

    for request_url in ["http://nas.test:9000/", "https://nas.test:8123/"] {
        assert!(
            matches!(
                start_error(&cap, request_url),
                HttpCapError::PrivateAddress(_)
            ),
            "{request_url}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_wildcard_with_the_grant_opens_no_unlisted_name() {
    let server = httpmock::MockServer::start();
    let target = page(&server, "/x");
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_local_network(
        origins(&["*", "http://nas.test:8123"]),
        origins(&["http://nas.test:8123"]),
        lookup,
    );

    let result = cap.fetch(get(format!("http://other.test:{}/x", server.port()), None));

    assert!(
        matches!(result, Err(HttpCapError::PrivateAddress(_))),
        "{result:?}"
    );
    assert_eq!(
        target.calls(),
        0,
        "the unlisted name reached a private address"
    );
}

/// Only a domain name other than `localhost` is a name the resolver may
/// resolve into a private address. An address, `localhost` (which has
/// its own grant) and an entry that is no URL name none.
#[test]
fn the_local_network_grant_names_only_its_domain_hosts() {
    let grant = Grant::new(
        Vec::new(),
        origins(&[
            "http://nas.test:8123",
            "http://192.168.1.5:8123",
            "http://[::1]:8123",
            "http://localhost:8123",
            "not a url",
        ]),
        true,
    );

    assert_eq!(grant.local_names, ["nas.test"]);
}

#[test]
fn the_cap_of_a_manifest_without_local_network_grants_no_private_name() {
    let cap = HttpCap::from_permissions(&HttpPermissionsDef {
        origins: vec!["https://example.com".into()],
        local_network: None,
    });

    assert_eq!(cap.settings.grant.origins, ["https://example.com"]);
    assert!(cap.settings.grant.local_names.is_empty());
}

#[test]
fn the_cap_of_a_manifest_with_local_network_takes_its_names() {
    let cap = HttpCap::from_permissions(&HttpPermissionsDef {
        origins: vec!["http://nas.test:8123".into()],
        local_network: Some(vec!["http://nas.test:8123".into()]),
    });

    assert_eq!(cap.settings.grant.local_names, ["nas.test"]);
}

#[test]
fn check_hop_with_the_local_network_grant() {
    let grant = Grant::new(
        origins(&[
            "https://api.example.com",
            "http://nas.test:8123",
            "http://hass.test:8123",
        ]),
        origins(&["http://nas.test:8123", "http://hass.test:8123"]),
        true,
    );
    let permitted = [
        ("http://nas.test:8123/", None),
        ("http://nas.test:8123/", Some("http://hass.test:8123/")),
        ("http://nas.test:8123/", Some("http://192.168.1.5/")),
        ("https://api.example.com/x", Some("http://nas.test:8123/")),
    ];
    for (next, answered_by) in permitted {
        let previous = answered_by.map(url);
        assert!(
            grant.check_hop(&url(next), previous.as_ref()).is_ok(),
            "{next} from {answered_by:?} must pass"
        );
    }

    let previous = url("https://api.example.com/");
    assert!(
        matches!(
            grant.check_hop(&url("http://nas.test:8123/"), Some(&previous)),
            Err(Refusal::PrivateHost { .. })
        ),
        "a public server may not lead into a local-network origin"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_origin_redirecting_to_its_uppercase_host_is_followed() {
    let server = httpmock::MockServer::start();
    let nas = format!("http://nas.test:{}", server.port());
    let _hop = redirect(
        &server,
        "/start",
        &format!("http://NAS.test:{}/x", server.port()),
    );
    let target = page(&server, "/x");
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_local_network(vec![nas.clone()], vec![nas.clone()], lookup);

    let response = cap
        .fetch(get(format!("{nas}/start"), None))
        .expect("the host is the same name in capitals");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn localhost_with_a_trailing_dot_stays_refused_under_a_granted_localhost() {
    let server = httpmock::MockServer::start();
    let target = page(&server, "/x");
    let (lookup, _) = lookup_to("127.0.0.1");
    let cap = HttpCap::with_lookup(
        vec!["*".into(), format!("http://localhost:{}", server.port())],
        lookup,
    );

    let result = cap.fetch(get(format!("http://localhost.:{}/x", server.port()), None));

    assert!(
        matches!(result, Err(HttpCapError::PrivateAddress(_))),
        "{result:?}"
    );
    assert_eq!(target.calls(), 0, "localhost. reached loopback");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_between_local_network_origins_is_followed() {
    let a = httpmock::MockServer::start();
    let b = httpmock::MockServer::start();
    let nas = format!("http://nas.test:{}", a.port());
    let hass = format!("http://hass.test:{}", b.port());
    let _hop = redirect(&a, "/start", &format!("{hass}/x"));
    let target = page(&b, "/x");
    let (lookup, _) = lookup_to("127.0.0.1");
    let local = vec![nas.clone(), hass];
    let cap = HttpCap::with_local_network(local.clone(), local, lookup);

    let response = cap
        .fetch(get(format!("{nas}/start"), None))
        .expect("both hops are on the local network");

    assert_eq!(response.status, 200);
    assert_eq!(target.calls(), 1);
}

#[test]
fn a_guest_timeout_is_clamped_to_five_minutes() {
    let default = AWAITED_DEFAULT_TIMEOUT;
    assert_eq!(awaited_timeout(None, default), Duration::from_secs(10));
    assert_eq!(
        awaited_timeout(Some(250), default),
        Duration::from_millis(250)
    );
    assert_eq!(
        awaited_timeout(Some(120_000), default),
        Duration::from_secs(120),
        "a slow API answers within the maximum"
    );
    assert_eq!(
        awaited_timeout(Some(300_000), default),
        Duration::from_secs(300)
    );
    assert_eq!(
        awaited_timeout(Some(u32::MAX), default),
        Duration::from_secs(300)
    );
}

// ─── Rerouting a granted port (test seam) ────────────────

fn rerouting_cap() -> HttpCap {
    HttpCap::new(origins(&["http://localhost:9993"])).with_port_rerouted(9993, 4242)
}

#[test]
fn a_rerouted_port_is_sent_to_the_port_it_was_rerouted_to() {
    let url = Url::parse("http://localhost:9993/network?x=1").expect("a url");

    let sent = rerouting_cap().rerouted(url);

    assert_eq!(sent.as_str(), "http://localhost:4242/network?x=1");
}

#[test]
fn another_port_of_the_same_host_is_sent_as_it_is() {
    let url = Url::parse("http://localhost:9994/").expect("a url");

    assert_eq!(
        rerouting_cap().rerouted(url).as_str(),
        "http://localhost:9994/"
    );
}

#[test]
fn a_rerouted_cap_still_refuses_the_origins_the_grant_does_not_name() {
    let cap = rerouting_cap();
    let request = HttpRequest {
        url: "http://localhost:4242/".into(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_bytes: None,
        insecure_tls: false,
    };

    let Err(error) = cap.start(request) else {
        panic!("the port it is sent to is not an origin the gadget may name");
    };

    assert!(matches!(error, HttpCapError::Denied(_)), "{error}");
}
