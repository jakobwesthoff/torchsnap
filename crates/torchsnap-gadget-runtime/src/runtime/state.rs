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
use torchsnap_gadget_manifest::GadgetId;

use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::published_catalog::PublishedCatalog;
use torchsnap_base::console::{Log, OpId};
use torchsnap_gadget_services::caps::ProvisionedCaps;
use torchsnap_gadget_services::host_api::views::SessionId;

use super::epoch::CallBudget;
use super::guest_output::GuestOutputs;
use super::limits::{GuestLimiter, GuestLimits};
use super::requests::{RequestAccess, RequestOwner, RequestTable, Stamp};

pub struct GadgetState {
    pub(crate) gadget_id: GadgetId,
    pub(crate) wasi: WasiCtx,
    pub(crate) wasi_table: ResourceTable,
    /// Console handle whose records are about this gadget.
    pub(crate) console: Log,
    /// The sinks the gadget's stdout and stderr write to. The instance
    /// tells them when a guest call starts and ends.
    pub(crate) output: GuestOutputs,
    /// The host operation that is calling the guest right now. Every
    /// guest call holds the store mutex for its whole duration, so
    /// one slot is enough. The instance writes it after it took the
    /// lock and empties it before it releases it.
    pub(crate) current_op: Option<OpId>,
    /// Host-built capability bundle, injected at instance
    /// construction via `instantiate()`. All host imports
    /// access caps through this field.
    pub(crate) caps: Arc<ProvisionedCaps>,
    /// Gadget source for asset resolution, cleared in clear_caps(). Lives
    /// here (not on caps) because it's a WASM bridge concern, not a capability.
    pub(crate) gadget_source: Option<
        Arc<dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync>,
    >,
    /// This instance's connection to the gadget's database, opened from
    /// the SQL cap by the bridge before it builds the instance and closed
    /// in `clear_caps()`. Each instance has its own, so a transaction one
    /// instance left open never reaches the next.
    pub(crate) sql_storage: Option<Arc<torchsnap_storage::GuestDatabase>>,
    /// WASM resource table handle reps for open SQL connections.
    /// Tracked here (not on caps) because this is wasmtime
    /// resource lifecycle, not a capability concern. Drained
    /// during `clear_caps()`.
    pub(crate) sql_handle_reps: Vec<u32>,
    /// The reps of the file readers the guest holds open, drained with the
    /// SQL handles when the instance ends.
    pub(crate) file_reader_reps: Vec<u32>,
    /// The reps of the blobs the guest holds, drained when the instance
    /// ends.
    pub(crate) blob_reps: Vec<u32>,
    /// The host memory that the handed-over blobs of `blob_reps` keep alive.
    pub(crate) held_blob_bytes: u64,
    /// The reps of the transactions the guest holds, drained before the
    /// connection is closed.
    pub(crate) transaction_reps: Vec<u32>,
    /// The blob the gadget is writing, at most one at a time.
    pub(crate) blob_writer: Option<super::host::sql::OpenBlobWriter>,
    /// Charges the store's memory and table growth against its budget.
    pub(crate) limiter: GuestLimiter,
    /// How much of its time the running guest call has used.
    pub(crate) budget: CallBudget,
    /// The requests this instance started.
    pub(crate) requests: Arc<RequestTable>,
    /// What the running call may do with requests.
    pub(crate) request_access: RequestAccess,
    /// The export the running call entered by.
    pub(crate) current_export: Option<super::limits::GuestExport>,
    /// Who the requests the running call starts belong to: the gadget scope,
    /// or the session the call is made for. `None` outside a call that may
    /// start one.
    pub(crate) current_owner: Option<RequestOwner>,
    /// The stamp of the user interaction the running call answers. The
    /// requests it starts inherit it, and an open or a clipboard write needs
    /// a recent one.
    pub(crate) call_stamp: Option<Stamp>,
    /// The requests the running call started, in the order it started them.
    /// The call's operation names them in its record when the call ends.
    pub(crate) started_requests: Vec<super::requests::RequestId>,
    /// The entries this instance published, which `catalog.publish`
    /// replaces.
    pub(crate) published: Arc<PublishedCatalog>,
    /// Where `ui-host.notify` goes: the lane of this instance.
    pub(crate) notify: Notify,
}

/// Queues a gadget's `notify` for one of its sessions, or for all of them
/// with `None`. Returns `false` while the instance has no lane yet, as it
/// has none while it is instantiated.
pub(crate) type Notify = Arc<dyn Fn(Option<SessionId>, &str) -> bool + Send + Sync>;

