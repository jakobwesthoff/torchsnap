// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Switches the server on and off with its setting. It compiles on every
//! system, over the server of `server.rs` or of `unsupported.rs`.

use std::sync::Arc;

use serde_json::Value;
use torchsnap_base::settings::SettingsStore;
use torchsnap_base::settings::keys::ControlChannelEnabled;
use torchsnap_base::settings::notifier::{SettingsNotifier, SettingsWatch};

use crate::handler::HandlerRegistry;
use crate::handlers;
use crate::host::ControlHost;
#[cfg(unix)]
use crate::server::ControlServer;
#[cfg(not(unix))]
use crate::unsupported::ControlServer;

/// Locks `mutex` even when a panic under it poisoned it. The stop paths run
/// at quit, on the main thread, after the server's task may have panicked
/// holding the lock; they must still stop what is left, not panic as well.
fn lock_ignoring_poison<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// =========================================================
// Lifecycle reactor
//
// Watches the `control_channel.enabled` setting and starts or
// stops the Unix socket server accordingly. Runs as an async
// task for the lifetime of the app.
// =========================================================

/// Starts a server, or logs why it could not bind.
fn start_server(
    registry: &Arc<HandlerRegistry>,
    host: &Arc<dyn ControlHost>,
) -> Option<ControlServer> {
    let mut server = ControlServer::new(Arc::clone(registry));
    match server.start(host) {
        Ok(()) => Some(server),
        Err(e) => {
            log::error!(
                path:% = host.socket_path().display(), reason:% = e;
                "Could not open the control socket {}: {e}",
                host.socket_path().display()
            );
            None
        }
    }
}

/// What the reactor and the handle share, behind one lock.
struct ReactorState {
    server: Option<ControlServer>,
    /// Set by `ControlHandle::stop`. The reactor starts no server once it
    /// is set, since a quit that comes before the reactor's first start, or
    /// between two of them, finds no server to stop.
    stopped: bool,
}

impl ReactorState {
    /// Starts a server unless the handle was stopped or one runs already.
    fn start_unless_stopped(
        &mut self,
        registry: &Arc<HandlerRegistry>,
        host: &Arc<dyn ControlHost>,
    ) {
        if self.stopped || self.server.is_some() {
            return;
        }
        self.server = start_server(registry, host);
    }
}

/// What stops the control server from outside the reactor, at quit.
#[derive(Clone)]
pub struct ControlHandle {
    state: Arc<std::sync::Mutex<ReactorState>>,
}

impl ControlHandle {
    fn new() -> Self {
        Self {
            state: Arc::new(std::sync::Mutex::new(ReactorState {
                server: None,
                stopped: false,
            })),
        }
    }

    /// Stops the server and removes its socket file, unless another
    /// process has bound the path since: that socket is not this server's
    /// to remove. The reactor starts no server after this.
    pub fn stop(&self) {
        let mut state = lock_ignoring_poison(&self.state);
        state.stopped = true;
        if let Some(mut server) = state.server.take() {
            server.stop();
        }
    }
}

pub fn start_control_server_reactor(
    host: Arc<dyn ControlHost>,
    notifier: &Arc<SettingsNotifier>,
    store: &Arc<dyn SettingsStore>,
) -> ControlHandle {
    let initial_enabled: bool = store
        .get("control_channel.enabled")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(false);

    let enabled_watch: SettingsWatch<bool> =
        notifier.watch_with_initial::<ControlChannelEnabled>(Value::from(initial_enabled));

    let handle = ControlHandle::new();
    torchsnap_base::runtime::spawn(run_reactor(
        handle.clone(),
        host,
        enabled_watch,
        initial_enabled,
    ));
    handle
}

/// The reactor task: it keeps the server in `handle` running exactly
/// while the setting is on, until the notifier is dropped.
async fn run_reactor(
    handle: ControlHandle,
    host: Arc<dyn ControlHost>,
    mut enabled_watch: SettingsWatch<bool>,
    initial_enabled: bool,
) {
    let state = &handle.state;

    // Build the handler registry once and share it across
    // server restarts.
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    let registry = Arc::new(registry);

    // Start immediately if the setting is already enabled. The lock is
    // held from before the bind until the server is stored, so a
    // `ControlHandle::stop` that comes while the socket file appears
    // waits and then stops this server instead of finding none.
    if initial_enabled {
        state
            .lock()
            .expect("not poisoned")
            .start_unless_stopped(&registry, &host);
    }

    // React to setting changes for the lifetime of the app.
    loop {
        let Some(new_enabled) = enabled_watch.changed().await else {
            break; // Notifier dropped, the app is shutting down.
        };

        let mut state = state.lock().expect("not poisoned");
        if new_enabled {
            state.start_unless_stopped(&registry, &host);
        } else if let Some(mut s) = state.server.take() {
            s.stop();
        }
    }

    // Final cleanup on exit.
    if let Some(mut s) = state.lock().expect("not poisoned").server.take() {
        s.stop();
    }
}

#[cfg(all(test, unix))]
#[path = "server_tests.rs"]
mod server_tests;
