// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget Runtime
//
// Architecture:
//
//   WasmRuntime (one per app, stateless service)
//    ├── compile(wasm_bytes) → Component
//    └── instantiate(gadget_id, &component, &LogContext)
//                                   → WasmGadgetInstance
//
//   CachedComponent (one per gadget, owned by bridge)
//    ├── acquire() → &Component  (deserialize from disk cache)
//    ├── release()               (drop in-memory, keep on disk)
//    └── instantiate() → WasmGadgetInstance
//
//   WasmGadgetInstance (one per gadget, owns Store + Gadget)
//    ├── enable() / disable()
//    ├── search(query) / update(events)
//    └── published() → the entries it published
//
// `WasmRuntime` is a stateless compile/instantiate service.
// `CachedComponent` wraps it with a disk-backed cache and
// acquire/release semantics for in-memory residency.
// =========================================================

// =========================================================
// Module layout
//
// `runtime` is split by concern:
//
//   - `engine`           — `WasmRuntime`: stateless
//                          compilation and instantiation.
//   - `cached_component` — `CachedComponent`: disk-backed
//                          compiled component cache with
//                          lazy acquire/release.
//   - `state`            — `GadgetState` struct (the wasmtime
//                          store data) plus constructors and
//                          the `WasiView` impl.
//   - `instance`         — `WasmGadgetInstance` lifecycle
//                          wrapper with guest-call dispatch.
//   - `host/`            — one file per WIT host import.
//
// Tests live in this file's `tests` module so all the
// integration tests share the fixture-loading helpers
// (`test_runtime()`, fixture WASM byte constants).
// =========================================================

pub mod cached_component;
pub(crate) mod clock;
pub mod engine;
pub(crate) mod epoch;
pub mod exports;
pub mod host;
pub mod instance;
pub(crate) mod lane;
pub mod limits;
pub(crate) mod requests;
pub(crate) mod slow;
pub mod state;
mod wasi_bounds;

#[cfg(test)]
mod bounds_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod request_tests;
#[cfg(test)]
mod session_request_tests;

pub use cached_component::CachedComponent;
pub use engine::WasmRuntime;
pub use host::sql::{SqlConfig, SqlHandleEntry};
pub use instance::WasmGadgetInstance;
pub use state::GadgetState;

/// A wasmtime error as an `anyhow::Error` that keeps its whole chain.
///
/// wasmtime's own `From` conversion to `anyhow` is behind a feature this
/// build leaves off, and `.context(..)` on a wasmtime result stays in
/// wasmtime's error type, so a host call that adds context first
/// converts through the boxed error.
pub(crate) fn into_anyhow(error: wasmtime::Error) -> anyhow::Error {
    anyhow::Error::from_boxed(error.into_boxed_dyn_error())
}

/// A component that did not compile. `Display` names the step. The
/// wasmtime error is the source, with its whole chain for the log.
///
/// The line Settings and the launcher notice show for a broken gadget
/// reads the step and wasmtime's outer message from `reason`, as it did
/// before the error kept its chain, and not wasmtime's innermost cause.
#[derive(Debug, thiserror::Error)]
#[error("compile WASM component")]
pub(crate) struct CompileFailed {
    outer_message: String,
}

impl CompileFailed {
    /// `error` converted with this step as its context.
    pub(crate) fn wrap(error: wasmtime::Error) -> anyhow::Error {
        let step = Self {
            outer_message: error.to_string(),
        };
        into_anyhow(error).context(step)
    }

    /// The step and wasmtime's outer message, `compile WASM component:
    /// failed to parse WebAssembly module`.
    pub(crate) fn reason(&self) -> String {
        format!("{self}: {}", self.outer_message)
    }
}

#[cfg(test)]
use std::sync::{Arc, Mutex};

