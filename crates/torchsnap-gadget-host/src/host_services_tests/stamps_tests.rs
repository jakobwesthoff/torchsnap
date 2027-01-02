// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! User stamps.

use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::keep_answer;
use crate::test_support::mock_gadget::scored_entry;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::Effect;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::Slot;

// =========================================================
// User stamps
// =========================================================

fn stamp_of(
    value: u64,
    age: std::time::Duration,
) -> torchsnap_gadget_services::host_api::user_stamp::UserStamp {
    torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value,
        user_event_at: std::time::Instant::now()
            .checked_sub(age)
            .expect("the clock has run for longer than the age"),
    }
}

#[test]
fn an_action_hands_the_stamp_of_its_key_press_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.entry_store, generation, "stamper", entry);

    fixture
        .host
        .execute(
            &address("stamper", "e1"),
            Slot::Primary,
            Some(stamp_of(7, std::time::Duration::ZERO)),
        )
        .expect("executes");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["execute do-it Some(7)"]
    );
    fixture.host.disable_all();
}

#[test]
fn a_shortcut_press_asks_the_host_for_its_stamp_and_hands_it_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();
    *fixture.services.stamp.lock().expect("not poisoned") =
        Some(stamp_of(9, std::time::Duration::ZERO));
    fixture.host.register_all_shortcuts();

    press(&fixture.services, "gadgets.stamper.openShortcut");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["shortcut open Some(9)"]
    );
}

#[test]
fn a_settings_action_hands_the_stamp_of_its_click_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();

    fixture
        .host
        .settings_action(
            &gid("stamper"),
            "sign-in",
            Some(stamp_of(7, std::time::Duration::ZERO)),
        )
        .expect("answers");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["settings action sign-in Some(7)"]
    );
}

#[test]
fn the_effects_of_a_background_call_reach_the_host_with_a_live_stamp() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    fixture.host.initialize();
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(7, std::time::Duration::from_secs(1))),
        vec![Effect::Dismiss],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper Some(7) [\"dismiss\"]".to_string())
    );
}

#[test]
fn a_stamp_older_than_its_lifetime_reaches_the_host_as_none() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    fixture.host.initialize();
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![Effect::Dismiss, Effect::ShowMessage("late".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "an expired stamp honours neither dismiss nor show-message: {:?}",
        fixture.services.calls()
    );
}

#[test]
fn an_expired_stamp_still_lets_the_other_effects_through() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![
            Effect::ShowMessage("late".into()),
            Effect::OpenSettings,
            Effect::Dismiss,
        ],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper None [\"open-settings\"]".to_string())
    );
}

#[test]
fn a_message_without_any_stamp_is_dropped_like_a_dismiss() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ShowMessage("lone".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "{:?}",
        fixture.services.calls()
    );
}
