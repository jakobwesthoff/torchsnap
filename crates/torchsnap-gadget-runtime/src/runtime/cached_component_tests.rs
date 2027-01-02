// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::runtime::wiring::InstanceWiring;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_helper_compile::ANSWER_COMPONENT;

fn test_runtime() -> Arc<WasmRuntime> {
    WasmRuntime::new(crate::runtime::Compiler::InProcess).expect("WasmRuntime::new")
}

fn minimal_source() -> Arc<dyn GadgetSource + Send + Sync> {
    use torchsnap_gadget_services::gadget_source::source::DirectorySource;
    let fixture_root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal-gadget");
    Arc::new(DirectorySource::open(fixture_root).expect("open minimal fixture"))
}

/// The minimal fixture with a component of 142 bytes in place of its own,
/// for the tests that compile and never instantiate: it takes a few
/// milliseconds where the fixture's takes a quarter of a second.
fn small_source() -> Arc<dyn GadgetSource + Send + Sync> {
    Arc::new(SmallSource(minimal_source()))
}

struct SmallSource(Arc<dyn GadgetSource + Send + Sync>);

impl GadgetSource for SmallSource {
    fn manifest(&self) -> &torchsnap_gadget_manifest::Manifest {
        self.0.manifest()
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.0.read_file(path)
    }

    // The trait's `read_wasm_with` streams these bytes too.
    fn read_wasm(&self) -> anyhow::Result<Vec<u8>> {
        Ok(ANSWER_COMPONENT.to_vec())
    }

    fn file_exists(&self, path: &str) -> anyhow::Result<bool> {
        self.0.file_exists(path)
    }

    fn root_path(&self) -> &Path {
        self.0.root_path()
    }
}

fn test_caps() -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    use torchsnap_gadget_services::caps::*;
    Arc::new(ProvisionedCaps {
        opener: Some(Arc::new(OpenerCap::from_closures(
            OpenerPermissionsDef {
                schemes: vec![],
                open_path: false,
                reveal_path: false,
            },
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        ))),
        http: Some(Arc::new(HttpCap::new(vec![]))),
        clipboard: Some(Arc::new(ClipboardCap::new(Box::new(|_, _| Ok(()))))),
        path_resolver: Some(Arc::new(PathResolverCap::new(
            torchsnap_base::paths::GadgetPaths {
                platform: Arc::new(torchsnap_base::paths::PlatformPaths {
                    home: std::path::PathBuf::from("/tmp/test"),
                    xdg_config: std::path::PathBuf::from("/tmp/test/.config"),
                    xdg_data: std::path::PathBuf::from("/tmp/test/.local/share"),
                }),
                gadget_data: std::path::PathBuf::from("/tmp/test-data"),
                gadget_archive: std::path::PathBuf::from("/tmp/test-archive"),
            },
        ))),
        ..Default::default()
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
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );

    assert!(cached.component.is_none());
    assert!(!gadget_data.join("compile-cache").exists());
}

// ---- First acquire / cache miss --------------------------

#[test]
fn acquire_compiles_and_writes_cache_file() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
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
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("deep/nested/gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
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
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    // First construction + acquire: populates cache.
    let mut first = CachedComponent::new(
        Arc::clone(&runtime),
        quiet_console(),
        Arc::clone(&source),
        gadget_data.join("compile-cache"),
    );
    first.acquire().expect("first acquire");

    let cache_dir = gadget_data.join("compile-cache");
    let cwasm_path = std::fs::read_dir(&cache_dir)
        .expect("read")
        .filter_map(|e| e.ok())
        .next()
        .expect("one entry")
        .path();
    // An hour ago, so a second write shows even when it follows within one
    // tick of the file system's clock.
    std::fs::File::open(&cwasm_path)
        .expect("open the cache file")
        .set_modified(std::time::SystemTime::now() - ONE_HOUR)
        .expect("set the modification time");
    let mtime_before = std::fs::metadata(&cwasm_path)
        .expect("metadata")
        .modified()
        .expect("mtime");

    // Second construction + acquire: should hit cache.
    let mut second = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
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
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    // First acquire to get the correct filename. The component maps the
    // cache file, and overwriting a mapped file in place truncates it
    // under the mapping, which raises SIGBUS on Linux at the next touch,
    // so it is gone before the file is corrupted.
    let cache_path = {
        let mut cached = CachedComponent::new(
            Arc::clone(&runtime),
            quiet_console(),
            Arc::clone(&source),
            gadget_data.join("compile-cache"),
        );
        cached.acquire().expect("first acquire");
        cache_path_of(&runtime, &source, &gadget_data)
    };

    // Corrupt the cache file.
    std::fs::write(&cache_path, b"garbage").expect("corrupt file");

    // New construction should detect corruption and recompile.
    let mut fresh = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    fresh.acquire().expect("acquire after corruption");

    // File should now be valid again.
    let size = std::fs::metadata(&cache_path).expect("metadata").len();
    assert!(size > 10, "cache file should be larger than garbage bytes");
}

