// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Per-Gadget Store State
//
// `GadgetState` is the `T` in `Store<T>`. It holds the WASI
// context, foundational per-gadget state (gadget id, console
// handle, the operation of the running guest call), and the
// `ProvisionedCaps` bundle
// injected when the instance is built.
//
// Host imports access per-capability state through the single
// `caps()` accessor.
// =========================================================

use std::sync::Arc;

use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::caps::ProvisionedCaps;
use crate::console::{Log, OpId};

use super::epoch::CallBudget;
use super::limits::{GuestLimiter, GuestLimits};
use super::requests::{RequestAccess, RequestTable, Stamp};

pub struct GadgetState {
    pub(crate) gadget_id: String,
    pub(crate) wasi: WasiCtx,
    pub(crate) wasi_table: ResourceTable,
    /// Console handle whose records are about this gadget.
    pub(crate) console: Log,
    /// The host operation that is calling the guest right now. Every
    /// guest call holds the store mutex for its whole duration, so
    /// one slot is enough. The instance writes it after it took the
    /// lock and empties it before it releases it.
    pub(crate) current_op: Option<OpId>,
    /// Host-built capability bundle, injected at instance
    /// construction via `instantiate()`. All host imports
    /// access caps through this field.
    pub(crate) caps: Arc<ProvisionedCaps>,
    /// Gadget source for asset resolution. Set by the bridge in
    /// enable(), cleared in clear_caps(). Lives here (not on
    /// caps) because it's a WASM bridge concern, not a capability.
    pub(crate) gadget_source: Option<Arc<dyn crate::wasm::source::GadgetSource + Send + Sync>>,
    /// WASM resource table handle reps for open SQL connections.
    /// Tracked here (not on caps) because this is wasmtime
    /// resource lifecycle, not a capability concern. Drained
    /// during `clear_caps()`.
    pub(crate) sql_handle_reps: Vec<u32>,
    /// Charges the store's memory and table growth against its budget.
    pub(crate) limiter: GuestLimiter,
    /// How much of its time the running guest call has used.
    pub(crate) budget: CallBudget,
    /// The requests this instance started. Set by the bridge after the
    /// instance is built; without it every request is refused.
    pub(crate) requests: Option<Arc<RequestTable>>,
    /// What the running call may do with requests.
    pub(crate) request_access: RequestAccess,
    /// The stamp requests started in the running call inherit.
    pub(crate) call_stamp: Option<Stamp>,
}

impl GadgetState {
    /// Build a fresh `GadgetState` with the given caps.
    /// Called from `WasmRuntime::instantiate` and populated
    /// by the bridge at `enable()`.
    pub(crate) fn new(
        gadget_id: String,
        wasi: WasiCtx,
        console: Log,
        caps: Arc<ProvisionedCaps>,
        limits: &GuestLimits,
    ) -> Self {
        Self {
            gadget_id,
            wasi,
            wasi_table: ResourceTable::new(),
            console,
            current_op: None,
            caps,
            gadget_source: None,
            sql_handle_reps: Vec::new(),
            limiter: GuestLimiter::new(limits),
            budget: CallBudget::new(limits.tick),
            requests: None,
            request_access: RequestAccess::NONE,
            call_stamp: None,
        }
    }

    /// The timeout of a request or command the guest makes, lowered to what
    /// the running call has left of its ceiling. `requested` is the guest's
    /// own timeout, `default_ms` the one the host applies when there is none.
    /// A timeout that already fits stays as it is, so a guest that asked for
    /// nothing keeps the host's default. The result is at least 1 ms, so a
    /// call at its ceiling gets an answer from the host and not an error about
    /// a zero timeout.
    pub(crate) fn timeout_within_ceiling(
        &self,
        requested: Option<u32>,
        default_ms: u32,
    ) -> Option<u32> {
        let Some(left) = self.budget.remaining_ceiling(std::time::Instant::now()) else {
            return requested;
        };
        let left_ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
        if requested.unwrap_or(default_ms) > left_ms {
            Some(left_ms)
        } else {
            requested
        }
    }

    /// Access the provisioned capabilities. Always available —
    /// if the instance exists, caps exist.
    pub(crate) fn caps(&self) -> &Arc<ProvisionedCaps> {
        &self.caps
    }
}

