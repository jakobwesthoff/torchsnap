// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WasmRuntime — stateless compile/instantiate service
//
// Wraps the wasmtime `Engine` (one per process) and nothing
// else. Provides three operations:
//
// - `compile(wasm_bytes)` → `Component`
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

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Strategy, UpdateDeadline};
use wasmtime_wasi::WasiCtxBuilder;

use crate::bindings;
use torchsnap_console::Log;

use super::CompileFailed;
use super::epoch::{CallTiming, EpochTicker, Verdict};
use super::exports::GadgetExports;
use super::instance::{CallBounds, SlowReport, WasmGadgetInstance, bound_hit};
use super::into_anyhow;
use super::limits::{CallClass, GuestLimits};
use super::slow::SlowWatch;
use super::state::GadgetState;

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
}

impl WasmRuntime {
    /// The underlying wasmtime `Engine`. Needed by callers
    /// that introspect compiled components (e.g. import
    /// validation).
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Create a new runtime with default configuration.
    ///
    /// Returns `Arc<Self>` so every `CachedComponent` can
    /// hold a cheap clone for on-demand compilation and
    /// instantiation.
    pub fn new() -> anyhow::Result<Arc<Self>> {
        Self::with_limits(GuestLimits::default())
    }

    /// Create a runtime that holds every instance it builds to `limits`.
    pub(crate) fn with_limits(limits: GuestLimits) -> anyhow::Result<Arc<Self>> {
        let mut config = Config::new();
        config.wasm_component_model(true);
        // Winch is a single-pass compiler that produces ~60% less
        // compiled code than Cranelift, cutting idle RSS from ~242 MB
        // to ~110 MB with 7 gadgets loaded. See ADR 0017.
        config.strategy(Strategy::Winch);
        // Gadget code may use the wide-arithmetic proposal's 128-bit integer
        // instructions, as the 0.16.0 release promised; Winch leaves the
        // proposal off unless the engine asks for it.
        config.wasm_wide_arithmetic(true);
        // The deadline that stops a guest that computes too long, which
        // needs the compiled code to check the epoch.
        config.epoch_interruption(true);

        let engine = Engine::new(&config)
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
        }))
    }

    /// Deserialize a compiled component from a cache file.
    ///
    /// The file must contain bytes previously produced by
    /// `Component::serialize()` for the same `Engine`
    /// configuration. This is the cache-hit path used by
    /// `CachedComponent`.
    ///
    /// # Safety
    ///
    /// `Component::deserialize_file` is `unsafe` because it
    /// trusts the serialized byte stream. The caller must
    /// ensure the file was written by us from
    /// `Component::serialize()` for an equivalent engine.
    pub fn deserialize_component(&self, path: &std::path::Path) -> anyhow::Result<Component> {
        // SAFETY: caller guarantees the file was written by
        // `Component::serialize()` for this engine config.
        unsafe { Component::deserialize_file(&self.engine, path) }
            .map_err(into_anyhow)
            .context("deserialize compiled component")
    }

    /// Serialize a compiled component to bytes suitable for
    /// `deserialize_file`. Wraps the wasmtime API to keep
    /// all wasmtime interactions behind `WasmRuntime`.
    pub fn serialize_component(component: &Component) -> anyhow::Result<Vec<u8>> {
        component
            .serialize()
            .map_err(into_anyhow)
            .context("serialize compiled component")
    }

    /// Compute a hex string representing the engine's
    /// precompile compatibility configuration. Two engines
    /// produce compatible serialized components iff their
    /// compatibility hashes match.
    pub fn precompile_compatibility_hex(&self) -> String {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        self.engine
            .precompile_compatibility_hash()
            .hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    /// Compile WASM bytes into a wasmtime `Component`.
    ///
    /// The returned `Component` is heap-allocated. Callers
    /// that want file-backed (mmap'd) components should use
    /// `CachedComponent`, which calls this method on cache
    /// miss, serializes the result to disk, and deserializes
    /// back as a file-backed component.
    pub fn compile(&self, wasm_bytes: &[u8]) -> anyhow::Result<Component> {
        Component::new(&self.engine, wasm_bytes).map_err(CompileFailed::wrap)
    }

    /// A test fixture compiled for this engine, through one compiled file
    /// that every test process of the build shares. nextest runs each test
    /// in a process of its own, and compiling a fixture costs up to a
    /// quarter of a second; reading the file back costs a few
    /// milliseconds.
    ///
    /// The file is keyed by the fixture's bytes and the engine's
    /// compatibility, and written under a temporary name and renamed, so a
    /// process that reads it while another writes sees the whole file or
    /// none.
    #[cfg(test)]
    pub(crate) fn compile_shared(&self, wasm_bytes: &[u8]) -> Component {
        let compatibility = self.precompile_compatibility_hex();
        let key = [wasm_bytes, compatibility.as_bytes()].concat();
        let dir = torchsnap_test_support::compile_cache::dir_for(&key, |dir| {
            if dir.join("fixture.cwasm").exists() {
                return;
            }
            let component = self.compile(wasm_bytes).expect("the fixture compiles");
            let bytes = Self::serialize_component(&component).expect("the fixture serializes");
            let partial = dir.join(format!("fixture.cwasm.{}", std::process::id()));
            std::fs::write(&partial, bytes).expect("the compiled fixture is written");
            std::fs::rename(&partial, dir.join("fixture.cwasm"))
                .expect("the compiled fixture takes its name");
        });
        self.deserialize_component(&dir.join("fixture.cwasm"))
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
    pub fn instantiate(
        &self,
        gadget_id: &GadgetId,
        component: &Component,
        log: &Log,
        caps: Arc<torchsnap_caps::ProvisionedCaps>,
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

        // Minimal sandbox: no filesystem, no network, no env vars.
        // Stdout/stderr inherited so a gadget's own prints reach the host terminal.
        // TODO(redirect-gadget-stdout): see 01KQMDF6RGAVHAR6M4MM8VHXEB-route-gadget-stdout-and-stderr-to-the-host-logging-pipeline.md
        let wasi = WasiCtxBuilder::new()
            .inherit_stdout()
            .inherit_stderr()
            .build();

        let state = GadgetState::new(
            gadget_id.clone(),
            wasi,
            log.for_gadget(gadget_id.as_str()),
            caps,
            &self.limits,
        );

        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.limiter);
        store.set_hostcall_fuel(self.limits.hostcall_fuel);
        // The time limit counts the guest's own compute: an import that
        // waits credits the wait to the call's budget, and the deadline
        // looks again instead of trapping while the guest has time left.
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
            .begin_instantiation(&mut store, Arc::new(SlowReport::new(console.clone())));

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
        ))
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
