// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Integration tests for `WebsiteMetadataService`.
//!
//! Tests stand up a real `httpmock::MockServer`, point the service's
//! URL builder at it, and exercise the public API end-to-end. Mocks
//! are routed by per-domain path prefixes so multiple domains can
//! coexist on the same mock server.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use httpmock::MockServer;
use httpmock::prelude::*;
use tempfile::TempDir;

use super::{
    LookupError, LookupMode, LookupResult, RETENTION_INTERVAL, WebsiteMetadataService, client,
};
use crate::network::{GuardedResolver, Lookup};
use std::time::Duration;
use torchsnap_base::settings::notifier::SettingsNotifier;

// =========================================================
// Test harness
// =========================================================

/// All state needed to run a service test: the mock HTTP server,
/// a temporary directory that owns the cache + favicon files,
/// the settings notifier (kept alive so the watch thread stays
/// healthy), and the service itself.
pub(super) struct TestEnv {
    pub server: MockServer,
    pub service: Arc<WebsiteMetadataService>,
    // Kept alive — both own resources the service depends on. Never
    // read directly; the `Drop` order matters (service must drop first).
    _tmp: TempDir,
    _notifier: SettingsNotifier,
}

/// Build a service rooted at a fresh temp dir, with its URL builder
/// pointing at the given mock server. The service treats the input
/// domain as an opaque key — tests register routes at
/// `/<domain>/...` on the mock server and the URL builder emits
/// matching URLs.
pub(super) fn new_test_env() -> TestEnv {
    new_test_env_with_urls(|server_base, domain, path| format!("{server_base}/{domain}{path}"))
}

/// [`new_test_env`] with its own URL builder, which is told the mock
/// server's base URL. A builder that waits or panics steers the leader of
/// a fetch from the outside.
pub(super) fn new_test_env_with_urls(
    urls: impl Fn(&str, &str, &str) -> String + Send + Sync + 'static,
) -> TestEnv {
    let server = MockServer::start();
    let tmp = TempDir::new().expect("create test temp dir");
    let notifier = SettingsNotifier::new();

    let server_base = server.base_url();
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service");
    let service = service.with_url_builder(move |domain, path| urls(&server_base, domain, path));

    TestEnv {
        server,
        service: Arc::new(service),
        _tmp: tmp,
        _notifier: notifier,
    }
}

/// Build a 16×16 solid-colour PNG at runtime. The `image` crate's
/// WebP encoder rejects 1×1 inputs (post-resize), so use a slightly
/// larger image when the favicon path goes through `process_icon`.
pub(super) fn make_png_bytes() -> Vec<u8> {
    use image::{ImageBuffer, ImageFormat, Rgba};
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(16, 16, Rgba([0, 128, 255, 255]));
    let mut bytes: Vec<u8> = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("encode test PNG");
    bytes
}

pub(super) fn html_with_metadata(title: &str, desc: &str, favicon_path: &str) -> String {
    format!(
        r#"<!doctype html><html><head>
            <title>{title}</title>
            <meta name="description" content="{desc}" />
            <link rel="icon" type="image/png" href="{favicon_path}" />
        </head><body></body></html>"#
    )
}

/// Run `service.lookup(domain, Blocking)` on the tokio blocking pool.
///
/// `Http::send()` calls `Handle::block_on` internally, which panics
/// when called from a tokio worker thread. Production callers are
/// always on `spawn_blocking` tasks; tests need the same dispatch.
pub(super) async fn blocking_lookup(
    service: &Arc<WebsiteMetadataService>,
    domain: &str,
) -> LookupResult {
    let svc = Arc::clone(service);
    let domain = domain.to_string();
    tokio::task::spawn_blocking(move || svc.lookup(&domain, LookupMode::Blocking))
        .await
        .expect("blocking task panicked")
        .expect("valid domain")
}

// =========================================================
// Happy-path lookup tests
// =========================================================

