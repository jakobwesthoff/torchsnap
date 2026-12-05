// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Guest bounds
//
// What one gadget instance may use: memory, data copied out of
// the guest in one lift, and time per call. The values are first
// values, not measurements against real gadgets.
//
// A call has two times. Past its slow time the host reports it in
// the gadget's console and on its card and goes on waiting; past its
// limit the call is stopped and the gadget is turned off. The limit
// is a backstop for a call that has very likely hung.
// =========================================================

use std::time::Duration;

use wasmtime::ResourceLimiter;

/// The bounds a runtime puts on every gadget instance it builds.
#[derive(Clone, Debug)]
pub struct GuestLimits {
    /// Memory and table storage of one store, all linear memories and
    /// tables together.
    pub memory_bytes: usize,
    /// Bytes the host copies out of the guest in one lift: the arguments
    /// of one host call, or the result of one export. wasmtime starts the
    /// budget afresh for each lift.
    pub hostcall_fuel: usize,
    /// How long a [`CallClass::Quick`] call may run.
    pub quick: Duration,
    /// How long a [`CallClass::Long`] call may run.
    pub long: Duration,
    /// How long a [`CallClass::Teardown`] call may run.
    pub teardown: Duration,
    /// When a [`CallClass::Quick`] call that still runs is reported slow.
    pub quick_slow: Duration,
    /// When a [`CallClass::Long`] call that still runs is reported slow.
    pub long_slow: Duration,
    /// How often the epoch moves while a guest call runs. A call is
    /// stopped at its limit plus up to one tick.
    pub tick: Duration,
    /// How much longer than its limit a call may take when the extra time
    /// is spent inside calls to the host. The time limit counts only guest
    /// compute, since a call waiting on the network or a command is
    /// not computing; this bounds the waiting.
    pub host_allowance: Duration,
    /// How long the FTS5 rebuilds of one call may take in all, outside its
    /// time limit and its ceiling. See [`GuestLimits::rebuild_for`].
    pub rebuild: Duration,
}

impl Default for GuestLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 256 * 1024 * 1024,
            hostcall_fuel: 48 * 1024 * 1024,
            quick: Duration::from_secs(60),
            long: Duration::from_secs(120),
            teardown: Duration::from_secs(2),
            quick_slow: Duration::from_secs(2),
            long_slow: Duration::from_secs(10),
            tick: Duration::from_millis(50),
            host_allowance: Duration::from_secs(30),
            rebuild: torchsnap_storage::LONG_SQL_TIMEOUT,
        }
    }
}

impl GuestLimits {
    /// The time a call of `class` may run.
    pub fn limit(&self, class: CallClass) -> Duration {
        match class {
            CallClass::Quick => self.quick,
            CallClass::Long => self.long,
            CallClass::Teardown => self.teardown,
        }
    }

    /// The time a call of `class` may spend in FTS5 rebuilds on top of its
    /// limit. Only the calls that nobody waits for in front of the launcher
    /// get it: `search` and the calls of the `ui` export hold the lane
    /// while the user types or looks at a view, and a teardown call is
    /// waited for by a turn-off or a quit.
    pub fn rebuild_for(&self, class: CallClass) -> Duration {
        match class {
            CallClass::Long => self.rebuild,
            CallClass::Quick | CallClass::Teardown => Duration::ZERO,
        }
    }

    /// When a call of `class` that still runs is reported slow. A teardown
    /// call is not: the gadget is going away, and its limit is short.
    pub fn slow_after(&self, class: CallClass) -> Option<Duration> {
        match class {
            CallClass::Quick => Some(self.quick_slow),
            CallClass::Long => Some(self.long_slow),
            CallClass::Teardown => None,
        }
    }

    /// The epoch deadline of a call of `class`, in ticks beyond the epoch
    /// at the moment it is set. The epoch may move right after the
    /// deadline is set, so the deadline holds one tick more than the limit
    /// needs, and the call never gets less than its limit.
    pub fn deadline_ticks(&self, class: CallClass) -> u64 {
        let limit = self.limit(class).as_nanos();
        let tick = self.tick.as_nanos().max(1);
        u64::try_from(limit.div_ceil(tick) + 1).unwrap_or(u64::MAX)
    }
}

/// Instances, memories and tables a component may declare. A Rust gadget
/// declares a handful of each; a hostile component declares thousands.
const MAX_INSTANCES: usize = 128;
const MAX_MEMORIES: usize = 16;
const MAX_TABLES: usize = 16;

