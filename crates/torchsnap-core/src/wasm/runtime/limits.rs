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
            rebuild: crate::storage::LONG_SQL_TIME,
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
    GadgetEventsDescribe,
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
            | GuestExport::GadgetEventsDescribe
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
        GuestExport::GadgetEventsDescribe,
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
            | GuestExport::GadgetEventsDescribe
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
            GuestExport::GadgetEventsDescribe => "description",
            GuestExport::GadgetEventsUpdate => "update",
            GuestExport::GadgetEventsStats => "stats",
            GuestExport::UiDescribe => "view list",
            GuestExport::UiOpen | GuestExport::UiUpdate | GuestExport::UiClose => "view",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter(budget: usize) -> GuestLimiter {
        GuestLimiter::new(&GuestLimits {
            memory_bytes: budget,
            ..GuestLimits::default()
        })
    }

    #[test]
    fn the_defaults_are_the_first_values() {
        let limits = GuestLimits::default();
        assert_eq!(limits.memory_bytes, 256 * 1024 * 1024);
        assert_eq!(limits.hostcall_fuel, 48 * 1024 * 1024);
    }

    #[test]
    fn a_call_is_reported_slow_at_2_or_10_s_and_stopped_at_60_or_120_s() {
        let limits = GuestLimits::default();
        assert_eq!(
            limits.slow_after(CallClass::Quick),
            Some(Duration::from_secs(2))
        );
        assert_eq!(
            limits.slow_after(CallClass::Long),
            Some(Duration::from_secs(10))
        );
        assert_eq!(limits.limit(CallClass::Quick), Duration::from_secs(60));
        assert_eq!(limits.limit(CallClass::Long), Duration::from_secs(120));
        assert_eq!(limits.tick, Duration::from_millis(50));
        assert_eq!(limits.host_allowance, Duration::from_secs(30));
    }

    #[test]
    fn only_a_long_call_may_spend_5_minutes_on_fts5_rebuilds() {
        let limits = GuestLimits::default();

        assert_eq!(limits.rebuild, Duration::from_secs(300));
        assert_eq!(
            limits.rebuild_for(CallClass::Long),
            Duration::from_secs(300)
        );
        assert_eq!(limits.rebuild_for(CallClass::Quick), Duration::ZERO);
        assert_eq!(limits.rebuild_for(CallClass::Teardown), Duration::ZERO);
    }

    #[test]
    fn the_time_for_rebuilds_is_the_one_a_call_of_the_limits_chooses() {
        let limits = GuestLimits {
            rebuild: Duration::from_secs(7),
            ..GuestLimits::default()
        };

        assert_eq!(limits.rebuild_for(CallClass::Long), Duration::from_secs(7));
        assert_eq!(limits.rebuild_for(CallClass::Quick), Duration::ZERO);
    }

    #[test]
    fn a_teardown_call_is_stopped_at_2_s_and_never_reported_slow() {
        let limits = GuestLimits::default();
        assert_eq!(limits.limit(CallClass::Teardown), Duration::from_secs(2));
        assert_eq!(limits.slow_after(CallClass::Teardown), None);
    }

    #[test]
    fn a_deadline_never_gives_a_call_less_than_its_limit() {
        let limits = GuestLimits::default();
        // 60 s is 1 200 ticks of 50 ms; one more covers the epoch moving at
        // once.
        assert_eq!(limits.deadline_ticks(CallClass::Quick), 1_201);
        assert_eq!(limits.deadline_ticks(CallClass::Long), 2_401);
        assert_eq!(limits.deadline_ticks(CallClass::Teardown), 41);

        let uneven = GuestLimits {
            quick: Duration::from_millis(101),
            ..GuestLimits::default()
        };
        // 101 ms needs 3 ticks of 50 ms, and one more.
        assert_eq!(uneven.deadline_ticks(CallClass::Quick), 4);
    }

    #[test]
    fn every_export_has_the_class_of_the_decision() {
        use CallClass::{Long, Quick, Teardown};
        let expected = [
            (GuestExport::Enable, Long),
            (GuestExport::Disable, Teardown),
            (GuestExport::Search, Quick),
            (GuestExport::GadgetEventsDescribe, Long),
            (GuestExport::GadgetEventsUpdate, Long),
            (GuestExport::GadgetEventsStats, Long),
            (GuestExport::UiDescribe, Quick),
            (GuestExport::UiOpen, Quick),
            (GuestExport::UiUpdate, Quick),
            (GuestExport::UiClose, Quick),
        ];
        assert_eq!(expected.len(), GuestExport::ALL.len());
        for (export, class) in expected {
            assert_eq!(export.class(), class, "{export:?}");
        }
    }

    #[test]
    fn growth_is_charged_by_what_it_adds() {
        let mut limiter = limiter(100);
        assert!(limiter.memory_growing(0, 60, None).expect("answer"));
        assert!(limiter.memory_growing(60, 100, None).expect("answer"));
        assert!(!limiter.denied());
        assert!(!limiter.memory_growing(100, 101, None).expect("answer"));
        assert!(limiter.denied());
    }

    #[test]
    fn several_memories_share_one_budget() {
        let mut limiter = limiter(100);
        assert!(limiter.memory_growing(0, 60, None).expect("first memory"));
        assert!(
            !limiter.memory_growing(0, 60, None).expect("second memory"),
            "the second memory must not get a budget of its own"
        );
    }

    #[test]
    fn table_elements_are_charged_to_the_same_budget() {
        let mut limiter = limiter(800);
        assert!(limiter.table_growing(0, 100, None).expect("answer"));
        assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
    }

    #[test]
    fn a_refusal_that_overflows_is_still_a_refusal() {
        let mut limiter = limiter(usize::MAX);
        assert!(limiter.memory_growing(0, usize::MAX, None).expect("answer"));
        assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
    }

    #[test]
    fn the_denied_flag_resets() {
        let mut limiter = limiter(0);
        assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
        limiter.reset_denied();
        assert!(!limiter.denied());
    }

    #[test]
    fn shrinking_charges_nothing() {
        let mut limiter = limiter(10);
        assert!(limiter.memory_growing(10, 5, None).expect("answer"));
        assert!(limiter.memory_growing(0, 10, None).expect("answer"));
    }

    // ─── the counts wasmtime enforces through the limiter ─

    /// A store whose limits are the ones a gadget instance gets.
    fn limited_store() -> wasmtime::Store<GuestLimiter> {
        let mut config = wasmtime::Config::new();
        config.strategy(wasmtime::Strategy::Winch);
        let engine = wasmtime::Engine::new(&config).expect("an engine");
        let mut store = wasmtime::Store::new(&engine, limiter(usize::MAX));
        store.limiter(|limiter| limiter);
        store
    }

    /// A core module of `count` copies of one memory or table, as raw
    /// bytes: wasmtime counts the ones a module defines when it
    /// instantiates it, and a text format is not a dependency.
    fn module_defining(section: u8, entry: &[u8], count: usize) -> Vec<u8> {
        let count = u8::try_from(count).expect("a count that fits one LEB128 byte");
        let size = u8::try_from(1 + entry.len() * usize::from(count))
            .expect("a section that fits one LEB128 byte");
        let mut module = vec![0, b'a', b's', b'm', 1, 0, 0, 0, section, size, count];
        for _ in 0..count {
            module.extend_from_slice(entry);
        }
        module
    }

    fn instantiate(
        store: &mut wasmtime::Store<GuestLimiter>,
        bytes: &[u8],
    ) -> wasmtime::Result<()> {
        let module = wasmtime::Module::new(store.engine(), bytes)?;
        wasmtime::Instance::new(&mut *store, &module, &[]).map(drop)
    }

    #[test]
    fn a_module_with_16_memories_instantiates_and_one_with_17_does_not() {
        // Section 5 holds memories: limits with no flags and a minimum of 0.
        let memory = [0x00, 0x00];

        instantiate(&mut limited_store(), &module_defining(5, &memory, 16))
            .expect("16 memories are within the limit");
        instantiate(&mut limited_store(), &module_defining(5, &memory, 17))
            .expect_err("17 memories are over the limit");
    }

    #[test]
    fn a_module_with_16_tables_instantiates_and_one_with_17_does_not() {
        // Section 4 holds tables: the funcref type, then limits with no
        // flags and a minimum of 0.
        let table = [0x70, 0x00, 0x00];

        instantiate(&mut limited_store(), &module_defining(4, &table, 16))
            .expect("16 tables are within the limit");
        instantiate(&mut limited_store(), &module_defining(4, &table, 17))
            .expect_err("17 tables are over the limit");
    }

    #[test]
    fn a_store_holds_128_instances_and_refuses_the_129th() {
        let mut store = limited_store();
        // The smallest valid core module: the magic number and version.
        let empty = wasmtime::Module::new(store.engine(), [0, b'a', b's', b'm', 1, 0, 0, 0])
            .expect("an empty module");

        for held in 0..128 {
            wasmtime::Instance::new(&mut store, &empty, &[])
                .unwrap_or_else(|e| panic!("instance {held} is within the limit: {e}"));
        }

        wasmtime::Instance::new(&mut store, &empty, &[])
            .expect_err("the 129th instance is over the limit");
    }
}