#[tokio::test(flavor = "multi_thread")]
async fn lookup_blocking_returns_hit_for_complete_metadata() {
    let env = new_test_env();
    let domain = "example.test";

    let _page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/html; charset=utf-8")
            .body(html_with_metadata(
                "Example Title",
                "An example page",
                "/icon.png",
            ));
    });
    let _icon_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/icon.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let result = blocking_lookup(&env.service, domain).await;

    let meta = match result {
        LookupResult::Hit(m) => m,
        other => panic!("expected Found, got {other:?}"),
    };
    assert_eq!(meta.title.as_deref(), Some("Example Title"));
    assert_eq!(meta.description.as_deref(), Some("An example page"));
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_blocking_returns_unreachable_or_no_data_for_failed_fetch() {
    let env = new_test_env();
    let domain = "broken.test";

    // No page mock registered — httpmock returns 404 for unknown paths.
    // Favicon fallback paths also miss, so the result is Unreachable
    // (server replies but content-type isn't text/html).
    let _page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(500);
    });

    match blocking_lookup(&env.service, domain).await {
        // 500 with no content-type → fetch_page_metadata succeeds at the
        // HTTP layer (returns NotHtml), so we hit the fallback-favicon
        // path. With no favicons registered either, ReachableNoData.
        LookupResult::ReachableNoData | LookupResult::Unreachable => {}
        other => panic!("expected ReachableNoData/Unreachable, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_caches_result_so_second_call_skips_network() {
    let env = new_test_env();
    let domain = "cached.test";

    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("T", "D", "/i.png"));
    });
    let _icon_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/i.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let _ = blocking_lookup(&env.service, domain).await;
    let _ = blocking_lookup(&env.service, domain).await;

    // Page should have been fetched exactly once — the second call
    // is served from the SQLite cache.
    page_mock.assert_calls(1);
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_caches_reachable_no_data_response() {
    let env = new_test_env();
    let domain = "noisy.test";

    // 200 with text/plain → fetch returns NotHtml → service writes a
    // `ReachableNoData` row to SQLite, so the second call short-circuits
    // without another network request.
    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/plain")
            .body("nope");
    });

    let _ = blocking_lookup(&env.service, domain).await;
    let _ = blocking_lookup(&env.service, domain).await;

    page_mock.assert_calls(1);
}

// =========================================================
// Coalescing tests
//
// These exercise `fetch_coalesced`: concurrent callers for the
// same domain must share a single network request; concurrent
// callers for different domains must not interfere; a panicking
// leader must unblock subscribers via `LeaderGuard`.
// =========================================================

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_blocking_lookups_for_same_domain_issue_one_request() {
    let env = new_test_env();
    let domain = "shared.test";

    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        // Small delay so concurrent callers reliably register as
        // subscribers before the leader publishes.
        then.status(200)
            .header("content-type", "text/html")
            .delay(std::time::Duration::from_millis(150))
            .body(html_with_metadata("Title", "Desc", "/i.png"));
    });
    let _icon_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/i.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    // 8 concurrent blocking-mode fetches for the same domain.
    let mut handles = Vec::new();
    for _ in 0..8 {
        let svc = Arc::clone(&env.service);
        let d = domain.to_string();
        handles.push(tokio::task::spawn_blocking(move || {
            svc.lookup(&d, LookupMode::Blocking).expect("valid domain")
        }));
    }
    for h in handles {
        let result = h.await.expect("task panicked");
        match result {
            LookupResult::Hit(m) => {
                assert_eq!(m.title.as_deref(), Some("Title"));
            }
            other => panic!("expected Hit, got {other:?}"),
        }
    }

    // Single network request despite eight concurrent callers.
    page_mock.assert_calls(1);
}

#[tokio::test(flavor = "multi_thread")]
async fn different_domains_do_not_coalesce() {
    let env = new_test_env();

    let mock_a = env.server.mock(|when, then| {
        when.method(GET).path("/a.test/");
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("A", "DA", "/i.png"));
    });
    let mock_b = env.server.mock(|when, then| {
        when.method(GET).path("/b.test/");
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("B", "DB", "/i.png"));
    });
    // Both domains share an icon route — irrelevant to coalescing.
    let _icon_a = env.server.mock(|when, then| {
        when.method(GET).path("/a.test/i.png");
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });
    let _icon_b = env.server.mock(|when, then| {
        when.method(GET).path("/b.test/i.png");
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let svc_a = Arc::clone(&env.service);
    let svc_b = Arc::clone(&env.service);
    let task_a = tokio::task::spawn_blocking(move || {
        svc_a.lookup("a.test", LookupMode::Blocking).expect("valid")
    });
    let task_b = tokio::task::spawn_blocking(move || {
        svc_b.lookup("b.test", LookupMode::Blocking).expect("valid")
    });

    let result_a = task_a.await.expect("task a panicked");
    let result_b = task_b.await.expect("task b panicked");

    assert!(matches!(result_a, LookupResult::Hit(_)));
    assert!(matches!(result_b, LookupResult::Hit(_)));

    mock_a.assert_calls(1);
    mock_b.assert_calls(1);
}

#[tokio::test(flavor = "multi_thread")]
async fn cached_lookup_during_in_flight_blocking_coalesces() {
    let env = new_test_env();
    let domain = "shared2.test";

    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/html")
            .delay(std::time::Duration::from_millis(150))
            .body(html_with_metadata("Title", "Desc", "/i.png"));
    });
    let _icon_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/i.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let svc1 = Arc::clone(&env.service);
    let svc2 = Arc::clone(&env.service);
    let leader = tokio::task::spawn_blocking(move || {
        svc1.lookup(domain, LookupMode::Blocking).expect("valid")
    });

    // Wait briefly so the leader registers in `in_flight` before the
    // background fetch is triggered.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;

    // Cached-mode lookup spawns a background fetch — coalescing inside
    // `fetch_coalesced` joins the in-flight leader as a subscriber and
    // exits without a second network call. The caller still gets
    // `Pending` immediately (no SQLite row exists yet).
    let cached_result = svc2.lookup(domain, LookupMode::CacheOnly).expect("valid");
    assert!(matches!(cached_result, LookupResult::Pending));

    let _ = leader.await.expect("leader panicked");

    // Sleep just long enough for any duplicate-fetch task to have
    // started, in case coalescing is broken.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    page_mock.assert_calls(1);
}

