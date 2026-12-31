// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searches and the published catalog.

use super::super::*;
use super::support::*;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;

/// Two searches of a gadget that may show an inline view, made in the
/// orders `first` and `second`: `first` registers with the instance,
/// then `second`, while the test holds the store, so both wait for it
/// when they are not skipped at once. The answers of both.
fn two_searches_in_order(
    first: SearchOrder,
    second: SearchOrder,
) -> (Option<GadgetResponse>, Option<GadgetResponse>) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, probe) = probed(bridge_with_manifest_extra(
        "[permissions]\ninline-view = true\n",
        tmp.path(),
    ));
    let bridge = Arc::new(bridge);
    Gadget::enable(&*bridge).expect("enables");
    let instance = bridge.slot.current_instance().expect("the gadget runs");
    let (registered_tx, registered) = std::sync::mpsc::channel();
    let registered_tx = Mutex::new(registered_tx);
    *probe.search_registered.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            registered_tx.lock().expect("not poisoned").send(()),
            "the test listens until both searches registered",
        );
    }));
    let wait = std::time::Duration::from_secs(10);
    let search = |order: SearchOrder| {
        let bridge = Arc::clone(&bridge);
        std::thread::spawn(move || Gadget::search(&*bridge, "q", None, order))
    };

    let store = instance.store.lock().expect("store not poisoned");
    let first = search(first);
    registered
        .recv_timeout(wait)
        .expect("the first search registers");
    let second = search(second);
    registered
        .recv_timeout(wait)
        .expect("the second search registers");
    drop(store);

    let first = first.join().expect("the first search does not panic");
    let second = second.join().expect("the second search does not panic");
    bridge.disable();
    (first, second)
}

/// The orders of three searches of the host, oldest first: two of one
/// generation, then the keystroke search of the next one.
fn three_host_orders() -> [SearchOrder; 3] {
    let earlier =
        torchsnap_gadget_services::host_api::search_order::SearchGeneration::default().next();
    let later = earlier.next();
    [
        SearchOrder {
            generation: earlier,
            sequence: 1,
        },
        SearchOrder {
            generation: earlier,
            sequence: 2,
        },
        SearchOrder {
            generation: later,
            sequence: 0,
        },
    ]
}

// =========================================================
// The published catalog
// =========================================================

/// The ids of the entries `bridge` answers the catalog search with.
fn catalog_ids(bridge: &WasmGadgetBridge) -> Vec<String> {
    Gadget::entries(bridge)
        .iter()
        .map(|entry| entry.id.as_str().to_owned())
        .collect()
}

fn catalog_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let (bridge, collector, _probe) = catalog_bridge_probed(tmp);
    (bridge, collector)
}

fn catalog_records(collector: &torchsnap_base::console::Collector, level: Level) -> Vec<String> {
    collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.catalog" && record.level == level)
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn the_catalog_published_at_enable_is_the_list_the_host_matches() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    let entries = Gadget::entries(&bridge);

    assert_eq!(entries.len(), 1);
    let greet = &entries[0];
    assert_eq!(greet.id, "greet");
    assert_eq!(greet.title, "Say Hello");
    assert_eq!(greet.subtitle.as_deref(), Some("Hello World WASM gadget"));
    assert_eq!(greet.icon, Some(EntryIcon::Hero("hand-raised".into())));
    assert_eq!(greet.keywords, ["hello", "greet", "test"]);
    assert_eq!(
        greet.actions.primary,
        Some(torchsnap_ui_kit::Action::labeled(
            "Run",
            "\"Greet\"".to_owned()
        ))
    );
    bridge.disable();
}

#[test]
fn every_catalog_search_reads_the_one_list_the_gadget_published() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    let first = Gadget::entries(&bridge);

    assert!(Arc::ptr_eq(&first, &Gadget::entries(&bridge)));
    bridge.disable();
}

/// Counts how often it hears that a catalog changed.
#[derive(Default)]
struct CatalogListener(std::sync::atomic::AtomicUsize);

impl torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink for CatalogListener {
    fn apply(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        _: Vec<torchsnap_gadget_ui::Effect>,
    ) {
    }

    fn catalog_changed(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The instance every start builds hands its catalog the host's sink
/// before the guest publishes.
#[test]
fn the_catalog_published_at_enable_is_announced_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let listener = Arc::new(CatalogListener::default());
    let effects = Arc::clone(&listener);
    let (bridge, _collector, _probe) =
        catalog_bridge_linked(tmp.path(), |links| HostLinks { effects, ..links });

    let announced = || listener.0.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(announced(), 1);
    bridge.disable();
    assert_eq!(announced(), 1, "a turn-off announces nothing");
    bridge.enable().expect("the fixture enables again");
    assert_eq!(announced(), 2);
    bridge.disable();
}

#[test]
fn a_gadget_that_does_not_run_has_no_catalog() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.disable();

    assert!(Gadget::entries(&bridge).is_empty());
}

#[test]
fn the_catalog_answers_while_a_start_builds_its_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, probe) = catalog_bridge_probed(tmp.path());
    bridge.disable();
    let (entered, building) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    *probe.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            entered.send(()),
            "the test may have stopped listening",
        );
        torchsnap_base::best_effort::discard(
            released.lock().expect("not poisoned").recv(),
            "a test that failed drops the release",
        );
    }));
    let bridge = Arc::new(bridge);
    let starting = Arc::clone(&bridge);
    let start = std::thread::spawn(move || Gadget::enable(&*starting));
    building
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start builds an instance");
    let asking = Arc::clone(&bridge);

    let listed = answers_within_three_seconds(move || Gadget::entries(&*asking));

    assert!(listed.is_empty(), "no instance is in the slot yet");
    release.send(()).expect("the start waits");
    start
        .join()
        .expect("the start does not panic")
        .expect("enables");
    assert_eq!(catalog_ids(&bridge), ["greet"]);
    bridge.disable();
}

