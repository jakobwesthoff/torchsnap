// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// CachedComponent — disk-backed compiled component
//
// Wraps a single WASM gadget's compiled `Component` with a
// disk cache and lazy acquire/release semantics for
// in-memory residency. Delegates compilation and
// instantiation to `WasmRuntime`.
//
// On first `acquire()`, the component is either deserialized
// from a cached `.cwasm` file (cache hit) or compiled from
// the gadget source's WASM bytes, serialized to disk, and
// deserialized back as a file-backed (mmap'd) component
// (cache miss). `release()` drops the in-memory component
// without removing the cache file, so the next `acquire()`
// is a cheap deserialization.
//
// Preparing a component writes one `gadget.compile` console
// record when it ends. The steps it ran are fields of that record,
// in the order they ran (`read`, `deserialize`, `compile`, `write`,
// `validate`, `instantiate`), with the cache outcome in `cache`. A
// failing step is named in the error record.
// =========================================================

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use wasmtime::component::Component;

use super::WasmGadgetInstance;
use super::engine::WasmRuntime;
use crate::console::{Level, Log, Operation};
use crate::gadgets::GadgetMessage;
use crate::wasm::logging::channel::LogContext;
use crate::wasm::source::GadgetSource;

/// Disk-backed compiled component with lazy acquire/release.
///
/// Owned by `WasmGadgetBridge`, one per gadget. Construction
/// is cheap (no I/O). The compile-or-deserialize step happens
/// on the first `acquire()` call.
pub struct CachedComponent {
    runtime: Arc<WasmRuntime>,
    log_ctx: LogContext,
    source: Arc<dyn GadgetSource + Send + Sync>,
    /// Cached at construction so the manifest is not re-walked
    /// on every call.
    gadget_id: String,
    /// Console handle whose records are about this gadget. All
    /// host-written records for this component
    /// flow through this handle.
    console: Log,
    cache_dir: PathBuf,
    /// Populated on first `acquire()` and retained across
    /// release/re-acquire cycles so the cache path is known
    /// without re-reading WASM bytes or re-hashing.
    resolved: Option<ResolvedCache>,
    component: Option<Component>,
}

/// Cached state from the first `acquire()` — the resolved
/// cache file path. Survives `release()` so re-acquire can
/// skip the hash computation and go straight to
/// `deserialize_file`.
struct ResolvedCache {
    cache_path: PathBuf,
}

impl CachedComponent {
    /// Create a new cached component scoped to the given
    /// gadget data directory. No disk I/O, no compilation.
    ///
    /// `gadget_data` is the gadget's home root
    /// (`<app_data_dir>/gadget-home/<gadget-id>/`). The cache
    /// directory is `<gadget_data>/compile-cache/`.
    pub fn new(
        runtime: Arc<WasmRuntime>,
        log_ctx: LogContext,
        source: Arc<dyn GadgetSource + Send + Sync>,
        gadget_data: PathBuf,
    ) -> Self {
        let gadget_id = source.manifest().gadget.id.as_str().to_string();
        let console = log_ctx.console.for_gadget(&gadget_id);
        let cache_dir = gadget_data.join("compile-cache");
        Self {
            runtime,
            log_ctx,
            source,
            gadget_id,
            console,
            cache_dir,
            resolved: None,
            component: None,
        }
    }

    /// Ensure the compiled component is loaded into memory
    /// and return a reference to it.
    ///
    /// First call: reads WASM bytes from the gadget source,
    /// checks the disk cache, compiles on miss, and stores
    /// the file-backed component.
    ///
    /// Subsequent calls with component still loaded: returns
    /// the existing reference immediately.
    ///
    /// After `release()`: re-deserializes from the cache file
    /// without re-reading WASM bytes or re-hashing.
    ///
    /// Writes one `gadget.compile` record unless the component
    /// is already in memory. Production code goes through
    /// `instantiate`; this entry point lets the tests check the
    /// compile and cache flow in isolation.
    #[allow(dead_code)]
    pub fn acquire(&mut self) -> anyhow::Result<&Component> {
        let op = self.console.op("gadget.compile");
        match self.acquire_or_explain(&op) {
            Ok(Outcome::Resident) => op.discard(),
            Ok(outcome) => op.finish(format!("Compiled {} ({})", self.gadget_id, outcome.label())),
            Err(error) => {
                op.fail(format!("{} could not be compiled", self.gadget_id), &error);
                return Err(error);
            }
        }
        Ok(self.component.as_ref().expect("acquire just populated"))
    }

