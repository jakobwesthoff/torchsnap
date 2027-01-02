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
// An `acquire()` of a component that is not in memory streams
// the gadget source's WASM bytes through a hash into the name of
// its `.cwasm` file. It maps that file (cache hit), or streams the
// bytes to the compiler and its output into the file and maps it
// then (cache miss), so the compiled code always lives in a
// file-backed (mmap'd) component and the app never holds the
// WASM or the compiled bytes. `release()` drops the in-memory
// component and keeps the file, so the next `acquire()` is a
// cache hit unless the file went away or the WASM changed.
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
use super::wiring::InstanceWiring;
use torchsnap_base::console::{Level, Log, Operation};
use torchsnap_gadget_services::gadget_source::source::GadgetSource;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage;

/// Disk-backed compiled component with lazy acquire/release.
///
/// Owned by `WasmGadgetBridge`, one per gadget. Construction
/// is cheap (no I/O). The compile-or-deserialize step happens
/// on the first `acquire()` call.
pub struct CachedComponent {
    runtime: Arc<WasmRuntime>,
    source: Arc<dyn GadgetSource + Send + Sync>,
    /// Cached at construction so the manifest is not re-walked
    /// on every call.
    gadget_id: GadgetId,
    /// Console handle whose records are about this gadget. All
    /// host-written records for this component
    /// flow through this handle.
    console: Log,
    cache_dir: PathBuf,
    component: Option<Component>,
}

impl CachedComponent {
    /// Create a new cached component that keeps its compiled files in
    /// `cache_dir`. No disk I/O, no compilation.
    ///
    /// The directory holds the compiled file of one WASM content: every
    /// acquire removes the other `.cwasm` files in it (see
    /// `prune_stale_entries`). The app uses
    /// [`torchsnap_base::app_dirs::compile_cache_dir`].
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
            source,
            gadget_id,
            console,
            cache_dir,
            component: None,
        }
    }

    /// Ensure the compiled component is loaded into memory
    /// and return a reference to it.
    ///
    /// With the component in memory, returns it at once. Otherwise
    /// hashes the WASM bytes of the gadget source, maps their cache
    /// file or compiles them into it on a miss, and keeps the
    /// file-backed component; after a `release()` too, so a cache file
    /// that vanished or a rebuilt WASM is a miss like any other.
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
            Ok(origin) => op.finish(origin.done()),
            Err(error) => {
                op.fail("Could not compile the gadget", &error);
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
    pub(crate) fn instantiate(
        &mut self,
        wiring: InstanceWiring,
    ) -> anyhow::Result<WasmGadgetInstance> {
        let op = self.console.op("gadget.compile");
        match self.instantiate_inner(wiring, &op) {
            Ok((instance, origin)) => {
                op.finish(origin.done());
                Ok(instance)
            }
            Err(error) => {
                op.fail("Could not prepare the gadget", &error);
                Err(error)
            }
        }
    }

    fn instantiate_inner(
        &mut self,
        wiring: InstanceWiring,
        op: &Operation,
    ) -> anyhow::Result<(WasmGadgetInstance, Origin)> {
        let origin = self.acquire_or_explain(op)?;
        let component = self.component.as_ref().expect("acquire just populated");

        op.try_time("validate", || {
            crate::interface_gate::validate(
                component,
                self.runtime.engine(),
                &wiring.caps,
                &self.gadget_id,
            )
        })?;

        let instance = op.try_time("instantiate", || {
            self.runtime
                .instantiate(&self.gadget_id, component, &self.console, wiring)
        })?;
        Ok((instance, origin))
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
                Some(failed) => failed.reason().to_owned(),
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

        let (component, outcome) = self.load(op)?;
        self.component = Some(component);
        op.field("cache", outcome.label());
        Ok(outcome)
    }

    /// Resolve the cache path from WASM content + engine
    /// hashes, check disk for a hit, compile on miss.
    /// Returns the loaded component and where it came from.
    fn load(&self, op: &Operation) -> anyhow::Result<(Component, Origin)> {
        let (wasm_hash, wasm_bytes) = op
            .try_time("read", || hash_wasm(self.source.as_ref()))
            .context("read WASM bytes from gadget source")?;
        op.field("wasm_bytes", wasm_bytes);

        let filename = cache_filename(&self.runtime, &wasm_hash);
        let cache_path = self.cache_dir.join(&filename);

        // Try cache hit first.
        if cache_path.exists() {
            match op.time("deserialize", || {
                self.runtime.deserialize_component(&cache_path)
            }) {
                Ok(component) => {
                    prune_stale_entries(&self.cache_dir, &filename, &self.console);
                    return Ok((component, Origin::Hit));
                }
                Err(e) => {
                    self.console.write(
                        Level::Warn,
                        "gadget.compile",
                        format!("Could not read the compile cache entry, so the gadget is compiled again: {e:#}"),
                        vec![(
                            "reason".to_string(),
                            torchsnap_base::console::Value::Text(format!("{e:#}")),
                        )],
                        None,
                    );
                    torchsnap_base::best_effort::remove_file(&cache_path);
                }
            }
        }

        // Cache miss: the compiled bytes go straight into a temporary
        // file, which takes the cache name once it is whole and is mapped
        // then, so the compiled code is never loaded from the heap.
        //
        // Writers of one directory may be other test or app processes, so
        // each writes a file of its own. The name never ends in `.cwasm`:
        // the prune of a concurrent acquire removes those. A failed compile
        // drops the file.
        std::fs::create_dir_all(&self.cache_dir).context("create compile-cache directory")?;
        let mut staging = tempfile::Builder::new()
            .prefix(&format!("{filename}."))
            .suffix(".tmp")
            .tempfile_in(&self.cache_dir)
            .context("create a temp file in the compile-cache directory")?;
        // The source is read a second time, as the hash took the first.
        self.source
            .read_wasm_with(&mut |wasm, length| {
                self.runtime
                    .precompile(wasm, length, staging.as_file_mut(), op)
            })
            .context("compile WASM component")?;

        let cwasm_bytes = op.try_time("write", || -> anyhow::Result<u64> {
            let length = staging
                .as_file()
                .metadata()
                .context("read the length of the compiled component")?
                .len();
            staging
                .persist(&cache_path)
                .map_err(|error| error.error)
                .context("rename temp file to cache entry")?;
            Ok(length)
        })?;
        op.field("cwasm_bytes", cwasm_bytes);

        let component = op
            .try_time("deserialize", || {
                self.runtime.deserialize_component(&cache_path)
            })
            .context("deserialize freshly written cache entry")?;

        prune_stale_entries(&self.cache_dir, &filename, &self.console);

        Ok((component, Origin::Miss))
    }
}

