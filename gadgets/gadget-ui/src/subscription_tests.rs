// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Tick,
    Poll,
}

#[test]
fn none_is_empty_and_the_default() {
    assert_eq!(Subscription::<Msg>::none().entries(), []);
    assert_eq!(Subscription::<Msg>::default(), Subscription::none());
}

#[test]
fn every_carries_its_key_interval_and_a_message_for_each_tick() {
    let subscription = Subscription::every("clock", Duration::from_millis(250), Msg::Tick);

    let [SubscriptionEntry::Every(timer)] = subscription.entries() else {
        panic!("one timer");
    };
    assert_eq!(timer.key(), "clock");
    assert_eq!(timer.interval(), Duration::from_millis(250));
    assert_eq!(timer.message(), Msg::Tick);
    assert_eq!(timer.message(), Msg::Tick);
}

#[test]
fn selection_and_setting_are_their_own_entries() {
    assert_eq!(
        Subscription::<Msg>::selection().entries(),
        [SubscriptionEntry::Selection]
    );
    assert_eq!(
        Subscription::<Msg>::setting("units").entries(),
        [SubscriptionEntry::Setting("units".into())]
    );
}

#[test]
fn subscriptions_compare_by_key_and_interval_not_by_message() {
    let tick = |msg| Subscription::every("a", Duration::from_secs(1), msg);

    assert_eq!(tick(Msg::Tick), tick(Msg::Poll));
    assert_ne!(
        tick(Msg::Tick),
        Subscription::every("a", Duration::from_secs(2), Msg::Tick)
    );
    assert_ne!(tick(Msg::Tick), Subscription::selection());
}

#[test]
fn batch_keeps_every_entry_in_order_and_keeps_a_repeated_key() {
    let subscription = Subscription::batch([
        Subscription::every("a", Duration::from_secs(1), Msg::Tick),
        Subscription::none(),
        Subscription::every("a", Duration::from_secs(2), Msg::Poll),
        Subscription::setting("units"),
    ]);

    let keys: Vec<_> = subscription
        .into_entries()
        .into_iter()
        .map(|entry| match entry {
            SubscriptionEntry::Every(timer) => {
                format!("{}:{}", timer.key(), timer.interval().as_secs())
            }
            SubscriptionEntry::Setting(key) => format!("setting:{key}"),
            other => format!("{other:?}"),
        })
        .collect();

    assert_eq!(keys, ["a:1", "a:2", "setting:units"]);
}
