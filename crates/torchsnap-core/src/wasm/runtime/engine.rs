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
// - `instantiate(gadget_id, component, &LogContext)`
//   → `WasmGadgetInstance`
//
// Logging plumbing is deliberately not stored on the runtime.
// Callers thread a `LogContext` into `instantiate` so
// `GadgetState` can route guest log items and the
// per-instance `Logger` can be built. Span creation around
// `acquire` and `instantiate` is the orchestrator's
// responsibility — see `CachedComponent`.
// =========================================================

use std::sync::Arc;

use anyhow::Context as _;

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{CallHook, Config, Engine, Store, Strategy, UpdateDeadline};
use wasmtime_wasi::WasiCtxBuilder;

use crate::wasm::bindings;
use crate::wasm::logging::channel::LogContext;

use super::CompileFailed;
use super::epoch::{CallTiming, EpochTicker, Verdict};
use super::exports::GadgetExports;
use super::instance::WasmGadgetInstance;
use super::into_anyhow;
use super::limits::{CallClass, GuestLimits};
use super::state::GadgetState;

/// Notes when the guest enters and leaves the host, so the call's budget
/// can leave the time spent there out of the guest's compute.
fn note_time_in_host(
    mut context: wasmtime::StoreContextMut<'_, GadgetState>,
    hook: CallHook,
) -> wasmtime::Result<()> {
    let now = std::time::Instant::now();
    match hook {
        CallHook::CallingHost => context.data_mut().budget.entering_host(now),
        CallHook::ReturningFromHost => context.data_mut().budget.returned_from_host(now),
        CallHook::CallingWasm | CallHook::ReturningFromWasm => {}
    }
    Ok(())
}

/// The call reached its epoch deadline: stop it when it used its time,
/// otherwise look again when the time it has left is up.
fn decide_at_deadline(
    mut context: wasmtime::StoreContextMut<'_, GadgetState>,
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
        // to ~110 MB with 7 gadgets loaded. See ADR 0043.
        config.strategy(Strategy::Winch);
        // The deadline that stops a guest that computes too long, which
        // needs the compiled code to check the epoch.
        config.epoch_interruption(true);

        let engine = Engine::new(&config)
            .map_err(into_anyhow)
            .context("create wasmtime engine")?;

        // The ticker holds the engine weakly, so it never keeps the engine
        // alive.
        let weak_engine = engine.weak();
        let ticker = EpochTicker::start(limits.tick, move || {
            weak_engine
                .upgrade()
                .map(|engine| engine.increment_epoch())
                .is_some()
        })
        .context("start the epoch ticker")?;
        let timing = Arc::new(CallTiming::new(ticker, limits.clone()));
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

    /// Instantiate a compiled component into a ready-to-call
    /// gadget instance.
    ///
    /// Builds a fresh Linker, WasiCtx, GadgetState, and Store
    /// against the provided `Component`. The linker is rebuilt
    /// on every call because it references `GadgetState`, but
    /// construction is just map inserts (no WASM compilation)
    /// and this method is not in a hot path.
    ///
    /// No span is started here — orchestrators create their
    /// own (`CachedComponent::instantiate` wraps this call in
    /// an `instantiate` child of the `init` span). Tests that
    /// hit this directly need no logging context other than
    /// what `LogContext::test_context()` provides.
    pub fn instantiate(
        &self,
        gadget_id: &str,
        component: &Component,
        log_ctx: &LogContext,
        caps: Arc<crate::caps::ProvisionedCaps>,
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
            gadget_id.to_string(),
            wasi,
            log_ctx.console.for_gadget(gadget_id),
            caps,
            &self.limits,
        );

        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.limiter);
        store.set_hostcall_fuel(self.limits.hostcall_fuel);
        // The time limit counts the guest's own compute: time in a host call
        // is noted when the guest enters and leaves one, and the deadline
        // looks again instead of trapping while the guest has time left.
        store.call_hook(note_time_in_host);
        store.epoch_deadline_callback(decide_at_deadline);

        // Instantiating runs guest code, which the deadline bounds too.
        let running = self.timing.begin(&mut store, CallClass::Long);

        // `Gadget::instantiate` would demand every export of the world, so
        // the exports are loaded one interface at a time below.
        let pre = linker
            .instantiate_pre(component)
            .map_err(into_anyhow)
            .context("instantiate WASM gadget")?;
        let instance = pre
            .instantiate(&mut store)
            .map_err(into_anyhow)
            .context("instantiate WASM gadget")?;
        let exports = GadgetExports::load(component, &pre, &mut store, &instance)?;

        let console = log_ctx.console.for_gadget(gadget_id);
        drop(running);
        Ok(WasmGadgetInstance::from_parts(
            store,
            exports,
            console,
            Arc::clone(&self.timing),
        ))
    }
}
