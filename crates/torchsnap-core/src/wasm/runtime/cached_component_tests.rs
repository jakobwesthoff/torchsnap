// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::wasm::logging::channel::LogContext;

fn test_runtime() -> Arc<WasmRuntime> {
    WasmRuntime::new().expect("WasmRuntime::new")
}

fn minimal_source() -> Arc<dyn GadgetSource + Send + Sync> {
    use crate::wasm::source::DirectorySource;
    let fixture_root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal-gadget");
    Arc::new(DirectorySource::open(fixture_root).expect("open minimal fixture"))
}

fn test_caps() -> Arc<crate::caps::ProvisionedCaps> {
    use crate::caps::*;
    Arc::new(ProvisionedCaps {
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
    })
}

// ---- Construction ----------------------------------------

#[test]
fn new_is_cheap_no_disk_io() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        gadget_data.clone(),
    );

    assert!(cached.component.is_none());
    assert!(cached.resolved.is_none());
    assert!(!gadget_data.join("compile-cache").exists());
}

// ---- First acquire / cache miss --------------------------

#[test]
fn acquire_compiles_and_writes_cache_file() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        gadget_data.clone(),
    );
    cached.acquire().expect("first acquire");

    let cache_dir = gadget_data.join("compile-cache");
    assert!(cache_dir.exists());

    let entries: Vec<_> = std::fs::read_dir(&cache_dir)
        .expect("read cache dir")
        .filter_map(|e| e.ok())
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0]
            .file_name()
            .to_str()
            .expect("utf8")
            .ends_with(".cwasm")
    );
}

#[test]
fn acquire_creates_cache_dir_if_absent() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("deep/nested/gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        gadget_data.clone(),
    );
    cached.acquire().expect("acquire");

    assert!(gadget_data.join("compile-cache").exists());
}

#[test]
fn acquire_with_invalid_wasm_returns_error() {
    let runtime = test_runtime();
    // The template fixture has valid WASM but let's test with a source
    // that would produce invalid bytes — we can't easily mock GadgetSource,
    // so we test the runtime's compile path directly instead.
    assert!(runtime.compile(b"not valid wasm").is_err());
}

// ---- Cache hit -------------------------------------------

#[test]
fn acquire_from_existing_cache_skips_recompile() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    // First construction + acquire: populates cache.
    let mut first = CachedComponent::new(
        Arc::clone(&runtime),
        LogContext::test_context(),
        Arc::clone(&source),
        gadget_data.clone(),
    );
    first.acquire().expect("first acquire");

    let cache_dir = gadget_data.join("compile-cache");
    let cwasm_path = std::fs::read_dir(&cache_dir)
        .expect("read")
        .filter_map(|e| e.ok())
        .next()
        .expect("one entry")
        .path();
    let mtime_before = std::fs::metadata(&cwasm_path)
        .expect("metadata")
        .modified()
        .expect("mtime");

    // Second construction + acquire: should hit cache.
    let mut second = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    second.acquire().expect("second acquire (cache hit)");

    let mtime_after = std::fs::metadata(&cwasm_path)
        .expect("metadata")
        .modified()
        .expect("mtime");
    assert_eq!(
        mtime_before, mtime_after,
        "file should not have been rewritten"
    );
}

#[test]
fn corrupt_cache_file_triggers_recompile() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    // First acquire to get the correct filename.
    let mut cached = CachedComponent::new(
        Arc::clone(&runtime),
        LogContext::test_context(),
        Arc::clone(&source),
        gadget_data.clone(),
    );
    cached.acquire().expect("first acquire");
    let cache_path = cached
        .resolved
        .as_ref()
        .expect("resolved")
        .cache_path
        .clone();

    // Corrupt the cache file.
    std::fs::write(&cache_path, b"garbage").expect("corrupt file");

    // New construction should detect corruption and recompile.
    let mut fresh = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    fresh.acquire().expect("acquire after corruption");

    // File should now be valid again.
    let size = std::fs::metadata(&cache_path).expect("metadata").len();
    assert!(size > 10, "cache file should be larger than garbage bytes");
}

// ---- Hash invalidation / stale cleanup -------------------

#[test]
fn stale_entries_from_old_engine_pruned() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");
    let cache_dir = gadget_data.join("compile-cache");

    std::fs::create_dir_all(&cache_dir).expect("create dir");
    let stale = cache_dir.join("deadbeef.0000000000000000.cwasm");
    std::fs::write(&stale, b"old").expect("write stale");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    cached.acquire().expect("acquire");

    assert!(!stale.exists(), "stale entry should have been pruned");
}

#[test]
fn unrelated_files_not_deleted() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");
    let cache_dir = gadget_data.join("compile-cache");

    std::fs::create_dir_all(&cache_dir).expect("create dir");
    let unrelated = cache_dir.join("notes.txt");
    std::fs::write(&unrelated, b"keep me").expect("write");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    cached.acquire().expect("acquire");

    assert!(unrelated.exists(), "non-.cwasm files should be left alone");
}

// ---- acquire / release lifecycle -------------------------