// ---- Hash invalidation / stale cleanup -------------------

#[test]
fn stale_entries_from_old_engine_pruned() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");
    let cache_dir = gadget_data.join("compile-cache");

    std::fs::create_dir_all(&cache_dir).expect("create dir");
    let stale = cache_dir.join("deadbeef.0000000000000000.cwasm");
    std::fs::write(&stale, b"old").expect("write stale");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    cached.acquire().expect("acquire");

    assert!(!stale.exists(), "stale entry should have been pruned");
}

#[test]
fn unrelated_files_not_deleted() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");
    let cache_dir = gadget_data.join("compile-cache");

    std::fs::create_dir_all(&cache_dir).expect("create dir");
    let unrelated = cache_dir.join("notes.txt");
    std::fs::write(&unrelated, b"keep me").expect("write");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    cached.acquire().expect("acquire");

    assert!(unrelated.exists(), "non-.cwasm files should be left alone");
}

// ---- acquire / release lifecycle -------------------------

#[test]
fn release_drops_component() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    cached.acquire().expect("acquire");
    assert!(cached.component.is_some());

    cached.release();
    assert!(cached.component.is_none());
}

#[test]
fn acquire_after_release_reloads_from_disk() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    cached.acquire().expect("first acquire");
    cached.release();
    cached.acquire().expect("re-acquire after release");
    assert!(cached.component.is_some());
}

#[test]
fn release_after_release_is_idempotent() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        tmp.path().join("compile-cache"),
    );
    cached.acquire().expect("acquire");
    cached.release();
    cached.release(); // should not panic
}

#[test]
fn acquire_twice_is_idempotent() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        tmp.path().join("compile-cache"),
    );
    cached.acquire().expect("first");
    cached.acquire().expect("second");
}

/// A cache file that went away between a release and the next acquire is
/// a cache miss: the gadget compiles again instead of failing for good.
#[test]
fn an_acquire_after_release_recompiles_a_cache_file_that_is_gone() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let gadget_data = tmp.path().join("gadget-home/test");
    let (log, collector) = collecting_console();
    let mut cached = CachedComponent::new(
        Arc::clone(&runtime),
        log,
        Arc::clone(&source),
        gadget_data.join("compile-cache"),
    );
    cached.acquire().expect("first acquire");
    let cache_path = cache_path_of(&runtime, &source, &gadget_data);
    cached.release();
    std::fs::remove_file(&cache_path).expect("delete cache file");

    cached.acquire().expect("the acquire compiles again");

    assert!(cache_path.is_file(), "the cache file is written again");
    let last = written(&collector).pop().expect("a record per acquire");
    assert_eq!(last.message, "Compiled the gadget");
}

/// The opcode of `i32.const`, which the constant follows.
const I32_CONST: u8 = 0x41;