    /// Drop the in-memory component to free compiled code
    /// memory. The cache file on disk is retained so the
    /// next `acquire()` re-deserializes cheaply.
    ///
    /// Idempotent — calling on an already-released component
    /// is a no-op.
    pub fn release(&mut self) {
        self.component = None;
    }

    /// Acquire the component and instantiate it into a
    /// ready-to-call gadget instance. One `gadget.compile`
    /// record says how: where the component came from and what
    /// each step cost, "from cold to running".
    pub fn instantiate(
        &mut self,
        caps: std::sync::Arc<crate::caps::ProvisionedCaps>,
    ) -> anyhow::Result<WasmGadgetInstance> {
        let op = self.console.op("gadget.compile");
        match self.instantiate_inner(caps, &op) {
            Ok(instance) => {
                op.finish(format!("Prepared {}", self.gadget_id));
                Ok(instance)
            }
            Err(error) => {
                op.fail(format!("{} could not be prepared", self.gadget_id), &error);
                Err(error)
            }
        }
    }

    fn instantiate_inner(
        &mut self,
        caps: std::sync::Arc<crate::caps::ProvisionedCaps>,
        op: &Operation,
    ) -> anyhow::Result<WasmGadgetInstance> {
        self.acquire_or_explain(op)?;
        let component = self.component.as_ref().expect("acquire just populated");

        op.try_time("validate", || {
            crate::wasm::interface_gate::validate(
                component,
                self.runtime.engine(),
                &caps,
                &self.gadget_id,
            )
        })?;

        op.try_time("instantiate", || {
            self.runtime
                .instantiate(&self.gadget_id, component, &self.log_ctx, caps)
        })
    }

    // =========================================================
    // Internal acquire flow
    // =========================================================

    /// `acquire_inner` with a failure turned into the one line the
    /// user sees: Settings and the launcher notice show a
    /// `GadgetMessage` as it is, and the chain below it stays in the
    /// console record.
    fn acquire_or_explain(&mut self, op: &Operation) -> anyhow::Result<Outcome> {
        self.acquire_inner(op).map_err(|error| {
            let reason = match error.downcast_ref::<super::CompileFailed>() {
                Some(failed) => failed.reason(),
                None => error.root_cause().to_string(),
            };
            let reason = reason.lines().next().unwrap_or_default();
            let name = &self.source.manifest().gadget.name;
            error.context(GadgetMessage(format!(
                "{name} could not be compiled: {reason}"
            )))
        })
    }

    /// Shared body for `acquire()` and the `instantiate()`
    /// path. Adds the steps it ran and the cache outcome as
    /// fields of `op`.
    fn acquire_inner(&mut self, op: &Operation) -> anyhow::Result<Outcome> {
        if self.component.is_some() {
            return Ok(Outcome::Resident);
        }

        let (component, outcome) = match &self.resolved {
            Some(resolved) => {
                // Re-acquire after release: cache file is
                // guaranteed to exist from the first acquire.
                let component = op
                    .try_time("deserialize", || {
                        self.runtime.deserialize_component(&resolved.cache_path)
                    })
                    .context("re-acquire component from cache")?;
                (component, Outcome::ReAcquire)
            }
            None => {
                // First acquire: resolve hash, check disk,
                // compile on miss.
                let (component, cache_path, outcome) = self.first_acquire(op)?;
                self.resolved = Some(ResolvedCache { cache_path });
                (component, outcome)
            }
        };

        self.component = Some(component);
        op.field("cache", outcome.label());
        Ok(outcome)
    }