/// Where the component of an acquire came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Already in memory, nothing was done.
    Resident,
    /// Deserialized from the compile cache.
    Hit,
    /// Compiled and written to the compile cache.
    Miss,
}

impl Origin {
    /// What an acquire that ended well did.
    fn done(self) -> &'static str {
        match self {
            Origin::Resident => "Instantiated the gadget",
            Origin::Hit => "Loaded the compiled gadget from the cache",
            Origin::Miss => "Compiled the gadget",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Origin::Resident => "resident",
            Origin::Hit => "cache-hit",
            Origin::Miss => "cache-miss",
        }
    }
}

// =========================================================
// Free functions
// =========================================================

/// The BLAKE3 hash of the source's WASM component and the bytes it took,
/// read as a stream. A stream shorter than the length the source states
/// fails the compile, which counts.
fn hash_wasm(source: &dyn GadgetSource) -> anyhow::Result<(blake3::Hash, u64)> {
    let mut hasher = blake3::Hasher::new();
    let mut hashed = 0;
    source.read_wasm_with(&mut |wasm, length| {
        hashed = std::io::copy(&mut std::io::Read::take(wasm, length), &mut hasher)
            .context("read the WASM component")?;
        Ok(())
    })?;
    Ok((hasher.finalize(), hashed))
}

/// Compute the cache filename from the WASM hash and runtime config.
///
/// Format: `<blake3_of_wasm>.<engine_compat_hash>.cwasm`
pub(super) fn cache_filename(runtime: &WasmRuntime, wasm_hash: &blake3::Hash) -> String {
    let wasm_hash = wasm_hash.to_hex();
    let engine_hash = runtime.engine_hash().0;
    format!("{wasm_hash}.{engine_hash}.cwasm")
}

/// How long a temporary file is left alone. A compile writes into its
/// temporary file for at most the compile limit, two minutes by default,
/// so a temporary file older than this was left by a process that died
/// while writing.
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
                format!("Could not remove the outdated compile cache entry `{name_str}`: {e}"),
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
