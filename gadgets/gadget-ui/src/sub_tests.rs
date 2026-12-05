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

fn placement_of(sub: &Sub<Msg>) -> TimerPlacement {
    let [SubEntry::Every(timer)] = sub.entries() else {
        panic!("one timer");
    };
    timer.placement()
}

#[test]
fn every_spreads_by_default() {
    let sub = Sub::every("cleanup", Duration::from_secs(1800), Msg::Tick);

    assert_eq!(placement_of(&sub), TimerPlacement::Spread);
}

#[test]
fn exactly_keeps_the_interval_from_the_start() {
    let sub = Sub::every("clock", Duration::from_secs(1), Msg::Tick).exactly();

    assert_eq!(placement_of(&sub), TimerPlacement::Exactly);
}

#[test]
fn soon_after_start_adds_the_early_first_run() {
    let sub = Sub::every("cleanup", Duration::from_secs(1800), Msg::Tick).soon_after_start();

    assert_eq!(placement_of(&sub), TimerPlacement::SpreadSoonAfterStart);
}

#[test]
fn soon_after_start_leaves_an_exact_timer_exact_in_either_order() {
    let exact_first = Sub::every("a", Duration::from_secs(1), Msg::Tick)
        .exactly()
        .soon_after_start();
    let exact_last = Sub::every("a", Duration::from_secs(1), Msg::Tick)
        .soon_after_start()
        .exactly();

    assert_eq!(placement_of(&exact_first), TimerPlacement::Exactly);
    assert_eq!(placement_of(&exact_last), TimerPlacement::Exactly);
}

#[test]
fn the_placement_methods_apply_to_every_timer_of_a_batch_and_skip_the_rest() {
    let sub = Sub::batch([
        Sub::every("a", Duration::from_secs(60), Msg::Tick),
        Sub::setting("units"),
        Sub::every("b", Duration::from_secs(60), Msg::Poll),
    ])
    .soon_after_start();

    let placements: Vec<_> = sub
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            SubEntry::Every(timer) => Some(timer.placement()),
            _ => None,
        })
        .collect();
    assert_eq!(placements, vec![TimerPlacement::SpreadSoonAfterStart; 2]);
    assert!(sub.entries().contains(&SubEntry::Setting("units".into())));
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
    assert_ne!(tick(Msg::Tick), tick(Msg::Tick).exactly());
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