// `WasiView` lets `wasmtime-wasi` locate the WasiCtx and
// ResourceTable inside our custom store data; `ctx()` hands
// back a `WasiCtxView` bundling both references together.
impl WasiView for GadgetState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.wasi_table,
        }
    }
}

#[cfg(test)]
impl GadgetState {
    /// Construct a test `GadgetState` with default caps.
    /// Tests override specific fields with struct update
    /// syntax (`..GadgetState::default_for_test()`).
    pub(crate) fn default_for_test() -> Self {
        use wasmtime_wasi::WasiCtxBuilder;

        let wasi = WasiCtxBuilder::new().build();
        let caps = Arc::new(ProvisionedCaps {
            opener: Some(Arc::new(crate::caps::OpenerCap::from_closures(
                crate::caps::OpenerPermissions {
                    schemes: Vec::new(),
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_| {
                    Err(crate::host::HostError::OpenUrl(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_| {
                    Err(crate::host::HostError::OpenPath(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_| {
                    Err(crate::host::HostError::RevealPath(
                        "opener not initialized".into(),
                    ))
                }),
            ))),
            http: Some(Arc::new(crate::caps::HttpCap::new(Vec::new()))),
            filesystem: None,
            command: None,
            clipboard: Some(Arc::new(crate::caps::ClipboardCap::new(Box::new(|_| {
                Err(crate::host::HostError::Clipboard(
                    "clipboard not initialized".into(),
                ))
            })))),
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(crate::caps::PathResolverCap::new(Arc::new(
                crate::paths::GadgetPaths {
                    platform: Arc::new(crate::paths::PlatformPaths {
                        home: std::path::PathBuf::from("/tmp/test-home"),
                        xdg_config: std::path::PathBuf::from("/tmp/test-xdg-config"),
                        xdg_data: std::path::PathBuf::from("/tmp/test-xdg-data"),
                    }),
                    gadget_data: std::path::PathBuf::from("/tmp/test-gadget-data"),
                    gadget_archive: std::path::PathBuf::from("/tmp/test-gadget-archive"),
                },
            )))),
        });
        GadgetState::new(
            "test-gadget".to_string(),
            wasi,
            crate::console::Collector::new(false).log(),
            caps,
            &GuestLimits::default(),
        )
    }
}

#[cfg(test)]
mod ceiling_tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// A state whose running call started now with a ceiling of 1 100 ms.
    fn state_in_a_call() -> GadgetState {
        let mut state = GadgetState::default_for_test();
        state.budget.start(
            Instant::now(),
            Duration::from_millis(100),
            Duration::from_secs(1),
        );
        state
    }

    #[test]
    fn a_timeout_beyond_the_ceiling_is_lowered_to_it() {
        let state = state_in_a_call();

        let lowered = state
            .timeout_within_ceiling(Some(u32::MAX), 30_000)
            .expect("lowered");

        assert!((1..=1_100).contains(&lowered), "{lowered}");
    }

    #[test]
    fn a_default_timeout_beyond_the_ceiling_is_lowered_too() {
        let state = state_in_a_call();

        let lowered = state.timeout_within_ceiling(None, 30_000).expect("lowered");

        assert!((1..=1_100).contains(&lowered), "{lowered}");
    }

    #[test]
    fn a_timeout_that_fits_stays_as_asked() {
        let state = state_in_a_call();

        assert_eq!(state.timeout_within_ceiling(Some(50), 30_000), Some(50));
        assert_eq!(state.timeout_within_ceiling(None, 50), None);
    }

    #[test]
    fn a_call_past_its_ceiling_still_gets_one_millisecond() {
        let mut state = GadgetState::default_for_test();
        state.budget.start(
            Instant::now() - Duration::from_secs(10),
            Duration::from_millis(100),
            Duration::from_secs(1),
        );

        assert_eq!(state.timeout_within_ceiling(Some(5_000), 30_000), Some(1));
    }

    #[test]
    fn outside_a_call_nothing_is_lowered() {
        let state = GadgetState::default_for_test();

        assert_eq!(
            state.timeout_within_ceiling(Some(u32::MAX), 30_000),
            Some(u32::MAX)
        );
    }
}