/// A developer rebuilds the WASM of a gadget in a directory and turns it
/// off and on: the next acquire reads the new bytes and compiles them.
#[test]
fn an_acquire_after_release_takes_a_rebuilt_component() {
    use torchsnap_gadget_services::gadget_source::source::DirectorySource;
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal-gadget");
    let gadget_dir = tmp.path().join("minimal-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("create gadget dir");
    std::fs::copy(
        fixture.join("manifest.toml"),
        gadget_dir.join("manifest.toml"),
    )
    .expect("copy the manifest");
    std::fs::write(gadget_dir.join("minimal_gadget.wasm"), ANSWER_COMPONENT)
        .expect("write the component");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(gadget_dir.clone()).expect("open the copy"));
    let runtime = test_runtime();
    let cache_dir = tmp.path().join("compile-cache");
    let mut cached = CachedComponent::new(
        Arc::clone(&runtime),
        quiet_console(),
        Arc::clone(&source),
        cache_dir.clone(),
    );
    cached.acquire().expect("first acquire");
    cached.release();

    let mut rebuilt = ANSWER_COMPONENT;
    let answer = rebuilt
        .windows(2)
        .position(|code| code == [I32_CONST, 42])
        .expect("the component returns 42");
    rebuilt[answer + 1] = 43;
    std::fs::write(gadget_dir.join("minimal_gadget.wasm"), rebuilt).expect("rebuild");
    cached.acquire().expect("acquire after the rebuild");

    assert_eq!(
        names_in(&cache_dir),
        [cache_filename(&runtime, &blake3::hash(&rebuilt))]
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
        quiet_console(),
        source,
        tmp.path().join("compile-cache"),
    );
    let instance = cached
        .instantiate(InstanceWiring::quiet(test_caps()))
        .expect("instantiate");
    instance.enable().expect("guest enable");
}

// =========================================================
// Console records
//
// What `CachedComponent` writes on top of the cache lifecycle,
// read back from a collecting console.
// =========================================================

use torchsnap_base::console::{Collector, Origin, Record, Value};

/// The minimal fixture over a cache in `gadget_data`, and its records.
fn collecting_component(
    runtime: Arc<WasmRuntime>,
    gadget_data: std::path::PathBuf,
) -> (CachedComponent, Collector) {
    collecting_component_of(minimal_source(), runtime, gadget_data)
}

/// [`collecting_component`] over the [`small_source`].
fn collecting_small_component(
    runtime: Arc<WasmRuntime>,
    gadget_data: std::path::PathBuf,
) -> (CachedComponent, Collector) {
    collecting_component_of(small_source(), runtime, gadget_data)
}

fn collecting_component_of(
    source: Arc<dyn GadgetSource + Send + Sync>,
    runtime: Arc<WasmRuntime>,
    gadget_data: std::path::PathBuf,
) -> (CachedComponent, Collector) {
    let (log, collector) = collecting_console();
    (
        CachedComponent::new(runtime, log, source, gadget_data.join("compile-cache")),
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
        quiet_console(),
        small_source(),
        gadget_data.join("compile-cache"),
    );
    warmup.acquire().expect("warmup acquire");
    cache_path_of(runtime, &small_source(), gadget_data)
}

/// The cache file of `source` in the compile cache below `gadget_data`.
fn cache_path_of(
    runtime: &WasmRuntime,
    source: &Arc<dyn GadgetSource + Send + Sync>,
    gadget_data: &std::path::Path,
) -> PathBuf {
    let wasm = source.read_wasm().expect("read wasm");
    gadget_data
        .join("compile-cache")
        .join(cache_filename(runtime, &blake3::hash(&wasm)))
}

#[test]
fn a_first_acquire_writes_one_record_with_the_miss_and_every_step_in_order() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) =
        collecting_small_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first acquire (miss)");

    let records = written(&collector);
    assert_eq!(records.len(), 1, "one record: {records:#?}");
    let record = &records[0];
    assert_eq!(record.target, "gadget.compile");
    assert_eq!(record.origin, Origin::Host);
    assert_eq!(record.gadget.as_deref(), Some("minimal-gadget"));
    assert_eq!(record.message, "Compiled the gadget");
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

    let (mut cached, collector) = collecting_small_component(runtime, tmp.path().to_path_buf());
    cached.acquire().expect("hit acquire");

    let records = written(&collector);
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Loaded the compiled gadget from the cache"
    );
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

