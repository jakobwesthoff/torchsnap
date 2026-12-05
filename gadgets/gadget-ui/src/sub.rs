// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

/// Where a timer's ticks sit on the wall clock. The host draws nothing at
/// random: it computes the places from the gadget id and the timer key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerPlacement {
    /// On fixed points of the wall clock, `k * interval + offset`, with the
    /// offset taken from a hash of the gadget id and the key. The default
    /// of [`Sub::every`].
    Spread,
    /// As `Spread`, plus a first tick one to ten minutes after the timer
    /// started.
    SpreadSoonAfterStart,
    /// One interval after the previous tick, counted from the moment the
    /// timer started. For displays that must match the clock and for
    /// short polls in an open view.
    Exactly,
}

/// A timer a gadget subscribes to.
pub struct Timer<M> {
    key: String,
    interval: Duration,
    placement: TimerPlacement,
    /// Builds the message of one tick. `Sub::every` takes a `Clone`
    /// message and stores the clone here, so code that only knows
    /// `M` can still deliver every tick its own copy.
    make: Rc<dyn Fn() -> M>,
}

impl<M> Timer<M> {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn placement(&self) -> TimerPlacement {
        self.placement
    }

    /// The message of one tick.
    pub fn message(&self) -> M {
        (self.make)()
    }
}

impl<M> Clone for Timer<M> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            interval: self.interval,
            placement: self.placement,
            make: Rc::clone(&self.make),
        }
    }
}

impl<M> fmt::Debug for Timer<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timer")
            .field("key", &self.key)
            .field("interval", &self.interval)
            .field("placement", &self.placement)
            .finish()
    }
}

/// Timers compare by key, interval and placement: the message is built by a
/// closure.
impl<M> PartialEq for Timer<M> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.interval == other.interval
            && self.placement == other.placement
    }
}

/// One thing a gadget listens to.
pub enum SubEntry<M> {
    /// A message every `interval`, under a key.
    Every(Timer<M>),
    /// The selection stops of a view.
    Selection,
    /// The change of one of the gadget's own settings.
    Setting(String),
}

impl<M> Clone for SubEntry<M> {
    fn clone(&self) -> Self {
        match self {
            SubEntry::Every(timer) => SubEntry::Every(timer.clone()),
            SubEntry::Selection => SubEntry::Selection,
            SubEntry::Setting(key) => SubEntry::Setting(key.clone()),
        }
    }
}

impl<M> fmt::Debug for SubEntry<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SubEntry::Every(timer) => f.debug_tuple("Every").field(timer).finish(),
            SubEntry::Selection => f.write_str("Selection"),
            SubEntry::Setting(key) => f.debug_tuple("Setting").field(key).finish(),
        }
    }
}

impl<M> PartialEq for SubEntry<M> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (SubEntry::Every(a), SubEntry::Every(b)) => a == b,
            (SubEntry::Selection, SubEntry::Selection) => true,
            (SubEntry::Setting(a), SubEntry::Setting(b)) => a == b,
            _ => false,
        }
    }
}

/// What a gadget keeps receiving. The gadget returns the whole list every
/// time the host asks, so a subscription ends by leaving the list.
pub struct Sub<M> {
    entries: Vec<SubEntry<M>>,
}

impl<M> Sub<M> {
    pub fn none() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// All the subscriptions, in order.
    pub fn batch(subscriptions: impl IntoIterator<Item = Sub<M>>) -> Self {
        Self {
            entries: subscriptions
                .into_iter()
                .flat_map(|sub| sub.entries)
                .collect(),
        }
    }

    /// `msg` every `interval`, while declared, on a fixed slot of the wall
    /// clock that the host computes from the gadget id and `key`, so
    /// recurring work of different gadgets does not run together and a Mac
    /// that slept runs it at the next slot after waking. A timer that has to
    /// tick on the second asks for [`Sub::exactly`]; one that also runs
    /// soon after the start asks for [`Sub::soon_after_start`].
    ///
    /// `M: Clone` because every tick delivers its own copy, and `'static`
    /// because the copy is built by a stored closure.
    pub fn every(key: impl Into<String>, interval: Duration, msg: M) -> Self
    where
        M: Clone + 'static,
    {
        Self {
            entries: vec![SubEntry::Every(Timer {
                key: key.into(),
                interval,
                placement: TimerPlacement::Spread,
                make: Rc::new(move || msg.clone()),
            })],
        }
    }

    /// Also a first tick one to ten minutes after the timer started, at a
    /// place in that window the host takes from the same hash. For
    /// retention cleanups that should not wait a whole interval after a
    /// start. Applies to every timer of this `Sub`; has no effect on a timer
    /// that is [`exactly`](Sub::exactly).
    #[must_use]
    pub fn soon_after_start(mut self) -> Self {
        for entry in &mut self.entries {
            if let SubEntry::Every(timer) = entry
                && timer.placement == TimerPlacement::Spread
            {
                timer.placement = TimerPlacement::SpreadSoonAfterStart;
            }
        }
        self
    }

    /// The interval counted from the moment the timer started, with no
    /// offset: the exception for a clock in a view that must tick on the
    /// second, or a short poll in an open view. Applies to every timer of
    /// this `Sub`.
    #[must_use]
    pub fn exactly(mut self) -> Self {
        for entry in &mut self.entries {
            if let SubEntry::Every(timer) = entry {
                timer.placement = TimerPlacement::Exactly;
            }
        }
        self
    }

    /// The selection stops of a view. Has no effect at gadget scope.
    pub fn selection() -> Self {
        Self {
            entries: vec![SubEntry::Selection],
        }
    }

    /// The change of one key of the gadget's own settings. Has no effect
    /// at gadget scope.
    pub fn setting(key: impl Into<String>) -> Self {
        Self {
            entries: vec![SubEntry::Setting(key.into())],
        }
    }

    /// The entries, in order.
    pub fn entries(&self) -> &[SubEntry<M>] {
        &self.entries
    }

    pub fn into_entries(self) -> Vec<SubEntry<M>> {
        self.entries
    }
}

impl<M> Clone for Sub<M> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
        }
    }
}

impl<M> fmt::Debug for Sub<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sub")
            .field("entries", &self.entries)
            .finish()
    }
}

impl<M> PartialEq for Sub<M> {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl<M> Default for Sub<M> {
    fn default() -> Self {
        Self::none()
    }
}

#[cfg(test)]
#[path = "sub_tests.rs"]
mod tests;
