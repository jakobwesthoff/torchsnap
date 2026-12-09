// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use tempfile::TempDir;
use torchsnap_base::settings::notifier::SettingsNotifier;

fn make_cap() -> (WebsiteMetadataCap, TempDir, SettingsNotifier) {
    let tmp = TempDir::new().expect("temp dir");
    let notifier = SettingsNotifier::new();
    let svc = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service");
    (WebsiteMetadataCap::new(Arc::new(svc)), tmp, notifier)
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_invalid_domain() {
    let (cap, _tmp, _notifier) = make_cap();
    let err = cap.lookup_cached("https://example.com").unwrap_err();
    assert!(matches!(err, WebsiteMetadataCapError::InvalidDomain(_)));
}

#[tokio::test(flavor = "multi_thread")]
async fn error_display_includes_domain() {
    let err = WebsiteMetadataCapError::InvalidDomain("bad.domain".into());
    assert!(err.to_string().contains("bad.domain"));
}

/// A cap over a service whose pages come from a mock server, which
/// routes by `/<domain>/`.
fn cap_over_mock() -> (
    WebsiteMetadataCap,
    httpmock::MockServer,
    TempDir,
    SettingsNotifier,
) {
    let server = httpmock::MockServer::start();
    let tmp = TempDir::new().expect("temp dir");
    let notifier = SettingsNotifier::new();
    let base = server.base_url();
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service")
        .with_url_builder(move |domain, path| format!("{base}/{domain}{path}"));
    (
        WebsiteMetadataCap::new(Arc::new(service)),
        server,
        tmp,
        notifier,
    )
}

const PAGE: &str = "<!doctype html><html><head><title>Example Title</title>\
        <meta name=\"description\" content=\"An example page\" /></head><body></body></html>";

#[tokio::test(flavor = "multi_thread")]
async fn an_invalid_domain_is_refused_before_any_work_is_queued() {
    let (cap, server, _tmp, _notifier) = cap_over_mock();
    let page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200).body(PAGE);
    });

    let refused = cap.fetch_async("https://example.com");

    assert!(
        matches!(refused, Err(WebsiteMetadataCapError::InvalidDomain(_))),
        "a malformed domain must fail the start"
    );
    assert_eq!(page.calls(), 0, "no request may be made");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_fetch_answers_with_the_service_result_and_fills_the_cache() {
    let (cap, server, _tmp, _notifier) = cap_over_mock();
    let page = server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/example.test/");
        then.status(200)
            .header("content-type", "text/html; charset=utf-8")
            .body(PAGE);
    });

    let result = cap
        .fetch_async("example.test")
        .expect("the domain is valid")
        .await
        .expect("the fetch completes");

    match result {
        LookupResult::Hit(meta) => {
            assert_eq!(meta.title.as_deref(), Some("Example Title"));
            assert_eq!(meta.description.as_deref(), Some("An example page"));
        }
        other => panic!("expected a hit, got {other:?}"),
    }
    let calls = page.calls();
    assert!(matches!(
        cap.lookup_cached("example.test"),
        Ok(LookupResult::Hit(_))
    ));
    assert_eq!(page.calls(), calls, "the cache answers without a request");
}

/// A lookup whose work panics has no answer. The gadget gets the same
/// reply as for a domain that does not answer, not an error the WIT
/// interface cannot carry.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_whose_work_panics_answers_unreachable() {
    let tmp = TempDir::new().expect("temp dir");
    let notifier = SettingsNotifier::new();
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service")
        .with_url_builder(|_, _| panic!("the page address cannot be built"));
    let cap = WebsiteMetadataCap::new(Arc::new(service));

    let result = cap
        .fetch_async("example.test")
        .expect("the domain is valid")
        .await
        .expect("a panicked fetch is not an error");

    assert!(matches!(result, LookupResult::Unreachable), "{result:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cold_cache_lookup_is_pending_and_starts_no_fetch() {
    let (cap, server, _tmp, _notifier) = cap_over_mock();
    let cold = server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/example.test/");
        then.status(200).body(PAGE);
    });
    let other = server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/other.test/");
        then.status(200).body(PAGE);
    });

    let first = cap.lookup_cached("example.test");
    let second = cap.lookup_cached("example.test");
    // A fetch the lookups had scheduled would run on the blocking pool
    // while this awaited one does, and show on the first mock.
    torchsnap_base::best_effort::discard(
        cap.fetch_async("other.test").expect("valid").await,
        "the test counts requests, not the result",
    );

    assert!(matches!(first, Ok(LookupResult::Pending)), "{first:?}");
    assert!(matches!(second, Ok(LookupResult::Pending)), "{second:?}");
    assert_eq!(cold.calls(), 0, "the cold lookup fetched");
    assert!(other.calls() >= 1, "the awaited fetch did not run");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cache_lookup_of_an_invalid_domain_is_an_error() {
    let (cap, _server, _tmp, _notifier) = cap_over_mock();

    let error = cap.lookup_cached("https://example.com").unwrap_err();

    assert!(matches!(error, WebsiteMetadataCapError::InvalidDomain(_)));
}