#[cfg(test)]
use super::bindings;
#[cfg(test)]
use super::logging::channel::LogContext;
#[cfg(test)]
#[cfg(test)]
use wasmtime::component::Component;

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes of the committed `minimal-gadget` fixture. The
    /// fixture is a standalone `wasm32-wasip2` crate under
    /// `tests/fixtures/minimal-gadget/` whose guest
    /// implements every WIT export as a no-op. See that
    /// directory's README for rebuild instructions.
    const MINIMAL_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");

    /// Bytes of the committed `old-api-gadget` fixture, a component that
    /// imports an older version of the gadget interfaces than the linker
    /// offers.
    const OLD_API_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/old-api-gadget/old_api_gadget.wasm");

    /// Construct a bare `WasmRuntime` for tests. Engine-only
    /// — logging plumbing flows through `instantiate` via the
    /// `LogContext` argument, not through the runtime.
    fn test_runtime() -> Arc<WasmRuntime> {
        WasmRuntime::new().expect("WasmRuntime::new should succeed with default config")
    }

    /// Compile and return the minimal-gadget fixture component.
    fn compile_minimal(runtime: &WasmRuntime) -> Component {
        runtime
            .compile(MINIMAL_GADGET_WASM)
            .expect("compile minimal fixture")
    }

    #[test]
    fn compile_returns_component() {
        let runtime = test_runtime();
        let _component = compile_minimal(&runtime);
    }

    #[test]
    fn compile_then_instantiate_succeeds() {
        let runtime = test_runtime();
        let component = compile_minimal(&runtime);
        let instance = runtime
            .instantiate(
                "minimal",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("instantiate");
        instance.enable().expect("guest enable no-op");
    }

    /// Every guest call runs synchronously on the caller's thread, so a
    /// gadget's store allows no fiber: an async entry fails at once.
    #[test]
    fn a_gadget_store_holds_no_fiber() {
        let runtime = test_runtime();
        let component = compile_minimal(&runtime);
        let instance = runtime
            .instantiate(
                "minimal",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("instantiate");
        let mut store = instance.store.lock().expect("store not poisoned");
        let no_op = wasmtime::Func::wrap(&mut *store, || {});
        let executor = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a current-thread runtime builds");

        let outcome = executor.block_on(no_op.call_async(&mut *store, &[], &mut []));

        let error = outcome.expect_err("the store allows no fiber");
        assert!(
            error.to_string().contains("store limit of fibers"),
            "{error:#}"
        );
    }

    #[test]
    fn compile_invalid_bytes_errors() {
        let runtime = test_runtime();
        assert!(runtime.compile(b"not a wasm component at all").is_err());
    }

    #[test]
    fn a_failed_compile_keeps_the_engines_error_below_its_own_context() {
        let runtime = test_runtime();

        let error = runtime
            .compile(b"not a wasm component at all")
            .expect_err("not a component");

        assert_eq!(error.to_string(), "compile WASM component");
        assert!(error.chain().count() >= 2, "{error:#}");
        assert!(
            format!("{error:#}").starts_with("compile WASM component: "),
            "{error:#}"
        );
    }

    #[test]
    fn a_failed_instantiation_keeps_the_linker_error_below_its_own_context() {
        let runtime = test_runtime();
        let component = runtime
            .compile(OLD_API_GADGET_WASM)
            .expect("the old-API fixture compiles");

        let error = runtime
            .instantiate(
                "old-api",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .err()
            .expect("the linker lacks the 0.1.0 import");

        assert_eq!(error.to_string(), "instantiate WASM gadget");
        let chain = format!("{error:#}");
        assert!(
            chain.starts_with("instantiate WASM gadget: ")
                && chain.contains("component imports instance"),
            "{chain}"
        );
    }

    #[test]
    fn a_wasmtime_error_converts_with_its_whole_chain() {
        let trap = wasmtime::Error::msg("wasm trap: out of bounds")
            .context("while calling a guest export");

        let error = into_anyhow(trap).context("call the gadget's disable()");

        assert_eq!(error.to_string(), "call the gadget's disable()");
        assert_eq!(
            format!("{error:#}"),
            "call the gadget's disable(): while calling a guest export: wasm trap: out of bounds"
        );
        assert_eq!(error.root_cause().to_string(), "wasm trap: out of bounds");
    }

    #[test]
    fn instances_are_independent() {
        let runtime = test_runtime();
        let component = compile_minimal(&runtime);

        let first = runtime
            .instantiate(
                "minimal",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("first");
        let second = runtime
            .instantiate(
                "minimal",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("second");

        first.clear_caps();
        second
            .enable()
            .expect("second instance untouched by operations on the first");
    }

    // ---- console records of guest calls ---------------------

    use crate::console::{Level, Origin, Value};

    fn collecting_instance() -> (WasmGadgetInstance, crate::console::Collector) {
        let runtime = test_runtime();
        let component = compile_minimal(&runtime);
        let (log_ctx, collector) = LogContext::test_context_collecting();
        let instance = runtime
            .instantiate("minimal", &component, &log_ctx, test_caps())
            .expect("instantiate");
        (instance, collector)
    }

    #[test]
    fn a_guest_log_call_during_enable_carries_the_gadget_origin_guest_and_the_enable_op() {
        let (instance, collector) = collecting_instance();
        instance.enable().expect("enable");

        let records = collector.records();
        let guest = records
            .iter()
            .find(|r| r.origin == Origin::Guest)
            .expect("the fixture logs from enable");
        let host = records
            .iter()
            .find(|r| r.target == "gadget.enable")
            .expect("the host's enable record");
        assert_eq!(guest.message, "minimal gadget enabled");
        assert_eq!(guest.gadget.as_deref(), Some("minimal"));
        assert_eq!(guest.fields, vec![("answer".into(), Value::Int(42))]);
        assert!(guest.op.is_some());
        assert_eq!(
            guest.op, host.op,
            "the guest record belongs to the host's operation"
        );
        assert_eq!(host.origin, Origin::Host);
        assert_eq!(host.level, Level::Info);
        assert_eq!(host.message, "Enabled minimal");
        assert!(host.duration.is_some());
    }

    #[test]
    fn the_operation_slot_is_empty_between_guest_calls() {
        let (instance, _collector) = collecting_instance();
        instance.enable().expect("enable");
        instance.with_state_mut(|state| assert_eq!(state.current_op, None));
    }

    #[test]
    fn a_call_that_waits_for_the_store_reports_how_long() {
        let (instance, collector) = collecting_instance();
        let instance = Arc::new(instance);
        let holder = Arc::clone(&instance);
        let (locked, locked_rx) = std::sync::mpsc::channel();
        let hold = std::thread::spawn(move || {
            holder.with_state_mut(|_| {
                locked.send(()).expect("receiver alive");
                std::thread::sleep(std::time::Duration::from_millis(60));
            });
        });
        locked_rx.recv().expect("lock taken");
        instance.disable().expect("disable after the wait");
        hold.join().expect("holder joined");

        let record = collector
            .records()
            .into_iter()
            .find(|r| r.target == "gadget.disable")
            .expect("disable record");
        let wait = record
            .fields
            .iter()
            .find(|(key, _)| key == "wait")
            .map(|(_, value)| value.clone());
        match wait {
            Some(Value::Duration(d)) => assert!(d >= std::time::Duration::from_millis(30), "{d:?}"),
            other => panic!("expected a wait field, got {other:?}"),
        }
    }

    #[test]
    fn a_successful_search_writes_no_record() {
        let (instance, collector) = collecting_instance();
        instance
            .search("foo", None, crate::entry_store::SearchOrder::Latest)
            .expect("search");
        let written: Vec<_> = collector.records().into_iter().skip(1).collect();
        assert!(
            written.iter().all(|r| r.target != "gadget.search"),
            "{written:#?}"
        );
    }

    #[test]
    fn nothing_is_written_while_the_collector_is_off() {
        let runtime = test_runtime();
        let component = compile_minimal(&runtime);
        let log_ctx = LogContext::test_context();
        let instance = runtime
            .instantiate("minimal", &component, &log_ctx, test_caps())
            .expect("instantiate");
        instance.enable().expect("enable");
        assert_eq!(log_ctx.console.collector().len(), 0);
    }

    /// Bytes of the committed `website-metadata-gadget` fixture.
    /// See the fixture crate's README for rebuild instructions.
    const WEBSITE_METADATA_GADGET_WASM: &[u8] = include_bytes!(
        "../../../tests/fixtures/website-metadata-gadget/website_metadata_gadget.wasm"
    );

    /// Bytes of the committed `opener-http-gadget` fixture.
    /// Exercises the `opener` and `http` host interfaces via
    /// probes (`WasmGadgetInstance::probe`).
    const OPENER_HTTP_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/opener-http-gadget/opener_http_gadget.wasm");

    /// Bytes of the committed `assets-gadget` fixture.
    /// Exercises the `assets` host interface via
    /// probes (`WasmGadgetInstance::probe`).
    const ASSETS_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/assets-gadget/assets_gadget.wasm");

    // =========================================================
    // WASM integration tests for opener/http via fixture gadget
    //
    // These tests run the actual `opener-http-gadget` fixture
    // WASM and exercise `opener::open-url` end-to-end through
    // its probes, with a mock opener closure.
    // =========================================================

    fn compile_opener_http_fixture(
        caps: Arc<crate::caps::ProvisionedCaps>,
    ) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
        let runtime = test_runtime();
        let component = runtime
            .compile(OPENER_HTTP_GADGET_WASM)
            .expect("compile opener-http fixture");
        let instance = runtime
            .instantiate(
                "opener-http-gadget",
                &component,
                &LogContext::test_context(),
                caps,
            )
            .expect("instantiate opener-http fixture");
        (runtime, instance)
    }

    #[test]
    fn opener_permitted_scheme_calls_writer() {
        let called_url: std::sync::Arc<Mutex<Option<String>>> =
            std::sync::Arc::new(Mutex::new(None));
        let called_url_clone = called_url.clone();

        let (_runtime, instance) =
            compile_opener_http_fixture(Arc::new(crate::caps::ProvisionedCaps {
                opener: Some(Arc::new(crate::caps::OpenerCap::from_closures(
                    crate::caps::OpenerPermissions {
                        schemes: vec!["https".into()],
                        open_path: false,
                        reveal_path: false,
                    },
                    Box::new(move |url: &str, _: &crate::host::OpenLimit| {
                        *called_url_clone.lock().expect("not poisoned") = Some(url.to_string());
                        Ok(())
                    }),
                    Box::new(|_, _| Ok(())),
                    Box::new(|_, _| Ok(())),
                ))),
                ..test_caps_inner()
            }));

        instance.enable().expect("enable");

        let result = instance
            .probe("opener.open-url", "https://example.com")
            .expect("the update call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "ok");
        assert_eq!(
            called_url.lock().expect("not poisoned").as_deref(),
            Some("https://example.com")
        );
    }

    #[test]
    fn opener_forbidden_scheme_returns_error() {
        let (_runtime, instance) =
            compile_opener_http_fixture(Arc::new(crate::caps::ProvisionedCaps {
                opener: Some(Arc::new(crate::caps::OpenerCap::from_closures(
                    crate::caps::OpenerPermissions {
                        schemes: vec!["https".into()],
                        open_path: false,
                        reveal_path: false,
                    },
                    Box::new(|_: &str, _: &crate::host::OpenLimit| Ok(())),
                    Box::new(|_, _| Ok(())),
                    Box::new(|_, _| Ok(())),
                ))),
                ..test_caps_inner()
            }));

        instance.enable().expect("enable");

        let result = instance
            .probe("opener.open-url", "ftp://example.com")
            .expect("the update call succeeded");

        let err = result.expect_err("guest should return Err for ftp://");
        assert!(
            err.contains("scheme not permitted: ftp"),
            "unexpected error: {err}"
        );
    }

    /// An opener-http fixture under `limits`, whose opener takes `wait` to
    /// open a URL.
    fn opener_http_fixture_with_slow_opener(
        limits: super::limits::GuestLimits,
        wait: std::time::Duration,
    ) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
        let runtime = WasmRuntime::with_limits(limits).expect("runtime construction succeeds");
        let component = runtime
            .compile(OPENER_HTTP_GADGET_WASM)
            .expect("compile opener-http fixture");
        let caps = Arc::new(crate::caps::ProvisionedCaps {
            opener: Some(Arc::new(crate::caps::OpenerCap::from_closures(
                crate::caps::OpenerPermissions {
                    schemes: vec!["https".into()],
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(move |_: &str, _: &crate::host::OpenLimit| {
                    std::thread::sleep(wait);
                    Ok(())
                }),
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
            ))),
            ..test_caps_inner()
        });
        let instance = runtime
            .instantiate(
                "opener-http-gadget",
                &component,
                &LogContext::test_context(),
                caps,
            )
            .expect("instantiate opener-http fixture");
        (runtime, instance)
    }

    /// A message call gets 100 ms of compute and `host_allowance` more for
    /// time in the host.
    fn opener_limits(host_allowance: std::time::Duration) -> super::limits::GuestLimits {
        super::limits::GuestLimits {
            long: std::time::Duration::from_millis(100),
            tick: std::time::Duration::from_millis(5),
            host_allowance,
            ..super::limits::GuestLimits::default()
        }
    }

    /// A browser that takes longer to start than the gadget may compute
    /// does not make the gadget's call run out of time: the gadget waited
    /// for open(1) and computed nothing.
    #[test]
    fn a_slow_opener_does_not_use_up_the_guests_time_limit() {
        let (_runtime, instance) = opener_http_fixture_with_slow_opener(
            opener_limits(std::time::Duration::from_secs(1)),
            std::time::Duration::from_millis(300),
        );

        let result = instance
            .probe("opener.open-url", "https://example.com")
            .expect("300 ms waiting on the opener is no compute");

        assert_eq!(result.as_deref(), Ok("ok"));
    }

    /// Time on the opener still counts against the ceiling. open(1) is not
    /// cut there, so the call stops once it returns.
    #[test]
    fn an_opener_that_returns_after_the_ceiling_stops_the_call() {
        let (_runtime, instance) = opener_http_fixture_with_slow_opener(
            opener_limits(std::time::Duration::from_millis(200)),
            std::time::Duration::from_millis(400),
        );

        let error = instance
            .probe("opener.open-url", "https://example.com")
            .expect_err("400 ms is past the ceiling of 300 ms");

        assert!(
            format!("{error:#}")
                .contains("ran longer than 300 ms in all, time in calls to the host included"),
            "{error:#}"
        );
    }

    // =========================================================
    // WASM integration tests for the website-metadata host import
    //
    // The committed `website-metadata-gadget` fixture exposes a
    // `lookup` probe.
    // Tests below stand up a real `WebsiteMetadataService`
    // pointed at an httpmock server, inject it via caps at
    // construction, and verify the WIT boundary round-trip
    // end-to-end.
    // =========================================================

    fn build_test_metadata_service(
        server: &httpmock::MockServer,
    ) -> (
        Arc<crate::network::website_metadata::WebsiteMetadataService>,
        tempfile::TempDir,
        crate::settings::notifier::SettingsNotifier,
    ) {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let notifier = crate::settings::notifier::SettingsNotifier::new();
        let server_base = server.base_url();
        let svc = crate::network::website_metadata::WebsiteMetadataService::new(
            tmp.path().to_path_buf(),
            &notifier,
            30,
        )
        .expect("construct service");
        let svc = Arc::new(
            svc.with_url_builder(move |domain, path| format!("{server_base}/{domain}{path}")),
        );
        (svc, tmp, notifier)
    }

    fn compile_website_metadata_fixture(
        caps: Arc<crate::caps::ProvisionedCaps>,
    ) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
        let runtime = test_runtime();
        let component = runtime
            .compile(WEBSITE_METADATA_GADGET_WASM)
            .expect("compile website-metadata fixture");
        let instance = runtime
            .instantiate(
                "website-metadata-gadget",
                &component,
                &LogContext::test_context(),
                caps,
            )
            .expect("instantiate website-metadata fixture");
        (runtime, instance)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn website_metadata_lookup_returns_a_hit_once_the_cache_is_filled() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        let domain = "ws.test";
        let _page = server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200).header("content-type", "text/html").body(
                r#"<!doctype html><html><head>
                        <title>WS Title</title>
                        <meta name="description" content="WS Desc" />
                        <link rel="icon" type="image/png" href="icon.png" />
                    </head></html>"#,
            );
        });
        let _icon = server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/icon.png"));
            then.status(200).header("content-type", "image/png").body({
                use image::{ImageBuffer, ImageFormat, Rgba};
                let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
                    ImageBuffer::from_pixel(16, 16, Rgba([10, 20, 30, 255]));
                let mut buf: Vec<u8> = Vec::new();
                image::DynamicImage::ImageRgba8(img)
                    .write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)
                    .expect("encode test PNG");
                buf
            });
        });

        let (svc, _tmp, _notifier) = build_test_metadata_service(&server);
        let cap = Arc::new(crate::caps::WebsiteMetadataCap::new(svc));
        cap.fetch_async(domain)
            .expect("a valid domain")
            .await
            .expect("an answer");
        let (_runtime, instance) =
            compile_website_metadata_fixture(Arc::new(crate::caps::ProvisionedCaps {
                website_metadata: Some(cap),
                ..test_caps_inner()
            }));
        instance.enable().expect("enable");

        let result = instance
            .probe("lookup", domain)
            .expect("the update call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "hit:WS Title:WS Desc:asset-icon");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn website_metadata_lookup_returns_pending_on_a_cold_miss_and_fetches_nothing() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        let domain = "wait.test";
        let page = server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/html")
                .body("<html><head><title>x</title></head></html>");
        });

        let (svc, _tmp, _notifier) = build_test_metadata_service(&server);
        let (_runtime, instance) =
            compile_website_metadata_fixture(Arc::new(crate::caps::ProvisionedCaps {
                website_metadata: Some(Arc::new(crate::caps::WebsiteMetadataCap::new(svc))),
                ..test_caps_inner()
            }));
        instance.enable().expect("enable");

        let result = instance
            .probe("lookup", domain)
            .expect("the update call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "pending");
        page.assert_calls(0);
    }

    #[test]
    fn website_metadata_lookup_without_permission_returns_permission_denied() {
        let (_runtime, instance) = compile_website_metadata_fixture(test_caps());
        instance.enable().expect("enable");

        let result = instance
            .probe("lookup", "any.test")
            .expect("the update call succeeded");

        let err = result.expect_err("guest should see PermissionDenied");
        assert!(err.contains("PermissionDenied"), "unexpected error: {err}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn website_metadata_invalid_domain_returns_invalid_domain_error() {
        let server = httpmock::MockServer::start();
        let (svc, _tmp, _notifier) = build_test_metadata_service(&server);
        let (_runtime, instance) =
            compile_website_metadata_fixture(Arc::new(crate::caps::ProvisionedCaps {
                website_metadata: Some(Arc::new(crate::caps::WebsiteMetadataCap::new(svc))),
                ..test_caps_inner()
            }));
        instance.enable().expect("enable");

        let result = instance
            .probe("lookup", "https://example.com")
            .expect("the update call succeeded");

        let err = result.expect_err("guest should see InvalidDomain");
        assert!(err.contains("InvalidDomain"), "unexpected error: {err}");
    }

    // =========================================================
    // Assets host import — unit tests
    //
    // These drive the `assets::Host` impl directly against a
    // `GadgetState` built with `default_for_test` and a
    // `DirectorySource` stashed on `gadget_source`. They cover
    // each variant of `AssetsError` plus the happy paths for
    // both `read` and `exists`. The fixture-driven integration
    // tests (step 1f) exercise the same paths through a real
    // WASM guest call.
    // =========================================================

    /// Build the default `ProvisionedCaps` value for tests (not wrapped in
    /// `Arc`). Tests that need to override a single field use struct update
    /// syntax against this function.
    fn test_caps_inner() -> crate::caps::ProvisionedCaps {
        use crate::caps::*;
        ProvisionedCaps {
            opener: Some(Arc::new(OpenerCap::from_closures(
                OpenerPermissions {
                    schemes: vec![],
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
            ))),
            http: Some(Arc::new(HttpCap::new(vec![]))),
            filesystem: None,
            command: None,
            clipboard: Some(Arc::new(ClipboardCap::new(Box::new(|_| Ok(()))))),
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(PathResolverCap::new(Arc::new(
                crate::paths::GadgetPaths {
                    platform: Arc::new(crate::paths::PlatformPaths {
                        home: std::path::PathBuf::from("/tmp/test"),
                        xdg_config: std::path::PathBuf::from("/tmp/test/.config"),
                        xdg_data: std::path::PathBuf::from("/tmp/test/.local/share"),
                    }),
                    gadget_data: std::path::PathBuf::from("/tmp/test-data"),
                    gadget_archive: std::path::PathBuf::from("/tmp/test-archive"),
                },
            )))),
        }
    }

    fn test_caps() -> Arc<crate::caps::ProvisionedCaps> {
        Arc::new(test_caps_inner())
    }

    fn make_gadget_source_dir() -> (
        tempfile::TempDir,
        Arc<dyn super::super::source::GadgetSource + Send + Sync>,
    ) {
        use super::super::source::DirectorySource;

        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();

        std::fs::write(
            root.join("manifest.toml"),
            r#"
[gadget]
id = "assets-unit-gadget"
name = "Assets Unit Gadget"
description = "fixture for runtime unit tests"
version = "0.0.0"
wasm = "gadget.wasm"
icon = "heroicons:beaker"
"#,
        )
        .expect("write manifest");
        std::fs::write(root.join("gadget.wasm"), b"wasm").expect("write wasm");
        std::fs::write(root.join("greeting.txt"), b"hello from the fixture\n")
            .expect("write greeting");
        std::fs::create_dir_all(root.join("data")).expect("mkdir data");
        std::fs::write(root.join("data/payload.bin"), [0u8, 1, 2, 3, 255]).expect("write payload");

        let src: Arc<dyn super::super::source::GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(root).expect("open"));
        (dir, src)
    }

    fn state_with_source(
        src: Arc<dyn super::super::source::GadgetSource + Send + Sync>,
    ) -> GadgetState {
        GadgetState {
            gadget_source: Some(src),
            ..GadgetState::default_for_test()
        }
    }

    /// An archive whose entry `damaged.txt` has a broken local header, so
    /// the central directory still lists it but opening it fails.
    fn state_with_damaged_archive() -> (tempfile::TempDir, GadgetState) {
        use super::super::source::ArchiveSource;

        let manifest = r#"
[gadget]
id = "assets-unit-gadget"
name = "Assets Unit Gadget"
description = "fixture for runtime unit tests"
version = "0.0.0"
wasm = "gadget.wasm"
icon = "heroicons:beaker"
"#;
        let (dir, path) = crate::wasm::manifest::test_helpers::write_archive(
            manifest,
            &[("gadget.wasm", b"wasm"), ("damaged.txt", b"hello")],
        );
        let mut bytes = std::fs::read(&path).expect("read the archive back");
        // A local header is 30 bytes of fixed fields, then the name.
        let name_at = bytes
            .windows(b"damaged.txt".len())
            .position(|window| window == b"damaged.txt")
            .expect("the entry name is in the local header");
        bytes[name_at - 30..name_at - 26].copy_from_slice(b"XXXX");
        std::fs::write(&path, bytes).expect("write the damaged archive");

        let source: Arc<dyn super::super::source::GadgetSource + Send + Sync> =
            Arc::new(ArchiveSource::open(&path).expect("the manifest is intact"));
        (dir, state_with_source(source))
    }

    #[test]
    fn a_damaged_archive_reaches_the_guest_with_the_lookup_sentence() {
        use bindings::torchsnap::host::assets::{AssetsError, Host};

        let (_dir, mut state) = state_with_damaged_archive();

        let exists = state.exists("damaged.txt".to_string());
        let read = state.read("damaged.txt".to_string());

        for outcome in [exists.map(|_| ()), read.map(|_| ())] {
            match outcome {
                Err(AssetsError::IoError(message)) => assert!(
                    message.starts_with("archive lookup for `damaged.txt` failed: "),
                    "{message}"
                ),
                other => panic!("expected an io-error, got {other:?}"),
            }
        }
    }

    #[test]
    fn assets_read_returns_bytes_for_existing_file() {
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let bytes = state
            .read("greeting.txt".to_string())
            .expect("read succeeds");
        assert_eq!(bytes, b"hello from the fixture\n");
    }

    #[test]
    fn assets_read_preserves_binary_content() {
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let bytes = state
            .read("data/payload.bin".to_string())
            .expect("read succeeds");
        assert_eq!(bytes, [0u8, 1, 2, 3, 255]);
    }

    #[test]
    fn assets_read_returns_not_found_for_missing_file() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state
            .read("not-here.json".to_string())
            .expect_err("missing file returns Err");
        assert!(
            matches!(err, AssetsError::NotFound),
            "expected NotFound, got {err:?}"
        );
    }

    #[test]
    fn assets_read_rejects_traversal_path() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state
            .read("../../../etc/passwd".to_string())
            .expect_err("traversal rejected");
        match err {
            AssetsError::InvalidPath(msg) => assert!(
                msg.contains("escapes"),
                "InvalidPath message should mention escape (got: {msg})"
            ),
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    #[test]
    fn assets_read_rejects_absolute_path() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state
            .read("/etc/passwd".to_string())
            .expect_err("absolute rejected");
        match err {
            AssetsError::InvalidPath(msg) => assert!(
                msg.contains("relative"),
                "InvalidPath message should mention relative (got: {msg})"
            ),
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    #[test]
    fn assets_read_rejects_empty_path() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state.read("".to_string()).expect_err("empty rejected");
        assert!(matches!(err, AssetsError::InvalidPath(_)));
    }

    #[test]
    fn assets_read_rejects_nul_byte_path() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state
            .read("data\0hidden".to_string())
            .expect_err("NUL rejected");
        assert!(matches!(err, AssetsError::InvalidPath(_)));
    }

    #[test]
    fn assets_read_without_caps_returns_io_error() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        // Default state has `caps: None` — mirrors calling
        // an asset import outside an enable lifetime.
        let mut state = GadgetState::default_for_test();
        let err = state
            .read("greeting.txt".to_string())
            .expect_err("uninitialized returns Err");
        match err {
            AssetsError::IoError(msg) => assert!(
                msg.contains("gadget source not set"),
                "expected gadget source error, got: {msg}"
            ),
            other => panic!("expected IoError, got {other:?}"),
        }
    }

    #[test]
    fn assets_exists_returns_true_when_present() {
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        assert!(
            state
                .exists("greeting.txt".to_string())
                .expect("probe succeeds")
        );
    }

    #[test]
    fn assets_exists_returns_false_when_absent() {
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        assert!(
            !state
                .exists("not-here.json".to_string())
                .expect("probe succeeds")
        );
    }

    #[test]
    fn assets_exists_rejects_traversal_path() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let (_dir, src) = make_gadget_source_dir();
        let mut state = state_with_source(src);

        let err = state
            .exists("../../../etc/passwd".to_string())
            .expect_err("traversal rejected");
        assert!(matches!(err, AssetsError::InvalidPath(_)));
    }

    #[test]
    fn assets_exists_without_gadget_source_returns_io_error() {
        use bindings::torchsnap::host::assets::AssetsError;
        use bindings::torchsnap::host::assets::Host;

        let mut state = GadgetState::default_for_test();
        let err = state
            .exists("greeting.txt".to_string())
            .expect_err("uninitialized returns Err");
        assert!(matches!(err, AssetsError::IoError(_)));
    }

    #[test]
    fn assets_into_io_error_includes_full_chain() {
        // `anyhow::Error::chain` — make sure the `{e:#}`
        // formatting captures the `.context()` prefix so
        // host logs stay diagnostic.
        let err = anyhow::anyhow!("root cause").context("while doing X");
        let mapped = host::assets::into_assets_io_error(err);
        match mapped {
            bindings::torchsnap::host::assets::AssetsError::IoError(msg) => {
                assert!(msg.contains("while doing X"), "missing context: {msg}");
                assert!(msg.contains("root cause"), "missing root: {msg}");
            }
            other => panic!("expected IoError, got {other:?}"),
        }
    }

    // =========================================================
    // WASM integration tests for assets via fixture gadget
    //
    // The assets fixture directory contains `greeting.txt` at
    // the root and `data/payload.bin` nested. These tests
    // compile the fixture, wire it to a `DirectorySource`
    // pointing at the fixture directory, and exercise
    // `assets::read` / `assets::exists` end-to-end through
    // its probes.
    // =========================================================

    fn compile_assets_fixture() -> (Arc<WasmRuntime>, WasmGadgetInstance) {
        let runtime = test_runtime();
        let component = runtime
            .compile(ASSETS_GADGET_WASM)
            .expect("compile assets fixture");
        let instance = runtime
            .instantiate(
                "assets-gadget",
                &component,
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("instantiate assets fixture");
        (runtime, instance)
    }

    /// Build a `GadgetSource` pointing at the committed
    /// assets-gadget fixture directory. Mirrors what the bridge
    /// does in production: `DirectorySource::open` on the gadget
    /// root, wrapped in an `Arc`, then stashed on the instance
    /// via `set_gadget_source`.
    fn assets_fixture_source() -> Arc<dyn super::super::source::GadgetSource + Send + Sync> {
        use super::super::source::DirectorySource;
        let fixture_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/assets-gadget");
        Arc::new(DirectorySource::open(fixture_root).expect("open assets fixture"))
    }

    #[test]
    fn a_probe_answers_ok_as_one_show_message_and_err_as_the_err_arm() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        assert_eq!(
            instance
                .probe("assets.exists", "greeting.txt")
                .expect("the update call succeeded"),
            Ok("true".to_owned())
        );
        assert_eq!(
            instance
                .probe("no-such-probe", "")
                .expect("the update call succeeded"),
            Err("unknown method: no-such-probe".to_owned())
        );
    }

    #[test]
    fn wasm_assets_read_returns_bundled_file_contents() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "greeting.txt")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");

        assert!(
            result.contains("Hello from the assets fixture"),
            "unexpected body: {result}"
        );
    }

    #[test]
    fn wasm_assets_read_binary_preserves_byte_count() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        // `data/payload.bin` was written with a known
        // length; verify the full byte count crosses the
        // WIT boundary without truncation.
        let result = instance
            .probe("assets.read-len", "data/payload.bin")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");

        let expected_len = std::fs::metadata(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/assets-gadget/data/payload.bin"),
        )
        .expect("stat fixture")
        .len();

        assert_eq!(result, format!("len:{expected_len}"));
    }

    #[test]
    fn wasm_assets_exists_true_for_bundled_file() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.exists", "greeting.txt")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");
        assert_eq!(result, "true");
    }

    #[test]
    fn wasm_assets_exists_false_for_missing_file() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.exists", "not-here.txt")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");
        assert_eq!(result, "false");
    }

    #[test]
    fn wasm_assets_exists_false_for_nested_missing_file() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.exists", "data/not-here.txt")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");
        assert_eq!(result, "false");
    }

    #[test]
    fn wasm_assets_read_rejects_traversal() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "../../../etc/passwd")
            .expect("dispatch succeeded");
        let err = result.expect_err("traversal must error");
        assert!(
            err.contains("InvalidPath"),
            "expected InvalidPath variant in guest debug output, got: {err}"
        );
    }

    #[test]
    fn wasm_assets_read_rejects_absolute_path() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "/etc/passwd")
            .expect("dispatch succeeded");
        let err = result.expect_err("absolute must error");
        assert!(
            err.contains("InvalidPath"),
            "expected InvalidPath, got: {err}"
        );
    }

    #[test]
    fn wasm_assets_read_returns_not_found_for_missing_file() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "not-present.json")
            .expect("dispatch succeeded");
        let err = result.expect_err("missing must error");
        assert!(
            err.contains("NotFound"),
            "expected NotFound variant in guest debug output, got: {err}"
        );
    }

    #[test]
    fn wasm_assets_read_succeeds_on_nested_path() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "data/payload.bin")
            .expect("dispatch succeeded")
            .expect("guest returned Ok");
        assert!(
            result.contains("nested binary data for tests"),
            "unexpected body: {result}"
        );
    }

    #[test]
    fn wasm_assets_calls_without_gadget_source_return_io_error() {
        // No `set_gadget_source` call — same shape the bridge
        // would produce if it forgot to stash the source on
        // enable. The host returns `IoError` and the guest
        // bubbles the debug form up to our caller.
        let (_runtime, instance) = compile_assets_fixture();
        instance.enable().expect("enable");

        let result = instance
            .probe("assets.read", "greeting.txt")
            .expect("dispatch succeeded");
        let err = result.expect_err("uninit must error");
        assert!(err.contains("IoError"), "expected IoError, got: {err}");
    }
}
