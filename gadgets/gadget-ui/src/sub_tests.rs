// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Tick,
    Poll,
}

fn timer_of(sub: &Sub<Msg>) -> &Timer<Msg> {
    let Sub::Every(timer) = sub else {
        panic!("a timer, got {sub:?}");
    };
    timer
}

#[test]
fn every_carries_its_key_interval_and_a_message_for_each_tick() {
    let sub = Sub::every("clock", Duration::from_millis(250), Msg::Tick);

    let timer = timer_of(&sub);
    assert_eq!(timer.key(), "clock");
    assert_eq!(timer.interval(), Duration::from_millis(250));
    assert_eq!(timer.message(), Msg::Tick);
    assert_eq!(timer.message(), Msg::Tick);
}

#[test]
fn every_spreads_by_default() {
    let sub = Sub::every("cleanup", Duration::from_secs(1800), Msg::Tick);

    assert_eq!(timer_of(&sub).placement(), TimerPlacement::Spread);
}

#[test]
fn exactly_keeps_the_interval_from_the_start() {
    let sub = Sub::every("clock", Duration::from_secs(1), Msg::Tick).exactly();

    assert_eq!(timer_of(&sub).placement(), TimerPlacement::Exactly);
}

#[test]
fn soon_after_start_adds_the_early_first_run() {
    let sub = Sub::every("cleanup", Duration::from_secs(1800), Msg::Tick).soon_after_start();

    assert_eq!(
        timer_of(&sub).placement(),
        TimerPlacement::SpreadSoonAfterStart
    );
}

#[test]
fn soon_after_start_leaves_an_exact_timer_exact_in_either_order() {
    let exact_first = Sub::every("a", Duration::from_secs(1), Msg::Tick)
        .exactly()
        .soon_after_start();
    let exact_last = Sub::every("a", Duration::from_secs(1), Msg::Tick)
        .soon_after_start()
        .exactly();

    assert_eq!(timer_of(&exact_first).placement(), TimerPlacement::Exactly);
    assert_eq!(timer_of(&exact_last).placement(), TimerPlacement::Exactly);
}

#[test]
fn the_placement_methods_leave_a_selection_and_a_setting_as_they_are() {
    assert_eq!(Sub::<Msg>::selection().exactly(), Sub::Selection);
    assert_eq!(Sub::<Msg>::selection().soon_after_start(), Sub::Selection);
    assert_eq!(
        Sub::<Msg>::setting("units").exactly().soon_after_start(),
        Sub::Setting("units".into())
    );
}

#[test]
fn selection_and_setting_are_their_own_subscriptions() {
    assert_eq!(Sub::<Msg>::selection(), Sub::Selection);
    assert_eq!(Sub::<Msg>::setting("units"), Sub::Setting("units".into()));
    assert_ne!(Sub::<Msg>::setting("units"), Sub::setting("theme"));
}

#[test]
fn subscriptions_compare_by_key_interval_and_placement_not_by_message() {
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
fn a_clone_builds_the_same_message() {
    let sub = Sub::every("a", Duration::from_secs(1), Msg::Poll);

    let clone = sub.clone();

    assert_eq!(clone, sub);
    assert_eq!(timer_of(&clone).message(), Msg::Poll);
}
