// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Guest bounds
//
// What one gadget instance may use: memory, data copied out of
// the guest in one lift, and time per call. The values are first
// values, not measurements against real gadgets.
// =========================================================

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
}

impl Default for GuestLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 256 * 1024 * 1024,
            hostcall_fuel: 48 * 1024 * 1024,
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter(budget: usize) -> GuestLimiter {
        GuestLimiter::new(&GuestLimits {
            memory_bytes: budget,
            hostcall_fuel: 0,
        })
    }

    #[test]
    fn the_defaults_are_the_first_values() {
        let limits = GuestLimits::default();
        assert_eq!(limits.memory_bytes, 256 * 1024 * 1024);
        assert_eq!(limits.hostcall_fuel, 48 * 1024 * 1024);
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
}