/// How the page URL builder of a test leader behaves on its first call for
/// one domain.
struct ArmedLeader {
    domain: &'static str,
    /// Told when the leader is inside the builder, so it has registered in
    /// `in_flight`.
    entered: Mutex<mpsc::Sender<()>>,
    /// The leader waits here. A test that fails drops the sender, which
    /// ends the wait, so the leader ends instead of holding the runtime.
    gate: Option<Mutex<mpsc::Receiver<()>>>,
    armed: AtomicBool,
}

impl ArmedLeader {
    /// What the page URL builder does: the first page URL of the armed
    /// domain announces itself, waits for the gate and panics. Every other
    /// URL points at the mock server.
    fn urls(self: &Arc<Self>) -> impl Fn(&str, &str, &str) -> String + Send + Sync + 'static {
        let this = Arc::clone(self);
        move |server_base, domain, path| {
            if domain == this.domain && path == "/" && this.armed.swap(false, Ordering::SeqCst) {
                torchsnap_base::best_effort::discard(
                    this.entered.lock().expect("not poisoned").send(()),
                    "a test that stopped listening is already over",
                );
                if let Some(gate) = &this.gate {
                    // An `Err` is the test ending early; the panic below is
                    // the same either way.
                    torchsnap_base::best_effort::discard(
                        gate.lock().expect("not poisoned").recv(),
                        "a dropped gate is a test that ended early",
                    );
                }
                panic!("test-induced panic for {domain}");
            }
            format!("{server_base}/{domain}{path}")
        }
    }
}

/// The in-flight handle of `domain` has been cloned `wanted` times: the
/// map's entry, the leader's two, and one per subscriber that registered.
fn wait_for_handles(env: &TestEnv, domain: &str, wanted: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let count = env
            .service
            .in_flight
            .lock()
            .expect("in_flight not poisoned")
            .get(domain)
            .map(Arc::strong_count);
        if count == Some(wanted) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the subscribers never registered: {count:?}"
        );
        std::thread::yield_now();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leader_panic_unblocks_subscribers_with_unreachable() {
    let domain = "boom.test";
    let (entered_tx, entered) = mpsc::channel();
    let (open_gate, gate) = mpsc::channel::<()>();
    let leader_rig = Arc::new(ArmedLeader {
        domain,
        entered: Mutex::new(entered_tx),
        gate: Some(Mutex::new(gate)),
        armed: AtomicBool::new(true),
    });
    let env = new_test_env_with_urls(leader_rig.urls());

    let svc1 = Arc::clone(&env.service);
    let leader = tokio::task::spawn_blocking(move || {
        svc1.lookup(domain, LookupMode::Blocking).expect("valid")
    });
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the leader reaches its fetch");

    // Subscribers run on threads of their own: one that stays parked must
    // fail the test by the timeout below, not hold the runtime's drop.
    let (results_tx, results) = mpsc::channel();
    for _ in 0..2 {
        let svc = Arc::clone(&env.service);
        let results_tx = results_tx.clone();
        std::thread::spawn(move || {
            let result = svc.lookup(domain, LookupMode::Blocking).expect("valid");
            torchsnap_base::best_effort::discard(
                results_tx.send(result),
                "a test that failed early stopped listening",
            );
        });
    }
    wait_for_handles(&env, domain, 5);
    open_gate.send(()).expect("the leader waits");

    // Leader's spawn_blocking task surfaces the panic as a JoinError.
    let leader_outcome = leader.await;
    assert!(
        leader_outcome.is_err(),
        "leader task should have panicked, got {leader_outcome:?}"
    );

    // Subscribers must NOT panic: they receive the LeaderGuard fallback.
    for _ in 0..2 {
        let result = results
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a subscriber is left parked");
        assert!(matches!(result, LookupResult::Unreachable), "{result:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lookup_that_starts_after_the_leader_panicked_does_not_panic_too() {
    // The panic is for the one fetch that was armed. A caller that arrives
    // after the leader's panic found `in_flight` empty and runs the fetch
    // itself, which must not panic again.
    let domain = "boom-once.test";
    let (entered_tx, _entered) = mpsc::channel();
    let leader_rig = Arc::new(ArmedLeader {
        domain,
        entered: Mutex::new(entered_tx),
        gate: None,
        armed: AtomicBool::new(true),
    });
    let env = new_test_env_with_urls(leader_rig.urls());

    let svc = Arc::clone(&env.service);
    let leader = tokio::task::spawn_blocking(move || {
        svc.lookup(domain, LookupMode::Blocking).expect("valid")
    })
    .await;
    assert!(leader.is_err(), "the armed fetch panics: {leader:?}");

    let late = blocking_lookup(&env.service, domain).await;

    // The mock server has no route, so the fetch itself finds nothing.
    assert!(matches!(late, LookupResult::ReachableNoData), "{late:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn coalescing_clears_in_flight_after_completion() {
    // After a fetch finishes, the in_flight entry must be removed so
    // subsequent fetches for the same domain — once cache expires —
    // can issue a fresh request rather than coalescing forever.
    let env = new_test_env();
    let domain = "cleared.test";

    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/plain")
            .body("plain");
    });

    // First call writes a ReachableNoData row to SQLite.
    let _ = blocking_lookup(&env.service, domain).await;

    // The second call hits SQLite and never enters fetch_coalesced.
    // What we actually verify here is that in_flight is empty after
    // the leader completes (no leftover entry).
    {
        let map = env
            .service
            .in_flight
            .lock()
            .expect("in_flight not poisoned");
        assert!(
            map.is_empty(),
            "in_flight should be empty after leader completion"
        );
    }
    page_mock.assert_calls(1);
}

// =========================================================
// Cached-mode tests
// =========================================================

#[tokio::test(flavor = "multi_thread")]
async fn a_cache_only_lookup_returns_hit_when_cached() {
    // Pre-populate the cache via a Blocking lookup, then a CacheOnly
    // lookup must answer Hit without any network round-trip.
    let env = new_test_env();
    let domain = "preheated.test";

    let page_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("T", "D", "/i.png"));
    });
    let _icon_mock = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/i.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let _ = blocking_lookup(&env.service, domain).await;
    let cached = env
        .service
        .lookup(domain, LookupMode::CacheOnly)
        .expect("valid");
    assert!(matches!(cached, LookupResult::Hit(_)));

    // Only one network round-trip happened.
    page_mock.assert_calls(1);
}

