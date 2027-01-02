// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the app records about itself. [`log`] is the process's logger,
//! [`file_log`] the log file it writes, [`crash`] the panic hook and
//! `crash.log`, and [`view_trace`] the timing of a gadget view's round trip.

pub mod crash;
pub mod file_log;
pub mod log;
pub mod view_trace;
