// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WasmRuntime — stateless compile/instantiate service
//
// Wraps the wasmtime `Engine` (one per process) and nothing
// else. Provides three operations:
//
// - `precompile(wasm, cwasm)` → a compiled component, streamed
//   into the cache file
// - `deserialize_component(path)` → `Component`
// - `instantiate(gadget_id, component, &Log)`
//   → `WasmGadgetInstance`
//
// The console handle is not stored on the runtime. Callers
// pass it to `instantiate` so `GadgetState` can write the
// gadget's records through it.
// =========================================================

use std::sync::Arc;
use torchsnap_gadget_manifest::GadgetId;

use anyhow::Context as _;

use torchsnap_helper_compile::{EngineHash, engine_config};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Engine, Store, UpdateDeadline};
use wasmtime_wasi::WasiCtxBuilder;

use crate::bindings;
use torchsnap_base::console::{Log, Operation};

#[cfg(any(test, feature = "test-support"))]
use super::CompileFailed;
use super::compiler::{CompileSlots, Compiler, compile_in_helper, compile_slots};
use super::epoch::{CallTiming, EpochTicker, Verdict};
use super::exports::GadgetExports;
use super::guest_output::GuestOutputs;
use super::instance::{CallBounds, HostWiring, SlowReport, WasmGadgetInstance, bound_hit};
use super::into_anyhow;
use super::limits::{CallClass, GuestLimits};
use super::slow::SlowWatch;
use super::state::GadgetState;
use super::state::GuestWiring;
use super::wiring::InstanceWiring;
use crate::published_catalog::PublishedCatalog;

/// The call reached its epoch deadline: stop it when it used its time,
/// otherwise look again when the time it has left is up.
fn decide_at_deadline(
    mut context: wasmtime::StoreHookState<'_, GadgetState>,
) -> wasmtime::Result<UpdateDeadline> {
    match context.data_mut().budget.verdict(std::time::Instant::now()) {
        Verdict::Stop => Err(wasmtime::Trap::Interrupt.into()),
        Verdict::Continue(ticks) => Ok(UpdateDeadline::Continue(ticks)),
    }
}

/// Shared WASM runtime providing compilation and
/// instantiation as a stateless service.
///
/// One instance per application. Does not store compiled
/// components — the caller (`CachedComponent` in production,
/// tests directly) owns the `Component` lifetime.
pub struct WasmRuntime {
    engine: Engine,
    limits: GuestLimits,
    timing: Arc<CallTiming>,
    compiler: Compiler,
    compile_slots: CompileSlots,
}

impl WasmRuntime {
    /// The underlying wasmtime `Engine`. Needed by callers
    /// that introspect compiled components (e.g. import
    /// validation).
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Create a new runtime with default configuration that compiles
    /// with `compiler`.
    ///
    /// Returns `Arc<Self>` so every `CachedComponent` can
    /// hold a cheap clone for on-demand compilation and
    /// instantiation.
    pub fn new(compiler: Compiler) -> anyhow::Result<Arc<Self>> {
        Self::with_limits(compiler, GuestLimits::default())
    }

    /// Create a runtime that holds every instance it builds, and every
    /// compile, to `limits`.
    pub(crate) fn with_limits(
        compiler: Compiler,
        limits: GuestLimits,
    ) -> anyhow::Result<Arc<Self>> {
        // The compile helper builds its engine from the same config, so
        // the two engines report one hash.
        let engine = Engine::new(&engine_config())
            .map_err(into_anyhow)
            .context("create wasmtime engine")?;

        // The ticker holds the engine weakly, so it never keeps the engine
        // alive. On each tick it also looks for calls that run past their
        // slow time, which needs no tick of its own: it ticks while any call
        // runs.
        let weak_engine = engine.weak();
        let watch = Arc::new(SlowWatch::default());
        let ticker_watch = Arc::clone(&watch);
        let ticker = EpochTicker::start(limits.tick, move || {
            let alive = weak_engine
                .upgrade()
                .map(|engine| engine.increment_epoch())
                .is_some();
            ticker_watch.look(std::time::Instant::now());
            alive
        })
        .context("start the epoch ticker")?;
        let timing = Arc::new(CallTiming::new(ticker, limits.clone(), watch));
        Ok(Arc::new(Self {
            engine,
            limits,
            timing,
            compiler,
            compile_slots: CompileSlots::new(compile_slots()),
        }))
    }