/// A favicon stored in an earlier run reaches the launcher through the
/// cache. Its row names where it was fetched from, so the store learns
/// the website whose share the launcher's decode takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_cached_favicon_tells_the_store_its_website() {
    let env = new_test_env();
    let domain = "restarted.test";
    let _page_mock = mock_page_and_icon(&env, domain);
    assert!(matches!(
        blocking_lookup(&env.service, domain).await,
        LookupResult::Hit(_)
    ));

    // A service of the next run, on the same files.
    let notifier = SettingsNotifier::new();
    let restarted = Arc::new(
        WebsiteMetadataService::new(env._tmp.path().to_path_buf(), &notifier, 30)
            .expect("construct service"),
    );
    let LookupResult::Hit(metadata) = restarted
        .lookup(domain, LookupMode::CacheOnly)
        .expect("valid")
    else {
        panic!("the cached row was not found");
    };
    let favicon = metadata.favicon.expect("the row has a stored favicon");

    let host = url::Url::parse(&env.server.base_url())
        .expect("the mock server has a URL")
        .host_str()
        .expect("the mock server has a host")
        .to_owned();
    assert_eq!(
        restarted.favicon_store().website_of(favicon.key()),
        Some(crate::images::image_pool::DecodeSource::Website(host))
    );
}

// =========================================================
// Domain validation tests
//
// These exercise `validate_domain` via the public API. The
// underlying helper is private; testing through `lookup` keeps
// the validation contract observable from the public surface.
// =========================================================