#[cfg(test)]
impl GuestWiring {
    /// With `caps` and nobody to report to: no gadget source, no database
    /// and no lane.
    pub(crate) fn quiet(caps: Arc<ProvisionedCaps>, console: &Log) -> Self {
        Self {
            caps,
            source: None,
            database: None,
            requests: Arc::new(RequestTable::new(
                Arc::default(),
                Arc::new(super::clock::SystemClock),
                |_completion| {},
            )),
            notify: Arc::new(|_session, _message| false),
            published: Arc::new(PublishedCatalog::unheard(console.clone())),
        }
    }
}

/// The part of [`InstanceWiring`](super::wiring::InstanceWiring) that the
/// guest's imports reach.
pub(crate) struct GuestWiring {
    pub(crate) caps: Arc<ProvisionedCaps>,
    pub(crate) source: Option<
        Arc<dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync>,
    >,
    pub(crate) database: Option<Arc<torchsnap_storage::GuestDatabase>>,
    pub(crate) requests: Arc<RequestTable>,
    pub(crate) notify: Notify,
    pub(crate) published: Arc<PublishedCatalog>,
}

impl GadgetState {
    /// Build a fresh `GadgetState`. Called from
    /// `WasmRuntime::instantiate`.
    pub(crate) fn new(
        gadget_id: GadgetId,
        wasi: WasiCtx,
        console: Log,
        output: GuestOutputs,
        limits: &GuestLimits,
        wiring: GuestWiring,
    ) -> Self {
        let GuestWiring {
            caps,
            source,
            database,
            requests,
            notify,
            published,
        } = wiring;
        Self {
            gadget_id,
            wasi,
            wasi_table: ResourceTable::new(),
            console,
            output,
            current_op: None,
            caps,
            gadget_source: source,
            sql_storage: database,
            sql_handle_reps: Vec::new(),
            file_reader_reps: Vec::new(),
            transaction_reps: Vec::new(),
            blob_writer: None,
            blob_reps: Vec::new(),
            held_blob_bytes: 0,
            limiter: GuestLimiter::new(limits),
            budget: CallBudget::new(limits.tick),
            requests,
            request_access: RequestAccess::NONE,
            current_export: None,
            current_owner: None,
            call_stamp: None,
            started_requests: Vec::new(),
            published,
            notify,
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
            opener: Some(Arc::new(
                torchsnap_gadget_services::caps::OpenerCap::from_closures(
                    torchsnap_gadget_manifest::permissions::OpenerPermissionsDef {
                        schemes: Vec::new(),
                        open_path: false,
                        reveal_path: false,
                    },
                    Box::new(|_, _| {
                        Err(
                            torchsnap_gadget_services::host_api::host::HostError::OpenUrl(
                                "opener not initialized".into(),
                            ),
                        )
                    }),
                    Box::new(|_, _| {
                        Err(
                            torchsnap_gadget_services::host_api::host::HostError::OpenPath(
                                "opener not initialized".into(),
                            ),
                        )
                    }),
                    Box::new(|_, _| {
                        Err(
                            torchsnap_gadget_services::host_api::host::HostError::RevealPath(
                                "opener not initialized".into(),
                            ),
                        )
                    }),
                ),
            )),
            http: Some(Arc::new(torchsnap_gadget_services::caps::HttpCap::new(
                Vec::new(),
            ))),
            clipboard: Some(Arc::new(
                torchsnap_gadget_services::caps::ClipboardCap::new(Box::new(|_, _| {
                    Err(
                        torchsnap_gadget_services::host_api::host::HostError::Clipboard(
                            "clipboard not initialized".into(),
                        ),
                    )
                })),
            )),
            path_resolver: Some(Arc::new(
                torchsnap_gadget_services::caps::PathResolverCap::new(Arc::new(
                    torchsnap_base::paths::GadgetPaths {
                        platform: Arc::new(torchsnap_base::paths::PlatformPaths {
                            home: std::path::PathBuf::from("/tmp/test-home"),
                            xdg_config: std::path::PathBuf::from("/tmp/test-xdg-config"),
                            xdg_data: std::path::PathBuf::from("/tmp/test-xdg-data"),
                        }),
                        gadget_data: std::path::PathBuf::from("/tmp/test-gadget-data"),
                        gadget_archive: std::path::PathBuf::from("/tmp/test-gadget-archive"),
                    },
                )),
            )),
            ..Default::default()
        });
        let console = torchsnap_base::console::Collector::new(false).log();
        GadgetState::new(
            GadgetId::new("test-gadget").expect("a literal that follows the id rule"),
            wasi,
            console.clone(),
            GuestOutputs::new(&console),
            &GuestLimits::default(),
            GuestWiring::quiet(caps, &console),
        )
    }
}
