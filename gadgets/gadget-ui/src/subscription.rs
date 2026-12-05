// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

/// A timer a gadget subscribes to.
pub struct Timer<M> {
    key: String,
    interval: Duration,
    /// Builds the message of one tick. `Subscription::every` takes a `Clone`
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
            make: Rc::clone(&self.make),
        }
    }
}

impl<M> fmt::Debug for Timer<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timer")
            .field("key", &self.key)
            .field("interval", &self.interval)
            .finish()
    }
}

/// Timers compare by key and interval: the message is built by a closure.
impl<M> PartialEq for Timer<M> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.interval == other.interval
    }
}

/// One thing a gadget listens to.
pub enum SubscriptionEntry<M> {
    /// A message every `interval`, under a key.
    Every(Timer<M>),
    /// The selection stops of a view.
    Selection,
    /// The change of one of the gadget's own settings.
    Setting(String),
}

impl<M> Clone for SubscriptionEntry<M> {
    fn clone(&self) -> Self {
        match self {
            SubscriptionEntry::Every(timer) => SubscriptionEntry::Every(timer.clone()),
            SubscriptionEntry::Selection => SubscriptionEntry::Selection,
            SubscriptionEntry::Setting(key) => SubscriptionEntry::Setting(key.clone()),
        }
    }
}

impl<M> fmt::Debug for SubscriptionEntry<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SubscriptionEntry::Every(timer) => f.debug_tuple("Every").field(timer).finish(),
            SubscriptionEntry::Selection => f.write_str("Selection"),
            SubscriptionEntry::Setting(key) => f.debug_tuple("Setting").field(key).finish(),
        }
    }
}

impl<M> PartialEq for SubscriptionEntry<M> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (SubscriptionEntry::Every(a), SubscriptionEntry::Every(b)) => a == b,
            (SubscriptionEntry::Selection, SubscriptionEntry::Selection) => true,
            (SubscriptionEntry::Setting(a), SubscriptionEntry::Setting(b)) => a == b,
            _ => false,
        }
    }
}

/// What a gadget keeps receiving. The gadget returns the whole list every
/// time the host asks, so a subscription ends by leaving the list.
pub struct Subscription<M> {
    entries: Vec<SubscriptionEntry<M>>,
}

impl<M> Subscription<M> {
    pub fn none() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// All the subscriptions, in order.
    pub fn batch(subscriptions: impl IntoIterator<Item = Subscription<M>>) -> Self {
        Self {
            entries: subscriptions
                .into_iter()
                .flat_map(|subscription| subscription.entries)
                .collect(),
        }
    }

    /// `msg` every `interval`, while declared. `M: Clone` because every
    /// tick delivers its own copy, and `'static` because the copy is built by a
    /// stored closure.
    pub fn every(key: impl Into<String>, interval: Duration, msg: M) -> Self
    where
        M: Clone + 'static,
    {
        Self {
            entries: vec![SubscriptionEntry::Every(Timer {
                key: key.into(),
                interval,
                make: Rc::new(move || msg.clone()),
            })],
        }
    }

    /// The selection stops of a view. Has no effect at gadget scope.
    pub fn selection() -> Self {
        Self {
            entries: vec![SubscriptionEntry::Selection],
        }
    }

    /// The change of one key of the gadget's own settings. Has no effect
    /// at gadget scope.
    pub fn setting(key: impl Into<String>) -> Self {
        Self {
            entries: vec![SubscriptionEntry::Setting(key.into())],
        }
    }

    /// The entries, in order.
    pub fn entries(&self) -> &[SubscriptionEntry<M>] {
        &self.entries
    }

    pub fn into_entries(self) -> Vec<SubscriptionEntry<M>> {
        self.entries
    }
}

impl<M> Clone for Subscription<M> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
        }
    }
}

impl<M> fmt::Debug for Subscription<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription")
            .field("entries", &self.entries)
            .finish()
    }
}

impl<M> PartialEq for Subscription<M> {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl<M> Default for Subscription<M> {
    fn default() -> Self {
        Self::none()
    }
}

#[cfg(test)]
#[path = "subscription_tests.rs"]
mod tests;