/// After a release the next acquire reads and hashes the WASM again, so it
/// finds the cache file the WASM has now.
#[test]
fn an_acquire_after_release_reads_the_wasm_and_hits_the_cache() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) =
        collecting_small_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first");
    cached.release();
    cached.acquire().expect("re-acquire");

    let records = written(&collector);
    assert_eq!(records.len(), 2, "one record per acquire that did work");
    let second = &records[1];
    assert_eq!(second.message, "Loaded the compiled gadget from the cache");
    assert_eq!(
        field_names(second),
        ["read", "wasm_bytes", "deserialize", "cache"]
    );
}

/// The cache file holds what wasmtime's `precompile_component` returns for
/// the WASM, written as it is.
#[test]
fn a_miss_writes_the_bytes_precompile_component_returns() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let mut cached = CachedComponent::new(
        Arc::clone(&runtime),
        quiet_console(),
        Arc::clone(&source),
        tmp.path().join("compile-cache"),
    );

    cached.acquire().expect("compiles");

    let wasm = source.read_wasm().expect("read wasm");
    let expected = runtime
        .engine()
        .precompile_component(&wasm)
        .expect("the fixture compiles");
    let written = std::fs::read(cache_path_of(&runtime, &source, tmp.path())).expect("the file");
    assert!(
        written == expected,
        "the cache file differs from precompile_component's bytes"
    );
}

#[test]
fn acquiring_a_component_that_is_already_in_memory_writes_nothing() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) =
        collecting_small_component(test_runtime(), tmp.path().to_path_buf());
    cached.acquire().expect("first");
    cached.acquire().expect("second, resident");
    assert_eq!(written(&collector).len(), 1);
}

#[test]
fn instantiate_writes_one_prepared_record_with_validate_and_instantiate_steps() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(test_runtime(), tmp.path().to_path_buf());
    let _instance = cached
        .instantiate(InstanceWiring::quiet(test_caps()))
        .expect("instantiate");

    let records = written(&collector);
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, Level::Info);
    assert_eq!(records[0].message, "Compiled the gadget");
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

    let (mut cached, collector) = collecting_small_component(runtime, tmp.path().to_path_buf());
    cached.acquire().expect("acquire after corruption");

    let records = written(&collector);
    let warn = records
        .iter()
        .find(|r| {
            r.level == Level::Warn && r.message.contains("Could not read the compile cache entry")
        })
        .unwrap_or_else(|| panic!("expected a warn record, got {records:#?}"));
    assert_eq!(warn.gadget.as_deref(), Some("minimal-gadget"));
    let done = records.last().expect("the compile record");
    assert_eq!(done.message, "Compiled the gadget");
}

// ---- compile failure reaches the user ---------------------

/// A gadget directory whose component is not valid WASM, built
/// from the minimal fixture's manifest.
fn invalid_component_source(root: &Path) -> Arc<dyn GadgetSource + Send + Sync> {
    use torchsnap_gadget_services::gadget_source::source::DirectorySource;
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
        .downcast_ref::<torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage>()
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
    std::fs::write(
        cache_dir.join(cache_filename(&runtime, &blake3::hash(&wasm))),
        b"garbage",
    )
    .expect("corrupt cache file");

    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        source,
        gadget_data.join("compile-cache"),
    );
    let error = cached
        .instantiate(InstanceWiring::quiet(test_caps()))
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
        quiet_console(),
        source,
        tmp.path().join("gadget-home/invalid").join("compile-cache"),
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
        quiet_console(),
        source,
        tmp.path().join("gadget-home/invalid").join("compile-cache"),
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
        quiet_console(),
        source,
        tmp.path().join("compile-cache"),
    );
    cached.acquire().expect("acquire");
    cached.release();

    let instance = cached
        .instantiate(InstanceWiring::quiet(test_caps()))
        .expect("instantiate after release");
    instance.enable().expect("guest enable");
}

// ---- The cache's temporary files -------

