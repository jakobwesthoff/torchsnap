// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Components that lack an export or declare what they cannot answer.

use super::super::*;
use super::support::*;
use crate::runtime::lane::{Event, Queued};

/// A settings page of one section that holds `item`.
fn page_of(
    item: torchsnap_base::settings::page::Item,
) -> torchsnap_base::settings::page::SettingsPage {
    torchsnap_base::settings::page::SettingsPage {
        sections: vec![torchsnap_base::settings::page::Section {
            title: None,
            items: vec![item],
        }],
    }
}

/// A warning for a background event that the component cannot take
/// names the kind of event and what identifies it.
fn warning_for_background_event(event: Event) -> Vec<String> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(Queued { event, stamp: None });
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    warnings(&collector)
}

// =========================================================
// Building and enabling a bridge
// =========================================================

/// The versioned name of an interface of the gadget package, as the
/// host's exports and error texts spell it.
fn wit_name(interface: &str) -> String {
    format!(
        "torchsnap:gadget/{interface}@{}.0",
        api::GADGET_PACKAGE_API.track()
    )
}

// =========================================================
// Missing and mistyped exports
// =========================================================

#[test]
fn a_component_that_exports_only_lifecycle_enables_and_answers_nothing_else() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

    assert!(ErasedSearch::entries(&bridge).is_empty());
    assert!(
        ErasedSearch::search(&bridge, "anything", None, SearchOrder::of_a_first_search()).is_none()
    );
    // A setting change has no listener, which is no failure.
    Gadget::setting_changed(&bridge, "key", serde_json::json!(1));
    Gadget::disable(&bridge);
}

#[test]
fn enable_refuses_a_declared_shortcut_the_component_cannot_handle() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
        manifest.shortcuts.insert(
            "open".to_owned(),
            torchsnap_gadget_manifest::ShortcutDef {
                label: "Open".to_owned(),
                default: "CmdOrCtrl+Shift+O".to_owned(),
            },
        );
    });
    let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
    assert!(
        format!("{error:#}").contains(&wit_name("gadget-events")),
        "{error:#}"
    );
    assert!(!bridge.instance_is_some());
}

#[test]
fn enable_refuses_settings_stats_or_actions_the_component_cannot_answer() {
    use torchsnap_base::settings::page::{ActionStyle, Item};
    let stats = Item::Stats {
        label: None,
        source: "counts".to_owned(),
        refresh: false,
    };
    let action = Item::Action {
        label: "Clear".to_owned(),
        description: None,
        action: "clear".to_owned(),
        style: ActionStyle::Normal,
        button: None,
        confirm: None,
        enabled_when: Vec::new(),
    };
    for item in [stats, action] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let page = page_of(item.clone());
        let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
            manifest.settings_page = Some(page);
        });
        let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
        let message = format!("{error:#}");
        assert!(
            message.contains(&wit_name("gadget-events"))
                && message.contains("settings page stats or action items"),
            "{item:?}: {message}"
        );
        assert!(!bridge.instance_is_some(), "{item:?}");
    }
}

#[test]
fn enable_takes_a_settings_page_without_stats_or_actions_without_gadget_events() {
    use torchsnap_base::settings::page::Item;
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
        manifest.settings_page = Some(page_of(Item::Note {
            text: "Nothing to set".to_owned(),
            link: None,
        }));
    });
    Gadget::enable(&bridge).expect("a note needs no export");
    Gadget::disable(&bridge);
}

#[test]
fn a_call_for_an_export_the_component_lacks_fails_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

    let execute =
        ErasedSearch::execute(&bridge, "command", None).expect_err("no gadget-events export");
    assert!(
        format!("{execute:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("gadget-events")
        )),
        "{execute:#}"
    );
    let press = Gadget::handle_shortcut(&bridge, "id", None).expect_err("no gadget-events export");
    assert!(
        format!("{press:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("gadget-events")
        )),
        "{press:#}"
    );
}

#[test]
fn a_background_event_for_a_component_without_gadget_events_warns_by_gadget_and_event() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let warned = warnings(&collector);
    let name = &bridge.slot.gadget_id;
    assert!(
        warned.iter().any(|message| message.contains(name.as_str())
            && message.contains("setting")
            && message.contains("theme")
            && message.contains("gadget-events")),
        "a warning names the gadget, the event and the missing export: {warned:?}"
    );
}

#[test]
fn a_tick_for_a_component_without_gadget_events_warns_with_its_timer_key() {
    let warned = warning_for_background_event(Event::Tick("fast".to_owned()));

    assert!(
        warned
            .iter()
            .any(|message| message.contains("timer \"fast\"")),
        "{warned:?}"
    );
}

#[test]
fn the_warning_for_a_completion_the_gadget_could_not_take_is_in_the_thread_of_its_request() {
    let rig = target_rig("minimal-gadget", true);
    let events = [
        Queued {
            event: Event::Completed(7),
            stamp: None,
        },
        Queued {
            event: Event::Completed(8),
            stamp: None,
        },
    ];

    rig.target
        .settle(&events, None, &Err("it trapped".to_owned()));

    let warned: Vec<_> = rig
        .collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.lane")
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, [request_thread(7), request_thread(8)]);
    assert!(
        !warned[0].message.contains('7') && !warned[0].message.contains('8'),
        "{}",
        warned[0].message
    );
}

#[test]
fn the_warning_for_a_failed_background_event_that_is_no_completion_is_in_no_thread() {
    let rig = target_rig("minimal-gadget", true);

    rig.target
        .settle(&[setting_event()], None, &Err("it trapped".to_owned()));

    let warned: Vec<_> = rig
        .collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.lane")
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, []);
}

#[test]
fn a_component_with_only_lifecycle_and_query_answers_searches_and_actions() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let response = ErasedSearch::search(&bridge, "ping", None, SearchOrder::of_a_first_search())
        .expect("a response");
    let GadgetResponse::Results(rows) = response else {
        panic!("rows expected");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "pong");
    assert_eq!(
        ErasedSearch::execute(&bridge, "dismiss", None).expect("runs"),
        NativeOutcome::dismiss()
    );
    assert!(ErasedSearch::execute(&bridge, "other", None).is_err());
    // A press the component's `update` has no use for answers nothing.
    assert_eq!(
        Gadget::handle_shortcut(&bridge, "id", None).expect("the press is taken"),
        NativeOutcome::none()
    );
}

#[test]
fn a_component_with_only_lifecycle_and_gadget_events_takes_a_press() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("events-only-gadget", tmp.path());

    assert_eq!(
        Gadget::handle_shortcut(&bridge, "open-settings", None).expect("the press is delivered"),
        NativeOutcome::open_settings()
    );
    assert!(Gadget::handle_shortcut(&bridge, "other", None).is_err());
    assert!(ErasedSearch::entries(&bridge).is_empty());
}

#[test]
fn a_component_without_lifecycle_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("no-lifecycle-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("lifecycle is required");

    assert!(
        format!("{error:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("lifecycle")
        )),
        "{error:#}"
    );
}

#[test]
fn an_export_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("changed-type-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("the search type differs");

    let chain = format!("{error:#}");
    assert!(
        chain.contains(&format!("type-checking export {}", wit_name("query"))),
        "{chain}"
    );
}

#[test]
fn a_lifecycle_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("changed-lifecycle-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("the enable type differs");

    let chain = format!("{error:#}");
    assert!(
        chain.contains(&format!("type-checking export {}", wit_name("lifecycle"))),
        "{chain}"
    );
    assert!(!bridge.instance_is_some());
}
