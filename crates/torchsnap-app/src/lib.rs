// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's windows, models and the bridge to the host crates, over
//! GPUI. `main.rs` holds the steps before GPUI runs; [`app::start`] the
//! rest of the start order.

pub mod adapters;
pub mod app;
pub mod bridge;
pub mod components;
pub mod crash;
pub mod file_log;
pub mod install;
pub mod log;
pub mod mascot;
pub mod models;
pub mod ports;
pub mod services;
pub mod shell;
pub mod shortcuts;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod tokens;
pub mod update;
pub mod view_trace;
pub mod windows;