    /// Deserialize a compiled component from a cache file.
    ///
    /// The file must contain bytes previously produced by
    /// [`Self::precompile`] for the same `Engine`
    /// configuration. This is the path `CachedComponent` loads
    /// every component through.
    ///
    /// # Safety
    ///
    /// `Component::deserialize_file` is `unsafe` because it
    /// trusts the serialized byte stream. The caller must
    /// ensure the file was written by us from
    /// [`Self::precompile`] for an equivalent engine.
    pub fn deserialize_component(&self, path: &std::path::Path) -> anyhow::Result<Component> {
        // SAFETY: the callers pass a file of the compile cache, which the
        // app writes from `precompile`'s output for this engine config.
        // The bytes are not checked: whoever else can write there already
        // runs code as the user (ADR 184).
        unsafe { Component::deserialize_file(&self.engine, path) }
            .map_err(into_anyhow)
            .context("deserialize compiled component")
    }

    /// The engine's precompile compatibility, which names the cache files
    /// and which the compile helper must report.
    pub fn engine_hash(&self) -> EngineHash {
        torchsnap_helper_compile::engine_hash(&self.engine)
    }

    /// Compile the `length` bytes of WASM that `wasm` yields into a
    /// compiled component, written into `cwasm` as it arrives.
    /// `deserialize_component` maps it once it is in a file,
    /// so the compiled code is never loaded from the heap, and the app
    /// holds neither the WASM nor the compiled bytes. The steps go into
    /// `op`.
    pub(crate) fn precompile(
        &self,
        wasm: &mut dyn std::io::Read,
        length: u64,
        cwasm: &mut dyn std::io::Write,
        op: &Operation,
    ) -> anyhow::Result<()> {
        match &self.compiler {
            Compiler::Helper(program) => {
                let _slot = self.compile_slots.take();
                compile_in_helper(
                    program.as_ref(),
                    &self.engine_hash(),
                    wasm,
                    length,
                    cwasm,
                    self.limits.compile,
                    op,
                )
            }
            #[cfg(any(test, feature = "test-support"))]
            Compiler::InProcess => {
                op.try_time("compile", || self.precompile_here(wasm, length, cwasm))
            }
        }
    }

    /// [`Self::precompile`] in this process, which holds both the WASM and
    /// the compiled bytes. Only tests compile here.
    #[cfg(any(test, feature = "test-support"))]
    fn precompile_here(
        &self,
        wasm: &mut dyn std::io::Read,
        length: u64,
        cwasm: &mut dyn std::io::Write,
    ) -> anyhow::Result<()> {
        use std::io::Read as _;

        let mut bytes = Vec::new();
        wasm.take(length)
            .read_to_end(&mut bytes)
            .context("read the WASM component")?;
        let compiled = self
            .engine
            .precompile_component(&bytes)
            .map_err(CompileFailed::wrap)?;
        cwasm
            .write_all(&compiled)
            .context("write the compiled component")
    }

    /// Compile WASM bytes into a heap-allocated `Component`, for tests
    /// that instantiate a fixture without a cache file.
    #[cfg(test)]
    pub(crate) fn compile(&self, wasm_bytes: &[u8]) -> anyhow::Result<Component> {
        Component::new(&self.engine, wasm_bytes).map_err(CompileFailed::wrap)
    }

    /// A test fixture compiled for this engine, through one compiled file
    /// that every test process of the build shares. nextest runs each test
    /// in a process of its own, and compiling a fixture costs up to a
    /// second; reading the file back costs a few milliseconds.
    ///
    /// The directory and the file's name are those a `CachedComponent` over
    /// [`compile_cache::dir_for`](torchsnap_test_support::compile_cache::dir_for)
    /// uses, so a fixture that a bridge compiled is not compiled again. The
    /// file is renamed into place, so a process that dies while it writes
    /// leaves no half file under the name.
    #[cfg(test)]
    pub(crate) fn compile_shared(&self, wasm_bytes: &[u8]) -> Component {
        let filename = super::cached_component::cache_filename(self, &blake3::hash(wasm_bytes));
        let dir = torchsnap_test_support::compile_cache::dir_for(wasm_bytes, |dir| {
            if dir.join(&filename).exists() {
                return;
            }
            let bytes = self
                .engine
                .precompile_component(wasm_bytes)
                .expect("the fixture compiles");
            let partial = dir.join(format!("{filename}.tmp"));
            std::fs::write(&partial, bytes).expect("the compiled fixture is written");
            std::fs::rename(&partial, dir.join(&filename))
                .expect("the compiled fixture takes its name");
        });
        self.deserialize_component(&dir.join(&filename))
            .expect("a compiled fixture of this engine reads back")
    }

