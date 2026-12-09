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
use torchsnap_gadget_manifest::GadgetId;

use anyhow::Context;
use wasmtime::component::Component;

use super::WasmGadgetInstance;
use super::engine::WasmRuntime;
use torchsnap_base::console::{Level, Log, Operation};
use torchsnap_gadget_services::gadget_source::source::GadgetSource;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage;

/// Where the compiled files of a gadget live: `compile-cache` in the
/// gadget's home.
pub fn compile_cache_dir(gadget_home: &Path) -> PathBuf {
    gadget_home.join("compile-cache")
}

/// Disk-backed compiled component with lazy acquire/release.
///
/// Owned by `WasmGadgetBridge`, one per gadget. Construction
/// is cheap (no I/O). The compile-or-deserialize step happens
/// on the first `acquire()` call.
pub struct CachedComponent {
    runtime: Arc<WasmRuntime>,
    log: Log,
    source: Arc<dyn GadgetSource + Send + Sync>,
    /// Cached at construction so the manifest is not re-walked
    /// on every call.
    gadget_id: GadgetId,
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
    /// Create a new cached component that keeps its compiled files in
    /// `cache_dir`. No disk I/O, no compilation.
    ///
    /// The directory holds the compiled file of one WASM content: every
    /// acquire removes the other `.cwasm` files in it (see
    /// `prune_stale_entries`). The app uses [`compile_cache_dir`].
    pub fn new(
        runtime: Arc<WasmRuntime>,
        log: Log,
        source: Arc<dyn GadgetSource + Send + Sync>,
        cache_dir: PathBuf,
    ) -> Self {
        let gadget_id = source.manifest().gadget.id.clone();
        let console = log.for_gadget(gadget_id.as_str());
        Self {
            runtime,
            log,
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
            Ok(Origin::Resident) => op.discard(),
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
        caps: std::sync::Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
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
        caps: std::sync::Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
        op: &Operation,
    ) -> anyhow::Result<WasmGadgetInstance> {
        self.acquire_or_explain(op)?;
        let component = self.component.as_ref().expect("acquire just populated");

        op.try_time("validate", || {
            crate::interface_gate::validate(
                component,
                self.runtime.engine(),
                &caps,
                &self.gadget_id,
            )
        })?;

        op.try_time("instantiate", || {
            self.runtime
                .instantiate(&self.gadget_id, component, &self.log, caps)
        })
    }

    // =========================================================
    // Internal acquire flow
    // =========================================================

    /// `acquire_inner` with a failure turned into the one line the
    /// user sees: Settings and the launcher notice show a
    /// `GadgetMessage` as it is, and the chain below it stays in the
    /// console record.
    fn acquire_or_explain(&mut self, op: &Operation) -> anyhow::Result<Origin> {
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
    fn acquire_inner(&mut self, op: &Operation) -> anyhow::Result<Origin> {
        if self.component.is_some() {
            return Ok(Origin::Resident);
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
                (component, Origin::ReAcquire)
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
    fn first_acquire(&self, op: &Operation) -> anyhow::Result<(Component, PathBuf, Origin)> {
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
                    return Ok((component, cache_path, Origin::Hit));
                }
                Err(e) => {
                    self.console.write(
                        Level::Warn,
                        "gadget.compile",
                        format!("corrupt compile cache, recompiling: {e:#}"),
                        Vec::new(),
                        None,
                    );
                    torchsnap_base::best_effort::remove_file(&cache_path);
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

            // Writers of one directory may be other test or app processes,
            // so each writes a file of its own. The name never ends in
            // `.cwasm`: the prune of a concurrent acquire removes those.
            let mut staging = tempfile::Builder::new()
                .prefix(&format!("{filename}."))
                .suffix(".tmp")
                .tempfile_in(&self.cache_dir)
                .context("create a temp file in the compile-cache directory")?;
            std::io::Write::write_all(&mut staging, &serialized)
                .context("write serialized component to temp file")?;
            staging
                .persist(&cache_path)
                .map_err(|error| error.error)
                .context("rename temp file to cache entry")?;
            Ok(serialized.len())
        })?;
        op.field("cwasm_bytes", cwasm_bytes);

        let component = op
            .try_time("deserialize", || {
                self.runtime.deserialize_component(&cache_path)
            })
            .context("deserialize freshly written cache entry")?;

        prune_stale_entries(&self.cache_dir, &filename, &self.console);

        Ok((component, cache_path, Origin::Miss))
    }
}

/// Where the component of an acquire came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Already in memory, nothing was done.
    Resident,
    /// Deserialized from the compile cache after a `release()`.
    ReAcquire,
    /// Deserialized from the compile cache.
    Hit,
    /// Compiled and written to the compile cache.
    Miss,
}

impl Origin {
    fn label(self) -> &'static str {
        match self {
            Origin::Resident => "resident",
            Origin::ReAcquire => "re-acquire",
            Origin::Hit => "cache-hit",
            Origin::Miss => "cache-miss",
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

/// How long a temporary file is left alone. A write of a compiled
/// component takes a fraction of a second, so a temporary file older than
/// this was left by a process that died while writing.
const TEMPORARY_FILE_GRACE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Remove `.cwasm` files in `cache_dir` that don't match
/// `keep_filename`, and the `.tmp` files that are older than
/// [`TEMPORARY_FILE_GRACE`]. A younger `.tmp` file may be the write of
/// another process. Best-effort: errors on individual removals are
/// reported through the gadget's console handle but don't fail the
/// operation.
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
        let stale = if name_str.ends_with(".cwasm") {
            true
        } else if name_str.ends_with(".tmp") {
            is_older_than_grace(&entry)
        } else {
            false
        };
        if stale && let Err(e) = std::fs::remove_file(entry.path()) {
            console.write(
                Level::Warn,
                "gadget.compile",
                format!("failed to prune stale cache entry `{name_str}`: {e}"),
                vec![(
                    "entry".to_string(),
                    torchsnap_base::console::Value::Text(name_str.to_string()),
                )],
                None,
            );
        }
    }
}

/// Whether `entry` is a file whose last write is longer ago than
/// [`TEMPORARY_FILE_GRACE`]. An entry that cannot be looked at counts as
/// young: it stays.
fn is_older_than_grace(entry: &std::fs::DirEntry) -> bool {
    let Ok(metadata) = entry.metadata() else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    metadata.is_file()
        && modified
            .elapsed()
            .is_ok_and(|age| age > TEMPORARY_FILE_GRACE)
}

#[cfg(test)]
#[path = "cached_component_tests.rs"]
mod tests;
