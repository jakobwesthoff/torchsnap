// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_test_support::log_capture::capture;

use super::*;
use crate::settings::keys::{
    FrecencyEnabled, GlobalShortcut, MascotMode, WebsiteMetadataCacheTtlDays,
};

const TTL: &str = WebsiteMetadataCacheTtlDays::KEY;

#[test]
fn watch_returns_initial_value() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(7));
    assert_eq!(watch.get(), 7);
}

#[test]
fn notify_updates_value() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(30));

    notifier.notify(TTL, Value::from(60));
    assert_eq!(watch.get(), 60);
}

#[test]
fn notify_unknown_key_is_noop() {
    let notifier = SettingsNotifier::new();
    let watch: SettingsWatch<bool> =
        notifier.watch_with_initial::<FrecencyEnabled>(Value::from(true));

    // Notifying a different key should not affect the watched key.
    notifier.notify("other_key", Value::from(false));
    assert!(watch.get());
}

#[test]
fn multiple_receivers_same_key() {
    let notifier = SettingsNotifier::new();
    let w1: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(30));
    let w2: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(999));

    // w2 should join the existing channel, ignoring the new initial.
    assert_eq!(w1.get(), 30);
    assert_eq!(w2.get(), 30);

    notifier.notify(TTL, Value::from(7));
    assert_eq!(w1.get(), 7);
    assert_eq!(w2.get(), 7);
}

#[test]
fn cloned_receiver_sees_updates() {
    let notifier = SettingsNotifier::new();
    let w1: SettingsWatch<String> = notifier.watch_with_initial::<MascotMode>(Value::from("alice"));
    let w2 = w1.clone();

    notifier.notify(MascotMode::KEY, Value::from("bob"));
    assert_eq!(w1.get(), "bob");
    assert_eq!(w2.get(), "bob");
}

#[test]
fn independent_keys_do_not_interfere() {
    let notifier = SettingsNotifier::new();
    let w_a: SettingsWatch<String> = notifier.watch_with_initial::<MascotMode>(Value::from("a"));
    let w_b: SettingsWatch<String> =
        notifier.watch_with_initial::<GlobalShortcut>(Value::from("b"));

    notifier.notify(MascotMode::KEY, Value::from("c"));
    assert_eq!(w_a.get(), "c");
    assert_eq!(w_b.get(), "b");
}

#[tokio::test]
async fn changed_returns_new_value() {
    let notifier = SettingsNotifier::new();
    let mut watch: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(30));

    notifier.notify(TTL, Value::from(60));
    let result = watch.changed().await;
    assert_eq!(result, Some(60));
}

#[tokio::test]
async fn changed_returns_none_when_sender_dropped() {
    let notifier = SettingsNotifier::new();
    let mut watch: SettingsWatch<u32> =
        notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(30));

    // Drop the notifier (and with it the sender).
    drop(notifier);

    let result = watch.changed().await;
    assert_eq!(result, None);
}

#[test]
fn a_value_of_another_type_reads_as_the_default_and_warns_once() {
    let notifier = SettingsNotifier::new();
    let records = capture(|| {
        let first =
            notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from("never"));
        let second = notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::Null);
        assert_eq!((first.get(), second.get()), (30, 30));

        notifier.notify(TTL, Value::from(7));
        notifier.notify(TTL, Value::from("soon"));
        assert_eq!((first.get(), second.get()), (30, 30));
    });

    // One for the initial value and one for the notified one, whatever the
    // number of subscribers and reads.
    assert_eq!(records.len(), 2, "{records:?}");
    for (record, found) in records.iter().zip([r#""never""#, r#""soon""#]) {
        assert_eq!(record.level, log::Level::Warn);
        assert_eq!(
            record.message,
            format!(
                "Used the default of the setting {TTL}: it holds {found}, which is not of its type"
            )
        );
        assert_eq!(
            record.fields,
            [
                ("setting".to_owned(), TTL.to_owned()),
                ("found".to_owned(), found.to_owned())
            ]
        );
    }
}

#[test]
fn a_removed_key_reads_as_the_default_without_a_warning() {
    let notifier = SettingsNotifier::new();
    let watch = notifier.watch_with_initial::<WebsiteMetadataCacheTtlDays>(Value::from(7));

    let records = capture(|| notifier.notify(TTL, Value::Null));

    assert_eq!(watch.get(), 30);
    assert!(records.is_empty(), "{records:?}");
}
