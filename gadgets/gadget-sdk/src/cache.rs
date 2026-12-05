// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rate-limit cache for expensive fetches on the synchronous
//! per-keystroke `query()` path.
//!
//! The launcher invokes a gadget's `query()` synchronously on
//! every keystroke. Repeating an expensive fetch on each call
//! is wasteful and exposes the user to the fetch's latency on a
//! slow or hung source. The cache holds the last fetched value
//! for up to `ttl` since the last successful fetch — *not*
//! since the last access — so this is rate-limiting, not
//! debounce. A mutating action calls
//! [`RateLimitCache::invalidate`] to force the next read to
//! refetch.

use std::cell::RefCell;
use std::time::{Duration, Instant};

/// Default cache TTL. 1 second balances launcher
/// responsiveness against source load: rapid keystrokes
/// share a single fetch result, and a paused user sees
/// fresh state within one second of resuming.
pub const DEFAULT_TTL: Duration = Duration::from_secs(1);

/// Generic rate-limit cache. `T` is whatever payload the
/// fetch closure returns; the cache stores it verbatim and
/// `Clone`s on read so callers can consume the value
/// independently of the cache slot's lifetime.
pub struct RateLimitCache<T: Clone> {
    ttl: Duration,
    /// `Some(when, value)` after the first successful fetch;
    /// `None` between construction and first fetch (and after
    /// `invalidate`).
    slot: RefCell<Option<(Instant, T)>>,
}

impl<T: Clone> RateLimitCache<T> {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            slot: RefCell::new(None),
        }
    }

    /// Return the cached value if it was fetched less than
    /// `ttl` ago; otherwise call `fetch`, store the result,
    /// and return it.
    ///
    /// `fetch` is invoked only when the cache slot is empty
    /// or expired — callers can pay the cost of the closure
    /// on every call without worrying about rebuilding it for
    /// nothing.
    pub fn get_or_fetch<F>(&self, fetch: F) -> T
    where
        F: FnOnce() -> T,
    {
        self.get_or_fetch_with_clock(Instant::now, fetch)
    }

    /// [`get_or_fetch`](Self::get_or_fetch) with an injectable
    /// clock, so tests can place reads at exact instants instead
    /// of sleeping. The clock is read twice: once to check
    /// expiry, and once after `fetch` returns to stamp the new
    /// value. Stamping after the fetch keeps a slow fetch from
    /// eating into the TTL window of its own result.
    fn get_or_fetch_with_clock<F>(&self, clock: impl Fn() -> Instant, fetch: F) -> T
    where
        F: FnOnce() -> T,
    {
        if let Some((when, value)) = self.slot.borrow().as_ref()
            && clock().saturating_duration_since(*when) < self.ttl
        {
            return value.clone();
        }

        let value = fetch();
        *self.slot.borrow_mut() = Some((clock(), value.clone()));
        value
    }

    /// Read at a fixed instant: the clock reports `now` both for
    /// the expiry check and for the stamp of a fresh fetch.
    #[cfg(test)]
    fn get_or_fetch_at<F>(&self, now: Instant, fetch: F) -> T
    where
        F: FnOnce() -> T,
    {
        self.get_or_fetch_with_clock(|| now, fetch)
    }

    /// Drop the cached value so the next `get_or_fetch` will
    /// invoke its fetch closure regardless of how recently
    /// the previous fetch ran. Called after every mutating
    /// action so post-action state shows up on the next
    /// keystroke without waiting for TTL.
    pub fn invalidate(&self) {
        *self.slot.borrow_mut() = None;
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
