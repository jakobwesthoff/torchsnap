// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn watch_returns_initial_value() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(30));
    assert_eq!(watch.get(), 30);
}

#[test]
fn notify_updates_value() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(30));

    notifier.notify("retention", Value::from(60));
    assert_eq!(watch.get(), 60);
}

#[test]
fn notify_unknown_key_is_noop() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<bool> = notifier.watch_with_initial("enabled", Value::from(true));

    // Notifying a different key should not affect the watched key.
    notifier.notify("other_key", Value::from(false));
    assert!(watch.get());
}

#[test]
fn multiple_receivers_same_key() {
    let notifier = SettingsNotifier::new();
    let w1: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(30));
    let w2: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(999));

    // w2 should join the existing channel, ignoring the new initial.
    assert_eq!(w1.get(), 30);
    assert_eq!(w2.get(), 30);

    notifier.notify("retention", Value::from(7));
    assert_eq!(w1.get(), 7);
    assert_eq!(w2.get(), 7);
}

#[test]
fn cloned_receiver_sees_updates() {
    let notifier = SettingsNotifier::new();
    let w1: SettingsWatch<String> = notifier.watch_with_initial("name", Value::from("alice"));
    let w2 = w1.clone();

    notifier.notify("name", Value::from("bob"));
    assert_eq!(w1.get(), "bob");
    assert_eq!(w2.get(), "bob");
}

#[test]
fn independent_keys_do_not_interfere() {
    let notifier = SettingsNotifier::new();
    let w_a: SettingsWatch<u32> = notifier.watch_with_initial("a", Value::from(1));
    let w_b: SettingsWatch<u32> = notifier.watch_with_initial("b", Value::from(2));

    notifier.notify("a", Value::from(10));
    assert_eq!(w_a.get(), 10);
    assert_eq!(w_b.get(), 2);
}

#[tokio::test]
async fn changed_returns_new_value() {
    let notifier = SettingsNotifier::new();
    let mut watch: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(30));

    notifier.notify("retention", Value::from(60));
    let result = watch.changed().await;
    assert_eq!(result, Some(60));
}

#[tokio::test]
async fn changed_returns_none_when_sender_dropped() {
    let notifier = SettingsNotifier::new();
    let mut watch: SettingsWatch<u32> = notifier.watch_with_initial("retention", Value::from(30));

    // Drop the notifier (and with it the sender).
    drop(notifier);

    let result = watch.changed().await;
    assert_eq!(result, None);
}