fn assert_invalid(env: &TestEnv, input: &str) {
    let err = env.service.lookup(input, LookupMode::Blocking).unwrap_err();
    match err {
        LookupError::InvalidDomain(_) => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_empty_domain() {
    let env = new_test_env();
    assert_invalid(&env, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_oversized_domain() {
    let env = new_test_env();
    let too_long: String = "a".repeat(254);
    assert_invalid(&env, &too_long);
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_domain_with_scheme_separator() {
    let env = new_test_env();
    assert_invalid(&env, "https://example.com");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_domain_with_path() {
    let env = new_test_env();
    assert_invalid(&env, "example.com/path");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_domain_with_port() {
    let env = new_test_env();
    assert_invalid(&env, "example.com:8080");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_domain_with_whitespace() {
    let env = new_test_env();
    assert_invalid(&env, "example .com");
    assert_invalid(&env, "example.com\n");
    assert_invalid(&env, "\texample.com");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_domain_with_null_byte() {
    let env = new_test_env();
    assert_invalid(&env, "example\0.com");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_rejects_leading_or_trailing_dot() {
    let env = new_test_env();
    assert_invalid(&env, ".example.com");
    assert_invalid(&env, "example.com.");
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_accepts_idn_punycode() {
    // Punycode domains are pure ASCII; the host should accept them
    // as it does any other syntactically valid bare domain. The
    // network mock doesn't have a route for this name — we only
    // verify that validation passes, not that the fetch succeeds.
    let env = new_test_env();
    let domain = "xn--bcher-kva.example";

    // Wrap in spawn_blocking because the Blocking lookup ultimately
    // calls `Http::send` → `Handle::block_on`, which must not run on
    // a tokio worker thread.
    let svc = Arc::clone(&env.service);
    let d = domain.to_string();
    let r = tokio::task::spawn_blocking(move || svc.lookup(&d, LookupMode::Blocking))
        .await
        .expect("task panicked");
    assert!(r.is_ok(), "punycode domain rejected: {r:?}");
}

#[test]
fn an_invalid_domain_names_the_domain() {
    let error = LookupError::InvalidDomain("https://example.com".into());

    assert_eq!(error.to_string(), "invalid domain: https://example.com");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_cache_clear_names_the_cache_and_keeps_the_database_error() {
    let env = new_test_env();
    env.service
        .db
        .execute("DROP TABLE website_metadata", &[])
        .expect("drop the cache table");

    let error = env.service.clear_cache().expect_err("the table is gone");

    let chain = format!("{error:#}");
    assert!(
        chain.starts_with("clear the website metadata cache: delete the cached website metadata: "),
        "{chain}"
    );
    assert!(chain.contains("no such table"), "{chain}");
}

// =========================================================
// Retention
// =========================================================

#[test]
fn a_failed_key_query_leaves_the_favicon_files_alone() {
    let env = new_test_env();
    let stored = env
        .service
        .favicons
        .store("https://example.test/i.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("favicon stored");
    env.service
        .db
        .execute("DROP TABLE website_metadata", &[])
        .expect("drop the table");

    env.service.retention_pass(30);

    assert!(
        env.service
            .favicons
            .resolve(&stored.key, &stored.ext)
            .is_some(),
        "the keys in use are unknown, so no favicon may be treated as an orphan"
    );
}

fn manual_work() -> (
    Arc<torchsnap_base::recurring::ManualTime>,
    torchsnap_base::recurring::RecurringWork,
) {
    let time = torchsnap_base::recurring::ManualTime::at_epoch_plus(1_000_000);
    let work = torchsnap_base::recurring::RecurringWork::new(
        Arc::clone(&time) as Arc<dyn torchsnap_base::recurring::Timers>
    );
    (time, work)
}

#[test]
fn the_retention_job_runs_soon_after_the_start_and_removes_the_orphaned_favicons() {
    let env = new_test_env();
    let orphan = env
        .service
        .favicons
        .store("https://example.test/i.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("favicon stored");
    let (time, work) = manual_work();
    env.service.start_retention(&work);

    time.advance(Duration::from_secs(60));
    assert!(
        env.service
            .favicons
            .resolve(&orphan.key, &orphan.ext)
            .is_some(),
        "not within the first minute"
    );
    time.advance(Duration::from_secs(9 * 60));

    assert!(
        env.service
            .favicons
            .resolve(&orphan.key, &orphan.ext)
            .is_none(),
        "the cleanup ran within ten minutes"
    );
}

#[test]
fn the_retention_job_runs_again_every_thirty_minutes() {
    let env = new_test_env();
    let (time, work) = manual_work();
    env.service.start_retention(&work);
    time.advance(Duration::from_secs(10 * 60));
    let orphan = env
        .service
        .favicons
        .store("https://example.test/j.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("favicon stored");

    time.advance(RETENTION_INTERVAL);

    assert!(
        env.service
            .favicons
            .resolve(&orphan.key, &orphan.ext)
            .is_none()
    );
}

#[test]
fn the_retention_job_follows_the_ttl_setting_of_the_moment() {
    let env = new_test_env();
    env.service
        .db
        .execute(
            "INSERT INTO website_metadata (domain, fetched_at) \
             VALUES ('old.test', strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-10 days'))",
            &[],
        )
        .expect("insert an old row");
    let (time, work) = manual_work();
    env.service.start_retention(&work);
    env.service.cache_ttl_days.store(5, Ordering::Relaxed);

    time.advance(Duration::from_secs(10 * 60));

    let rows: Vec<String> = env
        .service
        .db
        .query_map("SELECT domain FROM website_metadata", &[], |row| {
            Ok(row.get::<String>(0).unwrap_or_default())
        })
        .expect("reads the rows");
    assert!(rows.is_empty(), "{rows:?}");
}

#[test]
fn teardown_ends_the_retention_job_and_its_armed_fire() {
    let env = new_test_env();
    let (time, work) = manual_work();
    env.service.start_retention(&work);

    env.service.teardown();

    assert_eq!(time.armed_live(), 0);
}

#[test]
fn the_retention_job_does_not_keep_the_service_alive() {
    let env = new_test_env();
    let (time, work) = manual_work();
    env.service.start_retention(&work);
    let weak = Arc::downgrade(&env.service);

    let TestEnv { service, .. } = env;
    drop(service);

    assert!(weak.upgrade().is_none());
    time.advance(Duration::from_secs(10 * 60));
}

// =========================================================
// An unavailable image pool
// =========================================================

/// Both threads of a pool of the test's own, held until the gates drop.
struct HeldPool {
    pool: &'static crate::images::image_pool::ImagePool,
    /// Whether the pool is still held, for the waiter of the favicon store.
    still_held: Arc<std::sync::atomic::AtomicBool>,
    gates: Vec<std::sync::mpsc::Sender<()>>,
    jobs: Vec<crate::images::image_pool::PoolJob<()>>,
}

impl HeldPool {
    fn new() -> Self {
        let pool: &'static crate::images::image_pool::ImagePool = Box::leak(Box::new(
            crate::images::image_pool::ImagePool::new(2)
                .with_start_grace(std::time::Duration::ZERO),
        ));
        let (entered, entered_at) = std::sync::mpsc::channel::<()>();
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for _ in 0..2 {
            let (gate, held_at) = std::sync::mpsc::channel::<()>();
            let entered = entered.clone();
            gates.push(gate);
            jobs.push(
                pool.spawn(move || {
                    torchsnap_base::best_effort::discard(entered.send(()), "the test may be over");
                    torchsnap_base::best_effort::discard(
                        held_at.recv_timeout(std::time::Duration::from_secs(30)),
                        "an opened or dropped gate",
                    );
                })
                .expect("the pool has room"),
            );
        }
        // Both threads are busy before the test submits anything.
        for _ in 0..2 {
            entered_at
                .recv_timeout(std::time::Duration::from_secs(30))
                .expect("a held job starts");
        }
        Self {
            pool,
            still_held: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            gates,
            jobs,
        }
    }

    /// Opens the gates and waits until the threads are free again.
    async fn release(&mut self) {
        self.still_held
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.gates.clear();
        for job in self.jobs.drain(..) {
            job.await.expect("the held job does not panic");
        }
    }
}

/// A test environment whose service decodes favicons on `pool`, waits
/// 100 ms for a decode and keeps an unavailable result for `ttl`.
fn new_test_env_on(held: &HeldPool, ttl: std::time::Duration) -> TestEnv {
    let pool = held.pool;
    let still_held = Arc::clone(&held.still_held);
    let server = MockServer::start();
    let tmp = TempDir::new().expect("create test temp dir");
    let notifier = SettingsNotifier::new();
    let server_base = server.base_url();
    let favicons = super::favicon_store::FaviconStore::with_decode_pool(
        tmp.path().join("favicons"),
        pool,
        std::time::Duration::from_secs(30),
        ttl,
    )
    // While the pool is held the wait gives up at once, since the favicon
    // job is queued behind the two held ones; after that the wait is real.
    .with_waiter(std::sync::Arc::new(move |receiver, _| {
        if still_held.load(std::sync::atomic::Ordering::SeqCst) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        } else {
            receiver.recv_timeout(std::time::Duration::from_secs(30))
        }
    }));
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service")
        .with_url_builder(move |domain, path| format!("{server_base}/{domain}{path}"))
        .with_favicon_store(favicons, ttl);
    TestEnv {
        server,
        service: Arc::new(service),
        _tmp: tmp,
        _notifier: notifier,
    }
}

fn mock_page_and_icon<'a>(env: &'a TestEnv, domain: &str) -> httpmock::Mock<'a> {
    let page = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("Title", "Description", "i.png"));
    });
    env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/i.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });
    page
}

#[tokio::test(flavor = "multi_thread")]
async fn a_favicon_the_pool_could_not_decode_is_not_kept_as_no_favicon() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::from_secs(3600));
    let domain = "stalled.test";
    let _page = mock_page_and_icon(&env, domain);

    let result = blocking_lookup(&env.service, domain).await;

    match result {
        LookupResult::Hit(meta) => assert_eq!(meta.title.as_deref(), Some("Title")),
        other => panic!("expected the page's metadata, got {other:?}"),
    }
    assert!(
        super::cache::lookup(&env.service.db, domain, 30).is_none(),
        "a favicon missing because the pool was unavailable was cached as missing"
    );
    held.release().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lookups_while_the_pool_is_unavailable_make_one_page_request() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::from_secs(3600));
    let domain = "burst.test";
    let page = mock_page_and_icon(&env, domain);

    let first = blocking_lookup(&env.service, domain).await;
    let second = blocking_lookup(&env.service, domain).await;

    assert!(matches!(first, LookupResult::Hit(_)), "{first:?}");
    assert!(matches!(second, LookupResult::Hit(_)), "{second:?}");
    page.assert_calls(1);
    held.release().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_favicon_is_stored_once_the_pool_is_back_and_the_kept_result_expired() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::ZERO);
    let domain = "recovers.test";
    let page = mock_page_and_icon(&env, domain);

    let first = blocking_lookup(&env.service, domain).await;
    assert!(matches!(first, LookupResult::Hit(_)), "{first:?}");
    held.release().await;
    let second = blocking_lookup(&env.service, domain).await;

    page.assert_calls(2);
    let meta = match second {
        LookupResult::Hit(meta) => meta,
        other => panic!("expected the metadata, got {other:?}"),
    };
    assert!(
        meta.favicon.is_some(),
        "the favicon was not stored after the pool recovered"
    );
    let row = super::cache::lookup(&env.service.db, domain, 30).expect("the result is cached");
    assert!(row.favicon_key.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_the_cache_forgets_the_kept_result_and_the_stall() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::from_secs(3600));
    let domain = "cleared.test";
    let _page = mock_page_and_icon(&env, domain);
    blocking_lookup(&env.service, domain).await;
    assert!(
        env.service.favicons.is_stalled(),
        "the lookup stalled the store"
    );

    env.service.clear_cache().expect("the cache clears");

    assert!(
        env.service
            .favicon_unavailable
            .lock()
            .expect("not poisoned")
            .is_empty(),
        "a kept result survived the clear"
    );
    assert!(
        !env.service.favicons.is_stalled(),
        "the stall survived the clear"
    );
    held.release().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn expired_kept_results_are_pruned_when_another_is_kept() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::ZERO);
    for domain in ["a.test", "b.test", "c.test"] {
        let _page = mock_page_and_icon(&env, domain);
        blocking_lookup(&env.service, domain).await;
    }

    let kept = env
        .service
        .favicon_unavailable
        .lock()
        .expect("not poisoned")
        .len();
    assert!(kept <= 1, "{kept} expired results are still kept");
    held.release().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fallback_search_stops_at_a_candidate_the_pool_could_not_decode() {
    let mut held = HeldPool::new();
    let env = new_test_env_on(&held, std::time::Duration::from_secs(3600));
    let domain = "api.test";
    let _page = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "application/json")
            .body("{}");
    });
    let _png = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/favicon.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });
    let ico = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/favicon.ico"));
        then.status(200)
            .header("content-type", "image/x-icon")
            .body(make_png_bytes());
    });

    let result = blocking_lookup(&env.service, domain).await;

    assert!(
        matches!(result, LookupResult::ReachableNoData),
        "{result:?}"
    );
    ico.assert_calls(0);
    assert!(
        super::cache::lookup(&env.service.db, domain, 30).is_none(),
        "a result without a favicon only for want of the pool was cached"
    );
    held.release().await;
}

