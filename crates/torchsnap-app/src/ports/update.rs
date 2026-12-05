// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `UpdatePort`, the update model's way into core's update state machine.

use std::time::Duration;

use futures::stream::BoxStream;
use torchsnap_core::updates::state::{InstallOutcome, Phase, Trigger, UpdateEvent};

/// The calls that block (`check`, `install`, `skip`, `check_if_due`) do
/// network or disk work, so callers run them off the main thread. The
/// others only read or lock in-memory state.
pub trait UpdatePort: Send + Sync + 'static {
    /// What the update window shows now.
    fn phase(&self) -> Phase;

    /// Every phase change and window request from now on, and one
    /// `PhaseChanged` with the current phase after the stream fell
    /// behind.
    ///
    /// Callers subscribe before their first `phase` call: a change made
    /// between the two is then on the stream instead of lost.
    fn changes(&self) -> BoxStream<'static, UpdateEvent>;

    /// Whether the tray should show the update that waits after "Later"
    /// instead of starting a check.
    fn has_postponed_update(&self) -> bool;

    /// Runs one check and applies its outcome to the phase.
    fn check(&self, trigger: Trigger);

    /// Downloads and installs the offered update. The caller quits the
    /// app on [`InstallOutcome::Installed`].
    fn install(&self) -> InstallOutcome;

    /// Never offers the shown version again in automatic checks.
    fn skip(&self);

    /// The update window was closed.
    fn window_closed(&self);

    /// Runs an automatic check when the user agreed to them and one is
    /// due.
    fn check_if_due(&self, interval: Duration);
}