/// What a cache directory of `source` holds after an acquire, sorted.
fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read cache dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// A temporary file with its modification time `age` ago.
fn temporary_file_aged(dir: &std::path::Path, name: &str, age: std::time::Duration) {
    std::fs::create_dir_all(dir).expect("cache dir");
    let file = std::fs::File::create(dir.join(name)).expect("temporary file");
    file.set_modified(std::time::SystemTime::now() - age)
        .expect("set the modification time");
}

const ONE_HOUR: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Writers of one cache directory each write a file of their own and move
/// it into place, so a second process (or an earlier crash) cannot block a
/// write by holding the name a shared temporary file would have.
#[test]
fn an_acquire_compiles_although_the_old_fixed_temporary_name_is_taken() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    let wasm = source.read_wasm().expect("wasm bytes");
    let filename = cache_filename(&runtime, &blake3::hash(&wasm));
    std::fs::create_dir_all(cache_dir.join(format!("{filename}.tmp"))).expect("a blocking entry");

    let mut cached = CachedComponent::new(runtime, quiet_console(), source, cache_dir.clone());

    cached
        .acquire()
        .expect("the compile does not need that name");
    assert!(cache_dir.join(&filename).is_file());
}

/// A regression guard, not the proof of the test above: a race needs luck
/// to show, so a few rounds of it run. Each round writes a compiled file.
/// It compiles the real fixture, as the compile time spreads the two writes
/// and a small component would change how often they meet.
#[test]
fn two_acquires_of_one_content_into_one_directory_both_succeed() {
    let runtime = test_runtime();
    let source = minimal_source();
    let wasm = source.read_wasm().expect("wasm bytes");
    let filename = cache_filename(&runtime, &blake3::hash(&wasm));

    for _ in 0..5 {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let cache_dir = tmp.path().join("compile-cache");
        let writers: Vec<_> = (0..2)
            .map(|_| {
                let (runtime, source, cache_dir) =
                    (Arc::clone(&runtime), Arc::clone(&source), cache_dir.clone());
                std::thread::spawn(move || {
                    CachedComponent::new(runtime, quiet_console(), source, cache_dir)
                        .acquire()
                        .map(drop)
                        .map_err(|error| format!("{error:#}"))
                })
            })
            .collect();
        for writer in writers {
            writer
                .join()
                .expect("no writer panics")
                .expect("both writers get the component");
        }

        assert_eq!(names_in(&cache_dir), std::slice::from_ref(&filename));
    }
}

#[test]
fn an_acquire_removes_a_temporary_file_older_than_an_hour() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    temporary_file_aged(&cache_dir, "orphan.tmp", ONE_HOUR * 2);

    let mut cached = CachedComponent::new(
        test_runtime(),
        quiet_console(),
        small_source(),
        cache_dir.clone(),
    );
    cached.acquire().expect("acquire");

    let names = names_in(&cache_dir);
    assert!(!names.contains(&"orphan.tmp".to_owned()), "{names:?}");
    assert_eq!(names.len(), 1, "only the compiled file stays: {names:?}");
}

#[test]
fn an_acquire_keeps_a_temporary_file_that_may_still_be_written() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    temporary_file_aged(&cache_dir, "writing.tmp", std::time::Duration::ZERO);
    temporary_file_aged(
        &cache_dir,
        "nearly-old.tmp",
        ONE_HOUR - std::time::Duration::from_secs(60),
    );

    let mut cached = CachedComponent::new(
        test_runtime(),
        quiet_console(),
        small_source(),
        cache_dir.clone(),
    );
    cached.acquire().expect("acquire");

    let names = names_in(&cache_dir);
    assert!(names.contains(&"writing.tmp".to_owned()), "{names:?}");
    assert!(names.contains(&"nearly-old.tmp".to_owned()), "{names:?}");
}

