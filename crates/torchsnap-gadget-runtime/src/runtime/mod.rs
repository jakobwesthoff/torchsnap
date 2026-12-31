// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget Runtime
//
// Architecture:
//
//   WasmRuntime (one per app, stateless service)
//    ├── precompile(wasm_bytes) → the bytes of a .cwasm file
//    ├── deserialize_component(path) → Component
//    └── instantiate(gadget_id, &component, &Log)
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
pub(crate) mod call_clock;
pub mod clock;
mod compiler;
pub mod engine;
pub(crate) mod epoch;
pub mod exports;
pub(crate) mod guest_output;
pub mod host;
pub mod instance;
pub mod lane;
pub mod limits;
pub(crate) mod requests;
pub(crate) mod slow;
pub mod state;
mod wasi_bounds;
pub(crate) mod wiring;

#[cfg(test)]
mod bounds_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod request_tests;
#[cfg(test)]
mod session_request_tests;
#[cfg(test)]
mod stdout_tests;

pub use cached_component::CachedComponent;
pub use compiler::{Compiler, check_compiler};
pub use engine::WasmRuntime;
pub use host::blobs::BlobEntry;
pub use host::fs::FileReaderEntry;
pub use host::sql::BlobWriterEntry;
pub use host::sql::{SqlConfig, SqlHandleEntry, TransactionEntry};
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

/// A component that did not compile. `Display` names the step. The cause
/// is the source, with its whole chain for the log.
///
/// `reason` is the line Settings and the launcher notice show for the
/// broken gadget, and not the innermost cause of the chain: for a
/// component wasmtime refuses, the step and wasmtime's outer message.
#[derive(Debug, thiserror::Error)]
#[error("compile WASM component")]
pub(crate) struct CompileFailed {
    reason: String,
}

impl CompileFailed {
    /// `error` converted with this step as its context.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn wrap(error: wasmtime::Error) -> anyhow::Error {
        let step = Self {
            reason: format!("compile WASM component: {error}"),
        };
        into_anyhow(error).context(step)
    }

    /// A compile in the helper that failed with `error`, shown as
    /// `reason`.
    pub(crate) fn helper(
        error: impl std::error::Error + Send + Sync + 'static,
        reason: String,
    ) -> anyhow::Error {
        anyhow::Error::new(error).context(Self { reason })
    }

    /// The line the user sees, such as `compile WASM component: failed to
    /// parse WebAssembly module`.
    pub(crate) fn reason(&self) -> &str {
        &self.reason
    }
}

#[cfg(test)]
mod tests;