/// A test environment over a favicon store the test built.
fn new_test_env_with_store(
    build: impl FnOnce(std::path::PathBuf) -> super::favicon_store::FaviconStore,
) -> TestEnv {
    let server = MockServer::start();
    let tmp = TempDir::new().expect("create test temp dir");
    let notifier = SettingsNotifier::new();
    let server_base = server.base_url();
    let favicons = build(tmp.path().join("favicons"));
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service")
        .with_url_builder(move |domain, path| format!("{server_base}/{domain}{path}"))
        .with_favicon_store(favicons, std::time::Duration::from_secs(3600));
    TestEnv {
        server,
        service: Arc::new(service),
        _tmp: tmp,
        _notifier: notifier,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fallback_search_stops_at_a_candidate_that_hangs_the_decoder() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;

    let calls = Arc::new(AtomicUsize::new(0));
    let (gate, at) = channel::<()>();
    let at = std::sync::Mutex::new(at);
    let (entered, entered_at) = channel::<()>();
    let entered = std::sync::Mutex::new(entered);
    let entered_at = std::sync::Mutex::new(entered_at);
    let counted = Arc::clone(&calls);
    let pool: &'static crate::images::image_pool::ImagePool = Box::leak(Box::new(
        crate::images::image_pool::ImagePool::new(2).with_start_grace(std::time::Duration::ZERO),
    ));
    let env = new_test_env_with_store(move |dir| {
        super::favicon_store::FaviconStore::with_decode_pool(
            dir,
            pool,
            std::time::Duration::from_secs(30),
            std::time::Duration::ZERO,
        )
        .with_decoder(Arc::new(move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            torchsnap_base::best_effort::discard(
                entered.lock().expect("no panic holds it").send(()),
                "the test may be over",
            );
            torchsnap_base::best_effort::discard(
                at.lock()
                    .expect("no panic holds it")
                    .recv_timeout(std::time::Duration::from_secs(30)),
                "an opened or dropped gate",
            );
            None
        }))
        .with_waiter(Arc::new(move |_, _| {
            entered_at
                .lock()
                .expect("no panic holds it")
                .recv_timeout(std::time::Duration::from_secs(30))
                .expect("the decoder starts");
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        }))
    });
    let domain = "hang.test";
    let _page = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/"));
        then.status(200)
            .header("content-type", "application/json")
            .body("{}");
    });
    let _first = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/favicon.svg"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });
    let second = env.server.mock(|when, then| {
        when.method(GET).path(format!("/{domain}/favicon.png"));
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });

    let result = blocking_lookup(&env.service, domain).await;

    assert!(
        matches!(result, LookupResult::ReachableNoData),
        "{result:?}"
    );
    second.assert_calls(0);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "one domain took one thread"
    );
    assert!(
        super::cache::lookup(&env.service.db, domain, 30).is_some(),
        "the domain settles without a favicon, in the cache"
    );
    drop(gate);
}

