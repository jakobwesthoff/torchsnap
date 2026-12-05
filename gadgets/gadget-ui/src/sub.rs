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
#[non_exhaustive]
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

    /// `msg` every `interval`, while declared. `M: Clone` because every
    /// tick delivers its own copy, and `'static` because the copy is built by a
    /// stored closure.
    pub fn every(key: impl Into<String>, interval: Duration, msg: M) -> Self
    where
        M: Clone + 'static,
    {
        Self {
            entries: vec![SubEntry::Every(Timer {
                key: key.into(),
                interval,
                make: Rc::new(move || msg.clone()),
            })],
        }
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
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Tick,
        Poll,
    }

    #[test]
    fn none_is_empty_and_the_default() {
        assert_eq!(Sub::<Msg>::none().entries(), []);
        assert_eq!(Sub::<Msg>::default(), Sub::none());
    }

    #[test]
    fn every_carries_its_key_interval_and_a_message_for_each_tick() {
        let sub = Sub::every("clock", Duration::from_millis(250), Msg::Tick);

        let [SubEntry::Every(timer)] = sub.entries() else {
            panic!("one timer");
        };
        assert_eq!(timer.key(), "clock");
        assert_eq!(timer.interval(), Duration::from_millis(250));
        assert_eq!(timer.message(), Msg::Tick);
        assert_eq!(timer.message(), Msg::Tick);
    }

    #[test]
    fn selection_and_setting_are_their_own_entries() {
        assert_eq!(Sub::<Msg>::selection().entries(), [SubEntry::Selection]);
        assert_eq!(
            Sub::<Msg>::setting("units").entries(),
            [SubEntry::Setting("units".into())]
        );
    }

    #[test]
    fn subscriptions_compare_by_key_and_interval_not_by_message() {
        let tick = |msg| Sub::every("a", Duration::from_secs(1), msg);

        assert_eq!(tick(Msg::Tick), tick(Msg::Poll));
        assert_ne!(
            tick(Msg::Tick),
            Sub::every("a", Duration::from_secs(2), Msg::Tick)
        );
        assert_ne!(tick(Msg::Tick), Sub::selection());
    }

    #[test]
    fn batch_keeps_every_entry_in_order_and_keeps_a_repeated_key() {
        let sub = Sub::batch([
            Sub::every("a", Duration::from_secs(1), Msg::Tick),
            Sub::none(),
            Sub::every("a", Duration::from_secs(2), Msg::Poll),
            Sub::setting("units"),
        ]);

        let keys: Vec<_> = sub
            .into_entries()
            .into_iter()
            .map(|entry| match entry {
                SubEntry::Every(timer) => format!("{}:{}", timer.key(), timer.interval().as_secs()),
                SubEntry::Setting(key) => format!("setting:{key}"),
                other => format!("{other:?}"),
            })
            .collect();

        assert_eq!(keys, ["a:1", "a:2", "setting:units"]);
    }
}