/// Bytes a table element costs the host.
const TABLE_ELEMENT_BYTES: usize = std::mem::size_of::<usize>();

/// Charges every memory and table growth of one store against one budget.
///
/// wasmtime's own `StoreLimits` bound each memory separately, so a
/// component with several memories could use the limit several times over.
pub struct GuestLimiter {
    budget: usize,
    used: usize,
    /// Set when a growth was refused. The guest decides whether a refusal
    /// ends the call (Rust's allocator aborts on one), so the flag is
    /// reset at the start of each call.
    denied: bool,
}

impl GuestLimiter {
    pub fn new(limits: &GuestLimits) -> Self {
        Self {
            budget: limits.memory_bytes,
            used: 0,
            denied: false,
        }
    }

    /// Whether a growth was refused since the last [`Self::reset_denied`].
    pub fn denied(&self) -> bool {
        self.denied
    }

    pub fn reset_denied(&mut self) {
        self.denied = false;
    }

    /// Charge `bytes` to the budget, or refuse and remember the refusal.
    fn charge(&mut self, bytes: usize) -> bool {
        match self.used.checked_add(bytes) {
            Some(total) if total <= self.budget => {
                self.used = total;
                true
            }
            _ => {
                self.denied = true;
                false
            }
        }
    }
}

impl ResourceLimiter for GuestLimiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(self.charge(desired.saturating_sub(current)))
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let elements = desired.saturating_sub(current);
        Ok(self.charge(elements.saturating_mul(TABLE_ELEMENT_BYTES)))
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }
}

/// How long a call may run, by what the call is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallClass {
    /// Calls a person waits for, in a launcher that must stay responsive.
    Quick,
    /// Calls that start a gadget or do background work.
    Long,
    /// Calls the host makes while it turns the gadget off: its result is
    /// not used, and a turn-off or a quit waits for it.
    Teardown,
}

/// A guest export the host calls, which decides how long the call may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestExport {
    Enable,
    Disable,
    Search,
    QueryDescribe,
    GadgetEventsUpdate,
    GadgetEventsStats,
    UiDescribe,
    UiOpen,
    UiUpdate,
    UiClose,
}

impl GuestExport {
    /// A call for a view, which the launcher waits for.
    pub(crate) fn is_ui(self) -> bool {
        match self {
            GuestExport::UiDescribe
            | GuestExport::UiOpen
            | GuestExport::UiUpdate
            | GuestExport::UiClose => true,
            GuestExport::Enable
            | GuestExport::Disable
            | GuestExport::Search
            | GuestExport::QueryDescribe
            | GuestExport::GadgetEventsUpdate
            | GuestExport::GadgetEventsStats => false,
        }
    }

    /// Every export, so a test can check that each has a class.
    #[cfg(test)]
    const ALL: [GuestExport; 10] = [
        GuestExport::Enable,
        GuestExport::Disable,
        GuestExport::Search,
        GuestExport::QueryDescribe,
        GuestExport::GadgetEventsUpdate,
        GuestExport::GadgetEventsStats,
        GuestExport::UiDescribe,
        GuestExport::UiOpen,
        GuestExport::UiUpdate,
        GuestExport::UiClose,
    ];

    /// How long a call of this export may run. The exact match makes a new
    /// export fail to compile until it has a class.
    pub fn class(self) -> CallClass {
        match self {
            // Every call of the `ui` export serves a person in the
            // launcher.
            GuestExport::Search
            | GuestExport::UiDescribe
            | GuestExport::UiOpen
            | GuestExport::UiUpdate
            | GuestExport::UiClose => CallClass::Quick,
            GuestExport::Enable
            | GuestExport::QueryDescribe
            | GuestExport::GadgetEventsUpdate
            | GuestExport::GadgetEventsStats => CallClass::Long,
            GuestExport::Disable => CallClass::Teardown,
        }
    }

    /// The call as a person reads it in the console and on the gadget's
    /// card.
    pub fn label(self) -> &'static str {
        match self {
            GuestExport::Enable => "start",
            GuestExport::Disable => "stop",
            GuestExport::Search => "search",
            GuestExport::QueryDescribe => "description",
            GuestExport::GadgetEventsUpdate => "update",
            GuestExport::GadgetEventsStats => "stats",
            GuestExport::UiDescribe => "view list",
            GuestExport::UiOpen | GuestExport::UiUpdate | GuestExport::UiClose => "view",
        }
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