// =========================================================
// Private addresses
//
// A gadget chooses the domain, and whoever serves the page chooses where
// it redirects and which favicon it names. None of the three may lead to
// the user's computer or the local network.
// =========================================================

/// A service with the guard of the app that asks `port` of a domain over
/// plain HTTP.
fn guarded_service(port: u16) -> (Arc<WebsiteMetadataService>, TempDir) {
    let (service, tmp) = service_with_guard(port);
    (Arc::new(service), tmp)
}

/// The same with `resolver` in place of the system's, under which a test
/// gives a name any address.
fn service_resolving_with(
    port: u16,
    resolver: GuardedResolver,
) -> (Arc<WebsiteMetadataService>, TempDir) {
    let (mut service, tmp) = service_with_guard(port);
    service.http = client()
        .public_addresses_only(resolver)
        .build()
        .expect("the client builds");
    (Arc::new(service), tmp)
}

fn service_with_guard(port: u16) -> (WebsiteMetadataService, TempDir) {
    let tmp = TempDir::new().expect("create test temp dir");
    let mut service =
        WebsiteMetadataService::new(tmp.path().to_path_buf(), &SettingsNotifier::new(), 30)
            .expect("construct service");
    service.url_for_path = Box::new(move |domain, path| format!("http://{domain}:{port}{path}"));
    (service, tmp)
}