#[test]
fn a_publish_from_search_replaces_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    assert!(
        bridge
            .search("replace", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert_eq!(catalog_ids(&bridge), ["replaced"]);
    bridge.disable();
}

#[test]
fn a_publish_from_an_update_replaces_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    bridge.setting_changed("publish_key", serde_json::json!("b"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    assert_eq!(catalog_ids(&bridge), ["b"]);
    bridge.disable();
}

#[test]
fn an_empty_publish_clears_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.search("clear", None, SearchOrder::of_a_first_search());

    assert!(catalog_ids(&bridge).is_empty());
    bridge.disable();
}

#[test]
fn a_refused_publish_keeps_the_list_and_the_gadget_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = catalog_bridge(tmp.path());

    bridge.search("refuse", None, SearchOrder::of_a_first_search());

    assert_eq!(catalog_ids(&bridge), ["greet"]);
    let warnings = catalog_records(&collector, Level::Warn);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("catalog.items"), "{}", warnings[0]);
    assert!(bridge.instance_is_some(), "a refusal is no crash");
    bridge.disable();
}

/// Pins that of 100 publishes in one call the last is the list the host
/// keeps.
#[test]
fn a_flood_of_publishes_ends_with_the_last_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.search("flood", None, SearchOrder::of_a_first_search());

    assert_eq!(catalog_ids(&bridge), ["flood-99"]);
    assert!(bridge.instance_is_some(), "the call ended inside its limit");
    bridge.disable();
}

#[test]
fn a_disable_drops_the_list_and_the_next_enable_publishes_again() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    bridge.search("replace", None, SearchOrder::of_a_first_search());

    bridge.disable();
    assert!(
        catalog_ids(&bridge).is_empty(),
        "a stopped gadget has no list"
    );

    Gadget::enable(&bridge).expect("enables again");
    assert_eq!(
        catalog_ids(&bridge),
        ["greet"],
        "the new instance published"
    );
    bridge.disable();
}

#[test]
fn a_crash_drops_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _probe) = catalog_bridge_linked(tmp.path(), |links| HostLinks {
        crash_hook: Arc::new(|_cause, _op| true),
        ..links
    });
    assert_eq!(catalog_ids(&bridge), ["greet"]);

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(!bridge.instance_is_some(), "the trap took the instance");
    assert!(catalog_ids(&bridge).is_empty());
}

#[test]
fn a_publish_into_a_replaced_instance_does_not_reach_the_new_one() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    let old = bridge.current_instance().expect("an instance");
    bridge.disable();
    Gadget::enable(&bridge).expect("enables again");

    old.with_state_mut(|state| {
        let catalog = std::sync::Arc::clone(&state.published);
        catalog.replace(
            &torchsnap_gadget_ui_host::model::encode_catalog::<&str>(
                &[torchsnap_gadget_ui::ui::item("late", "Late")],
                |m| Ok((*m).to_owned()),
            )
            .tree,
            None,
        );
    });

    assert_eq!(catalog_ids(&bridge), ["greet"]);
    bridge.disable();
}

// =========================================================
// Searches
// =========================================================

#[test]
fn a_query_receives_its_request_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let response = Gadget::search(
        &bridge,
        "echo",
        Some("zz:"),
        SearchOrder::of_a_first_search(),
    )
    .expect("a response");
    let GadgetResponse::Results(rows) = response else {
        panic!("rows expected");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "echo|zz:");
}

#[test]
fn may_offer_inline_follows_the_inline_view_permission() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let permitted = bridge_with_manifest_extra("[permissions]\ninline-view = true\n", tmp.path());
    let plain = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

    assert!(Gadget::may_offer_inline(&permitted));
    assert!(!Gadget::may_offer_inline(&plain));
}

#[test]
fn a_gadget_answers_the_root_query_unless_its_manifest_leaves_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let plain = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let leaves = bridge_with_manifest_extra("[query]\nroot = false\n", tmp.path());
    let stays = bridge_with_manifest_extra("[query]\nroot = true\n", tmp.path());

    assert!(Gadget::answers_root_query(&plain), "a missing table asks");
    assert!(Gadget::answers_root_query(&stays));
    assert!(!Gadget::answers_root_query(&leaves));
}

/// A search that a newer one overtook while it waited for the store was
/// not asked. For a gadget that may show an inline view, an answer
/// without one would take the view on screen back.
#[test]
fn an_overtaken_search_of_an_inline_gadget_answers_nothing() {
    let [older, _, newer] = three_host_orders();

    let (first, second) = two_searches_in_order(older, newer);

    assert!(first.is_none(), "the overtaken search answered {first:?}");
    assert!(answered(&second), "{second:?}");
}

/// A search of an older generation that reaches the gadget after a
/// newer one, as one a stale fan-out or refresh still makes, is the
/// one skipped.
#[test]
fn a_search_of_an_older_generation_that_comes_later_answers_nothing() {
    let [older, _, newer] = three_host_orders();

    let (first, second) = two_searches_in_order(newer, older);

    assert!(answered(&first), "the newer search answered {first:?}");
    assert!(second.is_none(), "the older search answered {second:?}");
}

#[test]
fn of_two_refreshes_of_one_generation_the_later_one_answers() {
    let [earlier, later, _] = three_host_orders();

    let (first, second) = two_searches_in_order(later, earlier);

    assert!(answered(&first), "the later refresh answered {first:?}");
    assert!(second.is_none(), "the earlier refresh answered {second:?}");
}
