// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

/// One thing a gadget listens to.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SubEntry<M> {
    /// `msg` every `interval`, under `key`.
    Every {
        key: String,
        interval: Duration,
        msg: M,
    },
    /// The selection stops of a view.
    Selection,
    /// The change of one of the gadget's own settings.
    Setting(String),
}

/// What a gadget keeps receiving. The gadget returns the whole list every
/// time the host asks, so a subscription ends by leaving the list.
#[derive(Debug, Clone, PartialEq)]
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
    /// tick delivers its own copy.
    pub fn every(key: impl Into<String>, interval: Duration, msg: M) -> Self
    where
        M: Clone,
    {
        Self {
            entries: vec![SubEntry::Every {
                key: key.into(),
                interval,
                msg,
            }],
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
    fn every_carries_its_key_interval_and_message() {
        let sub = Sub::every("clock", Duration::from_millis(250), Msg::Tick);

        assert_eq!(
            sub.entries(),
            [SubEntry::Every {
                key: "clock".into(),
                interval: Duration::from_millis(250),
                msg: Msg::Tick,
            }]
        );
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
                SubEntry::Every { key, interval, .. } => format!("{key}:{}", interval.as_secs()),
                SubEntry::Setting(key) => format!("setting:{key}"),
                other => format!("{other:?}"),
            })
            .collect();

        assert_eq!(keys, ["a:1", "a:2", "setting:units"]);
    }
}