/// Answers every name with the loopback address.
fn loopback_lookup() -> Lookup {
    Arc::new(|_| Box::pin(async { Ok(vec![std::net::Ipv4Addr::LOCALHOST.into()]) }))
}

/// A service for which `example.test` is `site`, as if it were a website on
/// the internet.
fn guarded_service_beside(site: &MockServer) -> (Arc<WebsiteMetadataService>, TempDir) {
    let public = vec!["example.test".to_owned()];
    service_resolving_with(
        site.port(),
        GuardedResolver::new(false, public, loopback_lookup()),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_domain_that_is_a_private_address_is_never_asked() {
    let server = MockServer::start();
    let page = server.mock(|when, then| {
        when.any_request();
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("Router", "Internal", "/icon.png"));
    });
    let (service, _tmp) = guarded_service(server.port());

    // The last two are other ways to write 127.0.0.1.
    for domain in ["127.0.0.1", "localhost", "127.1", "2130706433"] {
        let result = blocking_lookup(&service, domain).await;

        assert!(
            matches!(result, LookupResult::Unreachable),
            "{domain}: {result:?}"
        );
        assert_eq!(page.calls(), 0, "{domain} was asked");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_domain_that_resolves_to_a_private_address_is_never_asked() {
    let server = MockServer::start();
    let page = server.mock(|when, then| {
        when.any_request();
        then.status(200);
    });
    let (service, _tmp) = service_resolving_with(
        server.port(),
        GuardedResolver::new(false, Vec::new(), loopback_lookup()),
    );

    let result = blocking_lookup(&service, "router.example").await;

    assert!(matches!(result, LookupResult::Unreachable), "{result:?}");
    assert_eq!(page.calls(), 0, "the private address was asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_to_a_private_address_is_not_followed() {
    let site = MockServer::start();
    let internal = MockServer::start();
    let target = internal.mock(|when, then| {
        when.any_request();
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata("Router", "Internal", "/icon.png"));
    });
    site.mock(|when, then| {
        when.path("/");
        then.status(302).header("location", internal.url("/admin"));
    });
    let (service, _tmp) = guarded_service_beside(&site);

    let result = blocking_lookup(&service, "example.test").await;

    assert!(matches!(result, LookupResult::Unreachable), "{result:?}");
    assert_eq!(target.calls(), 0, "the private address was asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_favicon_at_a_private_address_is_not_fetched() {
    let site = MockServer::start();
    let internal = MockServer::start();
    let icon = internal.mock(|when, then| {
        when.any_request();
        then.status(200)
            .header("content-type", "image/png")
            .body(make_png_bytes());
    });
    site.mock(|when, then| {
        when.path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body(html_with_metadata(
                "Example",
                "A page",
                &internal.url("/icon.png"),
            ));
    });
    let (service, _tmp) = guarded_service_beside(&site);

    let result = blocking_lookup(&service, "example.test").await;

    let LookupResult::Hit(metadata) = result else {
        panic!("the page itself is public: {result:?}");
    };
    assert_eq!(metadata.title.as_deref(), Some("Example"));
    assert!(metadata.favicon.is_none());
    assert_eq!(icon.calls(), 0, "the private address was asked");
}