#[test]
fn release_drops_component() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    cached.acquire().expect("acquire");
    assert!(cached.component.is_some());

    cached.release();
    assert!(cached.component.is_none());
    assert!(cached.resolved.is_some(), "resolved path survives release");
}

#[test]
fn acquire_after_release_reloads_from_disk() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    cached.acquire().expect("first acquire");
    cached.release();
    cached.acquire().expect("re-acquire after release");
    assert!(cached.component.is_some());
}

#[test]
fn release_after_release_is_idempotent() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        tmp.path().to_path_buf(),
    );
    cached.acquire().expect("acquire");
    cached.release();
    cached.release(); // should not panic
}

#[test]
fn acquire_twice_is_idempotent() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        tmp.path().to_path_buf(),
    );
    cached.acquire().expect("first");
    cached.acquire().expect("second");
}

#[test]
fn acquire_after_release_with_deleted_cache_file_fails() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    cached.acquire().expect("first acquire");

    let cache_path = cached
        .resolved
        .as_ref()
        .expect("resolved")
        .cache_path
        .clone();
    cached.release();
    std::fs::remove_file(&cache_path).expect("delete cache file");

    assert!(
        cached.acquire().is_err(),
        "re-acquire should fail when cache file is deleted"
    );
}

// ---- instantiate -----------------------------------------

#[test]
fn instantiate_produces_working_instance() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        tmp.path().to_path_buf(),
    );
    let instance = cached.instantiate(test_caps()).expect("instantiate");
    instance.enable().expect("guest enable");
}

// =========================================================
// Console records
//
// What `CachedComponent` writes on top of the cache lifecycle,
// read back from a collecting console.
// =========================================================

use crate::console::{Collector, Origin, Record, Value};

fn collecting_component(
    runtime: Arc<WasmRuntime>,
    gadget_data: std::path::PathBuf,
) -> (CachedComponent, Collector) {
    let (log_ctx, collector) = LogContext::test_context_collecting();
    (
        CachedComponent::new(runtime, log_ctx, minimal_source(), gadget_data),
        collector,
    )
}

/// Everything written after the collector's start note.
fn written(collector: &Collector) -> Vec<Arc<Record>> {
    collector.records().into_iter().skip(1).collect()
}

fn field_names(record: &Record) -> Vec<&str> {
    record.fields.iter().map(|(key, _)| key.as_str()).collect()
}

fn field<'a>(record: &'a Record, key: &str) -> Option<&'a Value> {
    record
        .fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value)
}

fn warm_cache(runtime: &Arc<WasmRuntime>, gadget_data: &std::path::Path) -> PathBuf {
    let mut warmup = CachedComponent::new(
        Arc::clone(runtime),
        LogContext::test_context(),
        minimal_source(),
        gadget_data.to_path_buf(),
    );
    warmup.acquire().expect("warmup acquire");
    warmup
        .resolved
        .as_ref()
        .expect("resolved set after first acquire")
        .cache_path
        .clone()
}

#[test]
fn a_first_acquire_writes_one_record_with_the_miss_and_every_step_in_order() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first acquire (miss)");

    let records = written(&collector);
    assert_eq!(records.len(), 1, "one record: {records:#?}");
    let record = &records[0];
    assert_eq!(record.target, "gadget.compile");
    assert_eq!(record.origin, Origin::Host);
    assert_eq!(record.gadget.as_deref(), Some("minimal-gadget"));
    assert_eq!(record.message, "Compiled minimal-gadget (cache-miss)");
    assert_eq!(field_names(record)[..2], ["read", "wasm_bytes"]);
    let steps: Vec<_> = field_names(record)
        .into_iter()
        .filter(|name| ["read", "compile", "write", "deserialize"].contains(name))
        .collect();
    assert_eq!(steps, ["read", "compile", "write", "deserialize"]);
    assert_eq!(
        field(record, "cache"),
        Some(&Value::Text("cache-miss".into()))
    );
    assert!(record.duration.is_some());
}

#[test]
fn a_cache_hit_reads_and_deserializes_but_neither_compiles_nor_writes() {
    let runtime = test_runtime();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    warm_cache(&runtime, tmp.path());

    let (mut cached, collector) = collecting_component(runtime, tmp.path().to_path_buf());
    cached.acquire().expect("hit acquire");

    let records = written(&collector);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].message, "Compiled minimal-gadget (cache-hit)");
    let names = field_names(&records[0]);
    assert!(
        names.contains(&"read") && names.contains(&"deserialize"),
        "{names:?}"
    );
    assert!(
        !names.contains(&"compile") && !names.contains(&"write"),
        "{names:?}"
    );
}

#[test]
fn a_re_acquire_after_release_only_deserializes() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first");
    cached.release();
    cached.acquire().expect("re-acquire");

    let records = written(&collector);
    assert_eq!(records.len(), 2, "one record per acquire that did work");
    let second = &records[1];
    assert_eq!(second.message, "Compiled minimal-gadget (re-acquire)");
    assert_eq!(field_names(second), ["deserialize", "cache"]);
}

#[test]
fn acquiring_a_component_that_is_already_in_memory_writes_nothing() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first");
    cached.acquire().expect("second, resident");
    assert_eq!(written(&collector).len(), 1);
}