#[test]
fn removing_an_old_temporary_file_keeps_the_compiled_file_of_the_current_content() {
    let runtime = test_runtime();
    let source = small_source();
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    let wasm = source.read_wasm().expect("wasm bytes");
    let filename = cache_filename(&runtime, &blake3::hash(&wasm));
    let mut first = CachedComponent::new(
        Arc::clone(&runtime),
        quiet_console(),
        Arc::clone(&source),
        cache_dir.clone(),
    );
    first.acquire().expect("compiles into the cache");
    temporary_file_aged(&cache_dir, "orphan.tmp", ONE_HOUR * 2);

    let mut second = CachedComponent::new(runtime, quiet_console(), source, cache_dir.clone());
    second.acquire().expect("hits the cache");

    assert_eq!(names_in(&cache_dir), [filename]);
}

/// A `.tmp` entry that is not a file (a directory a person left) is not
/// removed, and the warning about a prune that failed is not written for it.
#[test]
fn an_old_entry_that_is_not_a_file_is_left_alone() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    std::fs::create_dir_all(cache_dir.join("folder.tmp")).expect("a folder");
    let old = std::fs::File::open(cache_dir.join("folder.tmp")).expect("open the folder");
    old.set_modified(std::time::SystemTime::now() - ONE_HOUR * 2)
        .expect("set the modification time");
    let (log, collector) = collecting_console();

    let mut cached = CachedComponent::new(test_runtime(), log, small_source(), cache_dir.clone());
    cached.acquire().expect("acquire");

    assert!(cache_dir.join("folder.tmp").is_dir());
    let warnings: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.level == Level::Warn)
        .collect();
    assert!(warnings.is_empty(), "{warnings:?}");
}

// =========================================================
// Compiling in the helper
//
// The helper is this test binary, re-executed for one of the entry
// tests below, which serve the compile kind.
// =========================================================

use super::super::Compiler;
use super::super::compiler::REINSTALL;
use super::super::limits::GuestLimits;
use std::io::Write as _;
use torchsnap_base::helper::{Failure, Program, Serve, serve_test_entry};
use torchsnap_helper_compile::{Compile, CompileServer, EngineHash};

const ENTRIES: &str = "runtime::cached_component::tests::";

fn helper_runtime(entry: &str, limits: GuestLimits) -> Arc<WasmRuntime> {
    let program = Program::test_binary(&format!("{ENTRIES}{entry}"), &[]);
    WasmRuntime::with_limits(Compiler::Helper(Some(program)), limits).expect("the runtime builds")
}

/// What a helper does instead of compiling.
enum Fault {
    /// Reports the hash of another engine.
    ForeignEngine,
    /// Writes a line to stderr and aborts.
    Crash,
    /// Never answers.
    Hang,
}

impl Serve<Compile> for Fault {
    fn identity(&self) -> EngineHash {
        match self {
            Fault::ForeignEngine => EngineHash("0000000000000000".to_owned()),
            Fault::Crash | Fault::Hang => Serve::<Compile>::identity(&CompileServer::new()),
        }
    }

    fn handle(
        &mut self,
        (): (),
        _wasm: &mut dyn std::io::Read,
    ) -> Result<((), torchsnap_base::helper::Payload<'static>), Failure> {
        match self {
            Fault::Crash => {
                torchsnap_base::best_effort::discard(
                    writeln!(std::io::stderr(), "the compiler gave up"),
                    "the abort is what the test reads",
                );
                std::process::abort()
            }
            Fault::ForeignEngine | Fault::Hang => loop {
                std::thread::park();
            },
        }
    }
}

#[test]
fn compile_entry() {
    serve_test_entry::<Compile, _>(CompileServer::new);
}

#[test]
fn foreign_engine_entry() {
    serve_test_entry::<Compile, _>(|| Fault::ForeignEngine);
}

#[test]
fn crash_entry() {
    serve_test_entry::<Compile, _>(|| Fault::Crash);
}

#[test]
fn hang_entry() {
    serve_test_entry::<Compile, _>(|| Fault::Hang);
}

