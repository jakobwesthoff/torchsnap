// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeMaintenance`: a scripted `MaintenancePort`.

use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{App, AppContext as _, Entity};

use crate::bridge::call::BlockingPool;
use crate::models::maintenance::{self, MaintenanceModel};

use crate::ports::PortError;
use crate::ports::maintenance::{FrecencyUsage, MaintenancePort, MetadataUsage};

struct State {
    frecency: Result<FrecencyUsage, PortError>,
    metadata: Result<MetadataUsage, PortError>,
    clear_failure: Option<PortError>,
    calls: Vec<&'static str>,
}

pub struct FakeMaintenance {
    state: Mutex<State>,
}

impl FakeMaintenance {
    /// A fake whose stores are empty.
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                frecency: Ok(FrecencyUsage {
                    total_events: 0,
                    unique_items: 0,
                    by_gadget: Vec::new(),
                    oldest_event_ms: None,
                }),
                metadata: Ok(MetadataUsage {
                    domains: 0,
                    favicon_bytes: 0,
                }),
                clear_failure: None,
                calls: Vec::new(),
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_frecency(&self, usage: Result<FrecencyUsage, PortError>) {
        self.lock().frecency = usage;
    }

    pub fn set_metadata(&self, usage: Result<MetadataUsage, PortError>) {
        self.lock().metadata = usage;
    }

    /// Both clear calls fail with `error`.
    pub fn fail_clears(&self, error: PortError) {
        self.lock().clear_failure = Some(error);
    }

    /// The port calls so far, by method name.
    pub fn calls(&self) -> Vec<&'static str> {
        self.lock().calls.clone()
    }

    fn record(&self, call: &'static str) -> MutexGuard<'_, State> {
        let mut state = self.lock();
        state.calls.push(call);
        state
    }
}

impl MaintenancePort for FakeMaintenance {
    fn frecency_usage(&self) -> Result<FrecencyUsage, PortError> {
        self.record("frecency_usage").frecency.clone()
    }

    fn clear_frecency(&self) -> Result<(), PortError> {
        let failure = self.record("clear_frecency").clear_failure.clone();
        match failure {
            Some(error) => Err(error),
            None => {
                // An emptied store reports nothing afterwards.
                self.lock().frecency = Ok(FrecencyUsage {
                    total_events: 0,
                    unique_items: 0,
                    by_gadget: Vec::new(),
                    oldest_event_ms: None,
                });
                Ok(())
            }
        }
    }

    fn metadata_usage(&self) -> Result<MetadataUsage, PortError> {
        self.record("metadata_usage").metadata.clone()
    }

    fn clear_metadata(&self) -> Result<(), PortError> {
        let failure = self.record("clear_metadata").clear_failure.clone();
        match failure {
            Some(error) => Err(error),
            None => {
                self.lock().metadata = Ok(MetadataUsage {
                    domains: 0,
                    favicon_bytes: 0,
                });
                Ok(())
            }
        }
    }
}

/// A maintenance model over `fake`, its calls on GPUI's test executor
/// and its clock fixed at `now_ms`.
pub fn maintenance_model(
    fake: Arc<FakeMaintenance>,
    now_ms: fn() -> i64,
    cx: &mut App,
) -> Entity<MaintenanceModel> {
    let port: Arc<dyn MaintenancePort> = fake;
    cx.new(|_| MaintenanceModel::with_pool(port, BlockingPool::TestExecutor, now_ms))
}

/// Makes a maintenance model over a fake the process-wide one, for tests
/// of windows that show the pages that need it. The fake's stores are
/// empty and its clock stands still.
pub fn install_fake(cx: &mut App) -> Arc<FakeMaintenance> {
    let fake = FakeMaintenance::new();
    let model = maintenance_model(fake.clone(), || 0, cx);
    maintenance::install(model, cx);
    fake
}
