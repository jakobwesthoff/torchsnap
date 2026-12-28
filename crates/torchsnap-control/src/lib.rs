// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Control API — Unix Domain Socket JSON-RPC 2.0 Server
//
// Allows external processes to drive the launcher over a
// local Unix socket. The protocol is JSON-RPC 2.0 over
// newline-delimited JSON (one request per line, one response
// per line).
//
// The server is gated by the `control_channel.enabled` setting
// and starts/stops reactively when the setting changes.
//
// The server knows nothing about windows. Every method
// is answered by a `ControlHost` (`host.rs`), which the embedding
// program implements over its launcher.
// =========================================================

pub mod handler;
mod handlers;
pub mod host;
mod reactor;
#[cfg(unix)]
mod server;
pub mod snapshot;
#[cfg(any(not(unix), test))]
mod unsupported;
pub mod view_trace;

pub use host::ControlHost;
pub use reactor::{ControlHandle, start_control_server_reactor};