fn cwasm_files(cache_dir: &Path) -> Vec<String> {
    std::fs::read_dir(cache_dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".cwasm"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_miss_compiles_in_the_helper_and_records_its_start() {
    let runtime = helper_runtime("compile_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(Arc::clone(&runtime), tmp.path().into());

    cached.acquire().expect("the helper compiles");

    let source = minimal_source();
    let expected = runtime
        .engine()
        .precompile_component(&source.read_wasm().expect("read wasm"))
        .expect("the fixture compiles");
    let written_file =
        std::fs::read(cache_path_of(&runtime, &source, tmp.path())).expect("the file");
    assert!(
        written_file == expected,
        "the file differs from precompile_component's bytes"
    );
    let records = written(&collector);
    let steps: Vec<_> = field_names(&records[0])
        .into_iter()
        .filter(|name| ["helper_start", "compile", "write"].contains(name))
        .collect();
    assert_eq!(steps, ["helper_start", "compile", "write"]);
}

#[test]
fn an_installation_without_a_helper_fails_the_start_with_the_reinstall_text() {
    let runtime = WasmRuntime::new(Compiler::Helper(None)).expect("the runtime builds");
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, _collector) = collecting_component(runtime, tmp.path().into());

    let error = cached.acquire().expect_err("nothing compiles");

    assert_eq!(
        shown_message(&error),
        format!("Minimal Test Gadget could not be compiled: {REINSTALL}")
    );
    assert!(cwasm_files(&tmp.path().join("compile-cache")).is_empty());
}

#[test]
fn a_helper_of_another_engine_fails_the_start_with_the_reinstall_text() {
    let runtime = helper_runtime("foreign_engine_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, _collector) = collecting_component(runtime, tmp.path().into());

    let error = cached.acquire().expect_err("the helper does not match");

    assert_eq!(
        shown_message(&error),
        format!("Minimal Test Gadget could not be compiled: {REINSTALL}")
    );
    assert!(cwasm_files(&tmp.path().join("compile-cache")).is_empty());
}

#[cfg(unix)]
#[test]
fn a_crashed_helper_fails_the_start_with_its_signal_and_keeps_its_stderr() {
    let runtime = helper_runtime("crash_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, collector) = collecting_component(runtime, tmp.path().into());

    let error = cached.acquire().expect_err("the helper crashes");

    assert_eq!(
        shown_message(&error),
        "Minimal Test Gadget could not be compiled: \
         the compiler process ended unexpectedly (signal 6)"
    );
    let records = written(&collector);
    let stderr = field(records.last().expect("the compile record"), "helper_stderr");
    assert!(
        matches!(stderr, Some(Value::Text(text)) if text.contains("the compiler gave up")),
        "{stderr:?}"
    );
    assert!(cwasm_files(&tmp.path().join("compile-cache")).is_empty());
}

#[test]
fn a_compile_past_its_limit_fails_the_start() {
    let limits = GuestLimits {
        compile: std::time::Duration::from_secs(1),
        ..GuestLimits::default()
    };
    let runtime = helper_runtime("hang_entry", limits);
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let (mut cached, _collector) = collecting_component(runtime, tmp.path().into());

    let error = cached.acquire().expect_err("the helper hangs");

    assert_eq!(
        shown_message(&error),
        "Minimal Test Gadget could not be compiled: compiling took longer than 1 s"
    );
    assert!(cwasm_files(&tmp.path().join("compile-cache")).is_empty());
}

/// The helper reports a component it cannot compile with wasmtime's
/// outer message, the line an in-process compile shows.
#[test]
fn a_component_the_helper_cannot_compile_shows_wasmtimes_outer_message() {
    let runtime = helper_runtime("compile_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        invalid_component_source(tmp.path()),
        tmp.path().join("compile-cache"),
    );

    let error = cached.acquire().expect_err("the component is invalid");

    assert_eq!(
        shown_message(&error),
        "Minimal Test Gadget could not be compiled: compile WASM component: \
         failed to parse WebAssembly module"
    );
}

/// The line the user sees leaves the cause out, so the log is where it has
/// to stand, as after a compile in this process.
#[test]
fn a_component_the_helper_cannot_compile_keeps_wasmtimes_cause_for_the_log() {
    let chain_of = |runtime: Arc<WasmRuntime>| {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let mut cached = CachedComponent::new(
            runtime,
            quiet_console(),
            invalid_component_source(tmp.path()),
            tmp.path().join("compile-cache"),
        );
        let error = cached.acquire().expect_err("the component is invalid");
        format!("{error:#}")
    };

    assert_eq!(
        chain_of(helper_runtime("compile_entry", GuestLimits::default())),
        chain_of(test_runtime())
    );
}

/// The minimal fixture, whose component stream ends 10 bytes before the
/// length it states, as when the file shrinks while it is read.
struct ShortSource(Arc<dyn GadgetSource + Send + Sync>);

impl GadgetSource for ShortSource {
    fn manifest(&self) -> &torchsnap_gadget_manifest::Manifest {
        self.0.manifest()
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.0.read_file(path)
    }

    fn read_wasm_with(
        &self,
        read: &mut dyn FnMut(&mut dyn std::io::Read, u64) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.0
            .read_wasm_with(&mut |wasm, length| read(wasm, length + 10))
    }

    fn file_exists(&self, path: &str) -> anyhow::Result<bool> {
        self.0.file_exists(path)
    }

    fn root_path(&self) -> &Path {
        self.0.root_path()
    }
}

#[test]
fn a_component_stream_that_ends_early_fails_the_start() {
    let runtime = helper_runtime("compile_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let cache_dir = tmp.path().join("compile-cache");
    let mut cached = CachedComponent::new(
        runtime,
        quiet_console(),
        Arc::new(ShortSource(minimal_source())),
        cache_dir.clone(),
    );

    let error = cached.acquire().expect_err("the stream is short");

    let message = shown_message(&error);
    assert!(
        message.starts_with(
            "Minimal Test Gadget could not be compiled: read the WASM component: the payload ended after"
        ),
        "{message}"
    );
    assert!(cwasm_files(&cache_dir).is_empty());
    assert!(
        std::fs::read_dir(&cache_dir)
            .expect("the compile created the directory")
            .next()
            .is_none(),
        "no temporary file is left"
    );
}

#[test]
fn two_first_acquires_at_once_each_write_their_file() {
    let runtime = helper_runtime("compile_entry", GuestLimits::default());
    let tmp = tempfile::TempDir::new().expect("tempdir");

    let acquires: Vec<_> = ["one", "two"]
        .into_iter()
        .map(|name| {
            let cache_dir = tmp.path().join(name).join("compile-cache");
            let runtime = Arc::clone(&runtime);
            std::thread::spawn(move || {
                let mut cached =
                    CachedComponent::new(runtime, quiet_console(), minimal_source(), cache_dir);
                cached
                    .acquire()
                    .map(|_| ())
                    .map_err(|error| format!("{error:#}"))
            })
        })
        .collect();
    for acquire in acquires {
        acquire
            .join()
            .expect("no panic")
            .expect("the compile succeeds");
    }

    for name in ["one", "two"] {
        assert_eq!(
            cwasm_files(&tmp.path().join(name).join("compile-cache")).len(),
            1
        );
    }
}

// ---- The cache that tests share ---------------------------

/// `WasmRuntime::compile_shared` and a bridge take the same file, so a
/// fixture is compiled once for both.
#[test]
fn a_fixture_compiled_for_the_tests_is_a_cache_hit_for_a_bridge() {
    let runtime = test_runtime();
    let source = small_source();
    let wasm = source.read_wasm().expect("read wasm");

    runtime.compile_shared(&wasm);

    let shared = torchsnap_test_support::compile_cache::dir_for(&wasm, |_| {
        panic!("compile_shared warmed the directory of this content")
    });
    let compiled = shared.join(cache_filename(&runtime, &blake3::hash(&wasm)));
    let (log, collector) = collecting_console();
    let mut cached = CachedComponent::new(runtime, log, source, shared);
    cached.acquire().expect("acquire");
    // The directory outlives the run. A file left in it would be a hit in
    // the next run, whoever wrote it.
    std::fs::remove_file(compiled).expect("remove the compiled file");
    let last = written(&collector).pop().expect("a record of the acquire");
    assert_eq!(last.message, "Loaded the compiled gadget from the cache");
}
