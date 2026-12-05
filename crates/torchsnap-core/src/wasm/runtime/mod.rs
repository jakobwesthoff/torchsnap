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
//    ├── entries() → Vec<CatalogEntry>
//    └── execute(entry_id, action_id) → PostAction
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
pub mod engine;
pub(crate) mod epoch;
pub mod exports;
pub mod host;
pub mod instance;
pub mod limits;
pub mod state;
mod wasi_bounds;

#[cfg(test)]
mod bounds_tests;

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
use crate::caps::HttpCap;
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

    /// Bytes of the committed `lifecycle-only-gadget` fixture, a
    /// component that exports `lifecycle` and nothing else.
    const LIFECYCLE_ONLY_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/lifecycle-only-gadget/lifecycle_only_gadget.wasm");

    #[test]
    fn the_gadget_events_export_is_loaded_when_the_component_has_it() {
        let runtime = test_runtime();

        let with = runtime
            .instantiate(
                "minimal",
                &compile_minimal(&runtime),
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("instantiate minimal");
        let without = runtime
            .instantiate(
                "lifecycle-only",
                &runtime
                    .compile(LIFECYCLE_ONLY_GADGET_WASM)
                    .expect("compile lifecycle-only"),
                &LogContext::test_context(),
                test_caps(),
            )
            .expect("instantiate lifecycle-only");

        assert!(with.exports.gadget_events.is_some());
        assert!(without.exports.gadget_events.is_none());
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
    fn a_successful_search_writes_no_record_and_a_task_writes_one_with_its_name() {
        let (instance, collector) = collecting_instance();
        instance.search("foo", None).expect("search");
        instance
            .run_task("refresh")
            .expect("run_task")
            .expect("task ok");
        let written: Vec<_> = collector.records().into_iter().skip(1).collect();
        assert!(
            written.iter().all(|r| r.target != "gadget.search"),
            "{written:#?}"
        );
        let task = written
            .iter()
            .find(|r| r.target == "gadget.task")
            .expect("task record");
        assert_eq!(task.message, "minimal ran task \"refresh\"");
        assert_eq!(
            task.fields[0],
            ("task".into(), Value::Text("refresh".into()))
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
    /// `messaging::handle-message` dispatch.
    const OPENER_HTTP_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/opener-http-gadget/opener_http_gadget.wasm");

    /// Bytes of the committed `assets-gadget` fixture.
    /// Exercises the `assets` host interface via
    /// `messaging::handle-message` dispatch.
    const ASSETS_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/assets-gadget/assets_gadget.wasm");

    /// Bytes of the committed `command-gadget` fixture.
    /// Exercises the `command` host interface via
    /// `messaging::handle-message` dispatch.
    #[cfg(unix)]
    const COMMAND_GADGET_WASM: &[u8] =
        include_bytes!("../../../tests/fixtures/command-gadget/command_gadget.wasm");

    // ---- httpmock integration tests for http::fetch ---------
    //
    // These tests exercise the full `Http` builder pipeline in
    // `http::Host::fetch` — specifically that headers, body,
    // status, and response headers are forwarded correctly.
    // They don't need a live WASM instance; they call the
    // private pieces directly.

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_forwards_request_headers() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(GET)
                .path("/test")
                .header("x-custom", "value123");
            then.status(200).body("ok");
        });

        let client = crate::network::Http::new();
        let request = bindings::torchsnap::host::http_types::HttpRequest {
            url: server.url("/test"),
            method: bindings::torchsnap::host::http_types::HttpMethod::Get,
            headers: vec![("x-custom".into(), "value123".into())],
            body: None,
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        };

        let mut state = GadgetState {
            caps: test_caps_with_http(Arc::new(HttpCap::with_client(
                vec!["*".into()],
                Arc::new(client),
            ))),
            ..GadgetState::default_for_test()
        };

        use bindings::torchsnap::host::http::Host;
        let resp = state.fetch(request).expect("fetch should succeed");
        assert_eq!(resp.status, 200);
        mock.assert();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_forwards_request_body() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(POST).path("/data").body("hello");
            then.status(201);
        });

        let client = crate::network::Http::new();
        let request = bindings::torchsnap::host::http_types::HttpRequest {
            url: server.url("/data"),
            method: bindings::torchsnap::host::http_types::HttpMethod::Post,
            headers: vec![],
            body: Some(b"hello".to_vec()),
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        };

        let mut state = GadgetState {
            caps: test_caps_with_http(Arc::new(HttpCap::with_client(
                vec!["*".into()],
                Arc::new(client),
            ))),
            ..GadgetState::default_for_test()
        };

        use bindings::torchsnap::host::http::Host;
        let resp = state.fetch(request).expect("fetch should succeed");
        assert_eq!(resp.status, 201);
        mock.assert();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_returns_response_status_and_headers() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/head-test");
            then.status(404).header("x-resp-header", "present");
        });

        let client = crate::network::Http::new();
        let request = bindings::torchsnap::host::http_types::HttpRequest {
            url: server.url("/head-test"),
            method: bindings::torchsnap::host::http_types::HttpMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        };

        let mut state = GadgetState {
            caps: test_caps_with_http(Arc::new(HttpCap::with_client(
                vec!["*".into()],
                Arc::new(client),
            ))),
            ..GadgetState::default_for_test()
        };

        use bindings::torchsnap::host::http::Host;
        let resp = state.fetch(request).expect("fetch should succeed");
        assert_eq!(resp.status, 404);
        let has_header = resp
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-resp-header") && v == "present");
        assert!(has_header, "expected x-resp-header in response headers");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_returns_response_body() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/body");
            then.status(200).body(b"hello body".as_slice());
        });

        let client = crate::network::Http::new();
        let request = bindings::torchsnap::host::http_types::HttpRequest {
            url: server.url("/body"),
            method: bindings::torchsnap::host::http_types::HttpMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        };

        let mut state = GadgetState {
            caps: test_caps_with_http(Arc::new(HttpCap::with_client(
                vec!["*".into()],
                Arc::new(client),
            ))),
            ..GadgetState::default_for_test()
        };

        use bindings::torchsnap::host::http::Host;
        let resp = state.fetch(request).expect("fetch should succeed");
        assert_eq!(resp.body, b"hello body");
    }

    // =========================================================
    // WASM integration tests for opener/http via fixture gadget
    //
    // These tests run the actual `opener-http-gadget` fixture
    // WASM and exercise `opener::open-url` and `http::fetch`
    // end-to-end through `handle_message` dispatch, with a mock
    // opener closure and a `httpmock` HTTP server respectively.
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
                    Box::new(move |url: &str| {
                        *called_url_clone.lock().expect("not poisoned") = Some(url.to_string());
                        Ok(())
                    }),
                    Box::new(|_| Ok(())),
                    Box::new(|_| Ok(())),
                ))),
                ..test_caps_inner()
            }));

        instance.enable().expect("enable");

        let result = instance
            .handle_message("opener.open-url", "https://example.com")
            .expect("handle_message call succeeded")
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
                    Box::new(|_: &str| Ok(())),
                    Box::new(|_| Ok(())),
                    Box::new(|_| Ok(())),
                ))),
                ..test_caps_inner()
            }));

        instance.enable().expect("enable");

        let result = instance
            .handle_message("opener.open-url", "ftp://example.com")
            .expect("handle_message call succeeded");

        let err = result.expect_err("guest should return Err for ftp://");
        assert!(
            err.contains("scheme not permitted: ftp"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn http_permitted_origin_proceeds() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/ping");
            then.status(200).body("pong");
        });

        let (_runtime, instance) = compile_opener_http_fixture(test_caps_with_http(Arc::new(
            crate::caps::HttpCap::new(vec!["*".into()]),
        )));

        instance.enable().expect("enable");

        let result = instance
            .handle_message("http.get", &server.url("/ping"))
            .expect("handle_message call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "status:200");
    }

    // =========================================================
    // WASM integration tests for the website-metadata host import
    //
    // The committed `website-metadata-gadget` fixture exposes
    // `lookup-blocking` and `lookup-cached` messaging methods.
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
    async fn website_metadata_blocking_lookup_returns_hit() {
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
        let (_runtime, instance) =
            compile_website_metadata_fixture(Arc::new(crate::caps::ProvisionedCaps {
                website_metadata: Some(Arc::new(crate::caps::WebsiteMetadataCap::new(svc))),
                ..test_caps_inner()
            }));
        instance.enable().expect("enable");

        let result = instance
            .handle_message("lookup-blocking", domain)
            .expect("handle_message call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "hit:WS Title:WS Desc:asset-icon");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn website_metadata_cached_lookup_returns_pending_on_cold_miss() {
        use httpmock::MockServer;
        use httpmock::prelude::*;

        let server = MockServer::start();
        let domain = "wait.test";
        let _page = server.mock(|when, then| {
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
            .handle_message("lookup-cached", domain)
            .expect("handle_message call succeeded")
            .expect("guest returned Ok");

        assert_eq!(result, "pending");
    }

    #[test]
    fn website_metadata_lookup_without_permission_returns_permission_denied() {
        let (_runtime, instance) = compile_website_metadata_fixture(test_caps());
        instance.enable().expect("enable");

        let result = instance
            .handle_message("lookup-blocking", "any.test")
            .expect("handle_message call succeeded");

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
            .handle_message("lookup-blocking", "https://example.com")
            .expect("handle_message call succeeded");

        let err = result.expect_err("guest should see InvalidDomain");
        assert!(err.contains("InvalidDomain"), "unexpected error: {err}");
    }

    #[test]
    fn http_blocked_origin_returns_permission_denied() {
        let (_runtime, instance) = compile_opener_http_fixture(test_caps_with_http(Arc::new(
            crate::caps::HttpCap::new(vec![]),
        )));

        instance.enable().expect("enable");

        let result = instance
            .handle_message("http.get", "https://example.com/test")
            .expect("handle_message call succeeded");

        let err = result.expect_err("guest should return Err for blocked origin");
        assert!(err.contains("PermissionDenied"), "unexpected error: {err}");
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
                Box::new(|_| Ok(())),
                Box::new(|_| Ok(())),
                Box::new(|_| Ok(())),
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

    /// Build a `ProvisionedCaps` bundle with a custom `http` cap (e.g. an
    /// injected client for httpmock tests) and defaults for all other fields.
    fn test_caps_with_http(http: Arc<crate::caps::HttpCap>) -> Arc<crate::caps::ProvisionedCaps> {
        Arc::new(crate::caps::ProvisionedCaps {
            http: Some(http),
            ..test_caps_inner()
        })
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
    // `handle_message` dispatch.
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
    fn wasm_assets_read_returns_bundled_file_contents() {
        let (_runtime, instance) = compile_assets_fixture();
        instance.set_gadget_source(assets_fixture_source());
        instance.enable().expect("enable");

        let result = instance
            .handle_message("assets.read", "greeting.txt")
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
            .handle_message("assets.read-len", "data/payload.bin")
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
            .handle_message("assets.exists", "greeting.txt")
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
            .handle_message("assets.exists", "not-here.txt")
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
            .handle_message("assets.exists", "data/not-here.txt")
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
            .handle_message("assets.read", "../../../etc/passwd")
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
            .handle_message("assets.read", "/etc/passwd")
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
            .handle_message("assets.read", "not-present.json")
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
            .handle_message("assets.read", "data/payload.bin")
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
            .handle_message("assets.read", "greeting.txt")
            .expect("dispatch succeeded");
        let err = result.expect_err("uninit must error");
        assert!(err.contains("IoError"), "expected IoError, got: {err}");
    }

    // =========================================================
    // Command host import — integration tests
    //
    // These drive the full `command::run` impl through the
    // `command-gadget` fixture, which dispatches the test
    // scenarios from its `messaging::handle-message` impl.
    // Unix-only: the fixture's manifest grants `/bin/echo` and
    // `/bin/sh -c <script>` rules, both of which require Unix
    // utilities. A Windows port would need its own fixture
    // with rules over `cmd.exe` / PowerShell.
    // =========================================================

    #[cfg(unix)]
    fn compile_command_fixture() -> (Arc<WasmRuntime>, WasmGadgetInstance, tempfile::TempDir) {
        use super::super::argv_matcher::{CompiledArgvConstraint, CompiledCommandRule};
        use crate::caps::CommandCap;
        use crate::paths::{GadgetPaths, PlatformPaths};

        let runtime = test_runtime();
        let component = runtime
            .compile(COMMAND_GADGET_WASM)
            .expect("compile command fixture");
        // Real directories for the path context the fixture's
        // `path-resolver` import resolves against.
        let scratch = tempfile::TempDir::new().expect("scratch tempdir");

        let instance = runtime
            .instantiate(
                "command-gadget",
                &component,
                &LogContext::test_context(),
                Arc::new(crate::caps::ProvisionedCaps {
                    // Compile rules matching the fixture's manifest:
                    //   /bin/echo with [{any-string}]
                    //   /bin/sh   with [{literal:"-c"}, {any-string}]
                    // The fixture's `handle-message` dispatches into
                    // these via the four test methods.
                    command: Some(Arc::new(CommandCap::from_compiled_rules(
                        vec![
                            CompiledCommandRule {
                                binary: "/bin/echo".to_string(),
                                argv: vec![CompiledArgvConstraint::AnyString],
                                cwd: None,
                                env: vec![],
                            },
                            CompiledCommandRule {
                                binary: "/bin/sh".to_string(),
                                argv: vec![
                                    CompiledArgvConstraint::Literal("-c".to_string()),
                                    CompiledArgvConstraint::AnyString,
                                ],
                                cwd: None,
                                env: vec![],
                            },
                        ],
                        scratch.path().to_path_buf(),
                    ))),
                    path_resolver: Some(Arc::new(crate::caps::PathResolverCap::new(Arc::new(
                        GadgetPaths {
                            platform: std::sync::Arc::new(PlatformPaths {
                                home: scratch.path().to_path_buf(),
                                xdg_config: scratch.path().to_path_buf(),
                                xdg_data: scratch.path().to_path_buf(),
                            }),
                            gadget_data: scratch.path().to_path_buf(),
                            gadget_archive: scratch.path().to_path_buf(),
                        },
                    )))),
                    ..test_caps_inner()
                }),
            )
            .expect("instantiate command fixture");

        (runtime, instance, scratch)
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn command_allowed_call_returns_stdout() {
        let (_runtime, instance, _scratch) = compile_command_fixture();
        instance.enable().expect("enable");

        let result = instance
            .handle_message("echo", "hello")
            .expect("handle_message call succeeded")
            .expect("guest returned Ok");

        // /bin/echo emits the argument plus a trailing newline.
        assert_eq!(result.trim(), "hello");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn command_denied_binary_returns_permission_denied() {
        let (_runtime, instance, _scratch) = compile_command_fixture();
        instance.enable().expect("enable");

        let result = instance
            .handle_message("deny:/bin/cat", "")
            .expect("handle_message call succeeded");

        let err = result.expect_err("guest should return Err for unlisted binary");
        assert!(
            err.contains("PermissionDenied"),
            "expected permission-denied, got: {err}"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn command_timeout_returns_timeout_variant() {
        let (_runtime, instance, _scratch) = compile_command_fixture();
        instance.enable().expect("enable");

        // Fixture sends `/bin/sh -c "sleep 5"` with a 150ms
        // timeout. The host should kill the child via
        // SIGTERM/SIGKILL on the process group and surface
        // `Timeout`. Anything longer than ~1s would mean the
        // grace period failed.
        let started = std::time::Instant::now();
        let result = instance
            .handle_message("sleep:5", "")
            .expect("handle_message call succeeded");
        let elapsed = started.elapsed();

        let err = result.expect_err("guest should return Err on timeout");
        assert!(
            err.contains("Timeout"),
            "expected Timeout variant, got: {err}"
        );
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "kill grace took too long: {elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn command_output_overflow_returns_too_large() {
        let (_runtime, instance, _scratch) = compile_command_fixture();
        instance.enable().expect("enable");

        // Fixture sends `/bin/sh -c "head -c 1024 /dev/zero"`
        // with a 64-byte output cap. The host should kill the
        // child and surface `OutputTooLarge` carrying the
        // bytes captured up to the cap.
        let result = instance
            .handle_message("flood:1024", "")
            .expect("handle_message call succeeded");

        let err = result.expect_err("guest should return Err on output overflow");
        assert!(
            err.contains("OutputTooLarge"),
            "expected OutputTooLarge variant, got: {err}"
        );
    }
}