    /// Instantiate a compiled component into a ready-to-call
    /// gadget instance.
    ///
    /// Builds a fresh Linker, WasiCtx, GadgetState, and Store
    /// against the provided `Component`. The linker is rebuilt
    /// on every call because it references `GadgetState`, but
    /// construction is just map inserts (no WASM compilation)
    /// and this method is not in a hot path.
    ///
    /// Timing the call is the orchestrator's job
    /// (`CachedComponent::instantiate` wraps it in an
    /// operation). Tests that call this directly pass the
    /// handle of a collector that is off.
    pub(crate) fn instantiate(
        &self,
        gadget_id: &GadgetId,
        component: &Component,
        log: &Log,
        wiring: InstanceWiring,
    ) -> anyhow::Result<WasmGadgetInstance> {
        let mut linker = Linker::<GadgetState>::new(&self.engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
            .map_err(into_anyhow)
            .context("link WASI imports")?;
        super::wasi_bounds::bound_blocking_waits(&mut linker)
            .map_err(into_anyhow)
            .context("bound the blocking WASI waits")?;
        bindings::Gadget::add_to_linker::<GadgetState, HasSelf<GadgetState>>(
            &mut linker,
            |state| state,
        )
        .map_err(into_anyhow)
        .context("link gadget imports")?;

        // Minimal sandbox: no filesystem, no network, no env vars. The
        // gadget's prints go to its console, not to the host's terminal.
        let console = log.for_gadget(gadget_id.as_str());
        let output = GuestOutputs::new(&console);
        let wasi = WasiCtxBuilder::new()
            .stdout(output.stdout.clone())
            .stderr(output.stderr.clone())
            .build();

        let published = Arc::new(PublishedCatalog::new(console.clone(), wiring.catalog_sink));
        let host_wiring = HostWiring {
            slow_report: SlowReport::new(console.clone(), Some(wiring.notes)),
            on_idle: wiring.on_idle,
            probe: wiring.probe,
        };
        let state = GadgetState::new(
            gadget_id.clone(),
            wasi,
            console,
            output,
            &self.limits,
            GuestWiring {
                caps: wiring.caps,
                source: Some(wiring.source),
                database: wiring.database.map(Arc::new),
                requests: wiring.requests,
                notify: wiring.notify,
                published,
            },
        );

        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.limiter);
        store.set_hostcall_fuel(self.limits.hostcall_fuel);
        // The deadline callback looks at the call's budget and traps
        // only once the call has used its wall time, or when the call was
        // aborted.
        store.epoch_deadline_callback(decide_at_deadline);
        // Every guest call, instantiation included, runs synchronously on the
        // caller's thread, so a gadget needs no fiber. An async entry into the
        // store fails at once instead of allocating fiber stacks.
        store.set_max_fibers(0);

        // Instantiating runs guest code, which the deadline bounds too. No
        // instance exists yet to put a note on the card, so a slow start is
        // reported in the console only.
        let console = log.for_gadget(gadget_id.as_str());
        let mut running = self
            .timing
            .begin_instantiation(&mut store, Arc::new(SlowReport::new(console.clone(), None)));

        // `Gadget::instantiate` would demand every export of the world, so
        // the exports are loaded one interface at a time below.
        let pre = linker
            .instantiate_pre(component)
            .map_err(into_anyhow)
            .context("instantiate WASM gadget")?;
        let bounds = CallBounds {
            time_limit: self.limits.limit(CallClass::Long),
            memory_bytes: self.limits.memory_bytes,
        };
        let instance = pre
            .instantiate(&mut store)
            .map_err(|error| {
                if super::instance::was_stopped(&error) {
                    running.stopped();
                }
                let bound = bound_hit(store.data(), &bounds, &error);
                let error = into_anyhow(error);
                match bound {
                    Some(bound) => error.context(bound),
                    None => error,
                }
            })
            .context("instantiate WASM gadget")?;
        let exports = GadgetExports::load(component, &pre, &mut store, &instance)?;

        drop(running);
        Ok(WasmGadgetInstance::from_parts(
            store,
            exports,
            console,
            Arc::clone(&self.timing),
            host_wiring,
        ))
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