#[test]
fn instantiate_writes_one_prepared_record_with_validate_and_instantiate_steps() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(test_runtime(), tmp.path().to_path_buf());
    let _instance = cached.instantiate(test_caps()).expect("instantiate");

    let records = written(&collector);
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, Level::Info);
    assert_eq!(records[0].message, "Prepared minimal-gadget");
    let names = field_names(&records[0]);
    let validate = names
        .iter()
        .position(|n| *n == "validate")
        .expect("validate");
    let instantiate = names
        .iter()
        .position(|n| *n == "instantiate")
        .expect("instantiate");
    let cache = names.iter().position(|n| *n == "cache").expect("cache");
    assert!(cache < validate && validate < instantiate, "{names:?}");
}

// ---- corrupt cache warning emission ---------------------

#[test]
fn a_corrupt_cache_writes_a_warn_record_about_the_gadget() {
    let runtime = test_runtime();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_path = warm_cache(&runtime, tmp.path());
    std::fs::write(&cache_path, b"garbage").expect("corrupt file");

    let (mut cached, collector) = collecting_component(runtime, tmp.path().to_path_buf());
    cached.acquire().expect("acquire after corruption");

    let records = written(&collector);
    let warn = records
        .iter()
        .find(|r| r.level == Level::Warn && r.message.contains("corrupt compile cache"))
        .unwrap_or_else(|| panic!("expected a warn record, got {records:#?}"));
    assert_eq!(warn.gadget.as_deref(), Some("minimal-gadget"));
    let done = records.last().expect("the compile record");
    assert_eq!(done.message, "Compiled minimal-gadget (cache-miss)");
}

// ---- compile failure reaches the user ---------------------

/// A gadget directory whose component is not valid WASM, built
/// from the minimal fixture's manifest.
fn invalid_component_source(root: &Path) -> Arc<dyn GadgetSource + Send + Sync> {
    use crate::wasm::source::DirectorySource;
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal-gadget");
    let gadget_dir = root.join("invalid-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("create gadget dir");
    std::fs::copy(
        fixture.join("manifest.toml"),
        gadget_dir.join("manifest.toml"),
    )
    .expect("copy manifest");
    std::fs::write(gadget_dir.join("minimal_gadget.wasm"), b"not a component")
        .expect("write invalid component");
    Arc::new(DirectorySource::open(gadget_dir).expect("open invalid gadget"))
}

fn shown_message(error: &anyhow::Error) -> &str {
    &error
        .downcast_ref::<crate::gadgets::GadgetMessage>()
        .unwrap_or_else(|| panic!("no GadgetMessage in the chain: {error:#}"))
        .0
}

#[test]
fn a_corrupt_cache_and_a_failing_recompile_say_the_gadget_could_not_be_compiled() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let runtime = test_runtime();
    let source = invalid_component_source(tmp.path());
    let gadget_data = tmp.path().join("gadget-home/invalid");

    let wasm = source.read_wasm().expect("read wasm");
    let cache_dir = gadget_data.join("compile-cache");
    std::fs::create_dir_all(&cache_dir).expect("create cache dir");
    std::fs::write(cache_dir.join(cache_filename(&runtime, &wasm)), b"garbage")
        .expect("corrupt cache file");

    let mut cached = CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
    let error = cached
        .instantiate(test_caps())
        .err()
        .expect("neither the cache nor the recompile works");

    let message = shown_message(&error);
    assert!(
        message.starts_with("Minimal Test Gadget could not be compiled: "),
        "{message}"
    );
    assert!(
        !message.contains('\n'),
        "one line for the notice: {message}"
    );
}

#[test]
fn an_invalid_component_without_a_cache_says_the_gadget_could_not_be_compiled() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let source = invalid_component_source(tmp.path());
    let mut cached = CachedComponent::new(
        test_runtime(),
        LogContext::test_context(),
        source,
        tmp.path().join("gadget-home/invalid"),
    );

    let error = cached.acquire().expect_err("the component is invalid");

    assert!(
        shown_message(&error).starts_with("Minimal Test Gadget could not be compiled: "),
        "{error:#}"
    );
}

#[test]
fn the_line_for_an_invalid_component_names_the_compile_step_and_wasmtimes_outer_message() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let source = invalid_component_source(tmp.path());
    let mut cached = CachedComponent::new(
        test_runtime(),
        LogContext::test_context(),
        source,
        tmp.path().join("gadget-home/invalid"),
    );

    let error = cached.acquire().expect_err("the component is invalid");

    assert_eq!(
        shown_message(&error),
        "Minimal Test Gadget could not be compiled: compile WASM component: \
             failed to parse WebAssembly module"
    );
}

#[test]
fn instantiate_after_release_reacquires() {
    let runtime = test_runtime();
    let source = minimal_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        LogContext::test_context(),
        source,
        tmp.path().to_path_buf(),
    );
    cached.acquire().expect("acquire");
    cached.release();

    let instance = cached
        .instantiate(test_caps())
        .expect("instantiate after release");
    instance.enable().expect("guest enable");
}