    /// Resolve the cache path from WASM content + engine
    /// hashes, check disk for a hit, compile on miss.
    /// Returns the loaded component, the cache path and where the
    /// component came from.
    fn first_acquire(&self, op: &Operation) -> anyhow::Result<(Component, PathBuf, Outcome)> {
        let wasm_bytes = op
            .try_time("read", || self.source.read_wasm())
            .context("read WASM bytes from gadget source")?;
        op.field("wasm_bytes", wasm_bytes.len());

        let filename = cache_filename(&self.runtime, &wasm_bytes);
        let cache_path = self.cache_dir.join(&filename);

        // Try cache hit first.
        if cache_path.exists() {
            match op.time("deserialize", || {
                self.runtime.deserialize_component(&cache_path)
            }) {
                Ok(component) => {
                    prune_stale_entries(&self.cache_dir, &filename, &self.console);
                    return Ok((component, cache_path, Outcome::Hit));
                }
                Err(e) => {
                    self.console.write(
                        Level::Warn,
                        "gadget.compile",
                        format!("corrupt compile cache, recompiling: {e:#}"),
                        Vec::new(),
                        None,
                    );
                    crate::best_effort::remove_file(&cache_path);
                }
            }
        }

        // Cache miss: compile → serialize → drop heap copy →
        // deserialize from file.
        let heap_component = op
            .try_time("compile", || self.runtime.compile(&wasm_bytes))
            .context("compile WASM component")?;

        let cwasm_bytes = op.try_time("write", || -> anyhow::Result<usize> {
            let serialized = WasmRuntime::serialize_component(&heap_component)
                .context("serialize compiled component")?;

            // Explicitly free the heap-allocated compiled image
            // before deserializing the file-backed version.
            drop(heap_component);

            std::fs::create_dir_all(&self.cache_dir).context("create compile-cache directory")?;

            let tmp_path = cache_path.with_extension("cwasm.tmp");
            std::fs::write(&tmp_path, &serialized)
                .context("write serialized component to temp file")?;
            std::fs::rename(&tmp_path, &cache_path).context("rename temp file to cache entry")?;
            Ok(serialized.len())
        })?;
        op.field("cwasm_bytes", cwasm_bytes);

        let component = op
            .try_time("deserialize", || {
                self.runtime.deserialize_component(&cache_path)
            })
            .context("deserialize freshly written cache entry")?;

        prune_stale_entries(&self.cache_dir, &filename, &self.console);

        Ok((component, cache_path, Outcome::Miss))
    }
}

/// Where the component of an acquire came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Already in memory, nothing was done.
    Resident,
    /// Deserialized from the compile cache after a `release()`.
    ReAcquire,
    /// Deserialized from the compile cache.
    Hit,
    /// Compiled and written to the compile cache.
    Miss,
}

impl Outcome {
    fn label(self) -> &'static str {
        match self {
            Outcome::Resident => "resident",
            Outcome::ReAcquire => "re-acquire",
            Outcome::Hit => "cache-hit",
            Outcome::Miss => "cache-miss",
        }
    }
}

// =========================================================
// Free functions
// =========================================================

/// Compute the cache filename from WASM bytes and runtime config.
///
/// Format: `<blake3_of_wasm>.<engine_compat_hash>.cwasm`
fn cache_filename(runtime: &WasmRuntime, wasm_bytes: &[u8]) -> String {
    let wasm_hash = blake3::hash(wasm_bytes).to_hex();
    let engine_hash = runtime.precompile_compatibility_hex();
    format!("{wasm_hash}.{engine_hash}.cwasm")
}

/// Remove `.cwasm` files in `cache_dir` that don't match
/// `keep_filename`. Best-effort: errors on individual
/// removals are reported through the gadget's console handle but don't
/// fail the operation.
fn prune_stale_entries(cache_dir: &Path, keep_filename: &str, console: &Log) {
    let entries = match std::fs::read_dir(cache_dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str == keep_filename {
            continue;
        }
        if name_str.ends_with(".cwasm")
            && let Err(e) = std::fs::remove_file(entry.path())
        {
            console.write(
                Level::Warn,
                "gadget.compile",
                format!("failed to prune stale cache entry `{name_str}`: {e}"),
                vec![(
                    "entry".to_string(),
                    crate::console::Value::Text(name_str.to_string()),
                )],
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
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
        let mut second =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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
        let mut fresh =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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
        let (mut cached, collector) =
            collecting_component(test_runtime(), tmp.path().to_path_buf());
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
        let (mut cached, collector) =
            collecting_component(test_runtime(), tmp.path().to_path_buf());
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
        let (mut cached, collector) =
            collecting_component(test_runtime(), tmp.path().to_path_buf());
        cached.acquire().expect("first");
        cached.acquire().expect("second, resident");
        assert_eq!(written(&collector).len(), 1);
    }

    #[test]
    fn instantiate_writes_one_prepared_record_with_validate_and_instantiate_steps() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let (mut cached, collector) =
            collecting_component(test_runtime(), tmp.path().to_path_buf());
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

        let mut cached =
            CachedComponent::new(runtime, LogContext::test_context(), source, gadget_data);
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
}
