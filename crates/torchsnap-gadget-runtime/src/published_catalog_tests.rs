// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of a gadget's published catalog store.

use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use torchsnap_gadget_ui_host::model;

use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Action as UiAction, Icon, Prop, Value, ui};

use super::*;
use crate::bindings::resolve_catalog_entries_asset_icons;
use torchsnap_console::{Collector, Record};
use torchsnap_host_api::commands::types::{Action, EntryActions, EntryIcon};
use torchsnap_images::icons::ResolveAppIcon;

// ---- helpers ------------------------------------------------

fn tree(entries: &[ui::Item<&'static str>]) -> WireTree {
    model::encode_catalog(entries, |message| Ok((*message).to_owned())).tree
}

fn titled(key: &str) -> ui::Item<&'static str> {
    ui::item(key, format!("Title {key}"))
}

/// A store whose records `collector` holds and whose clock a test moves.
struct Rig {
    collector: Collector,
    clock: Arc<Mutex<Instant>>,
    catalog: PublishedCatalog,
}

impl Rig {
    fn new() -> Self {
        let collector = Collector::new(true);
        let clock = Arc::new(Mutex::new(Instant::now()));
        let catalog = PublishedCatalog::with_clock(collector.log().for_gadget("cat"), {
            let clock = Arc::clone(&clock);
            move || *clock.lock().expect("clock not poisoned")
        });
        Self {
            collector,
            clock,
            catalog,
        }
    }

    fn advance(&self, by: Duration) {
        *self.clock.lock().expect("clock not poisoned") += by;
    }

    fn publish(&self, tree: &WireTree) {
        self.catalog.replace(tree, Some(7));
    }

    /// The outcome the gadget is told of a publish.
    fn outcome_of(&self, tree: &WireTree) -> PublishOutcome {
        self.catalog.replace(tree, Some(7))
    }

    /// The list as the host reads it, with icons passed through as sent.
    fn entries(&self) -> Vec<CatalogEntry> {
        self.catalog.snapshot(|_| Vec::new()).to_vec()
    }

    fn ids(&self) -> Vec<String> {
        self.entries().into_iter().map(|entry| entry.id).collect()
    }

    fn records(&self, level: Level) -> Vec<Arc<Record>> {
        self.collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.catalog" && record.level == level)
            .collect()
    }
}

fn node(kind: &str, key: Option<&str>, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props,
        children,
    }
}

fn title(text: &str) -> Prop {
    Prop::new("title", Value::Text(text.to_owned()))
}

// ---- conversion ---------------------------------------------

#[test]
fn a_published_tree_becomes_entries_with_every_field() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        ui::item("greet", "Say Hello")
            .subtitle("Hello World WASM gadget")
            .icon(Icon::HeroIcon("hand-raised".into()))
            .keywords(["hello", "greet"])
            .primary("Run", "run")
            .secondary("Again", "again")
            .copy("copy")
            .reveal(UiAction::labeled("Show", "reveal"))
            .delete("delete")
            .open_settings("settings"),
        titled("data").icon(Icon::DataUrl("data:image/png;base64,AA==".into())),
        titled("asset").icon(Icon::AssetIcon("assets/a.svg".into())),
        titled("emoji").icon(Icon::Emoji("👋".into())),
        titled("app").icon(Icon::AppIcon("com.example.App".into())),
    ]));

    let entries = rig.entries();
    assert_eq!(entries.len(), 5);
    let greet = &entries[0];
    assert_eq!(greet.id, "greet");
    assert_eq!(greet.title, "Say Hello");
    assert_eq!(greet.subtitle.as_deref(), Some("Hello World WASM gadget"));
    assert_eq!(greet.icon, Some(EntryIcon::HeroIcon("hand-raised".into())));
    assert_eq!(greet.keywords, ["hello", "greet"]);
    assert_eq!(
        greet.actions,
        EntryActions {
            primary: Some(Action::labeled("Run", "run".to_owned())),
            secondary: Some(Action::labeled("Again", "again".to_owned())),
            copy: Some(Action::unlabeled("copy".to_owned())),
            reveal: Some(Action::labeled("Show", "reveal".to_owned())),
            delete: Some(Action::unlabeled("delete".to_owned())),
            open_settings: Some(Action::unlabeled("settings".to_owned())),
        }
    );
    let icons: Vec<Option<EntryIcon>> = entries[1..].iter().map(|e| e.icon.clone()).collect();
    assert_eq!(
        icons,
        [
            Some(EntryIcon::DataUrl("data:image/png;base64,AA==".into())),
            Some(EntryIcon::AssetIcon("assets/a.svg".into())),
            Some(EntryIcon::Emoji("👋".into())),
            Some(EntryIcon::AppIcon("com.example.App".into())),
        ]
    );
}

#[test]
fn an_accepted_publish_writes_a_debug_record_with_the_count() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a"), titled("b")]));
    let debug = rig.records(Level::Debug);
    assert_eq!(debug.len(), 1);
    assert_eq!(debug[0].message, "published 2 catalog entries");
    assert_eq!(debug[0].op, Some(7), "the record belongs to the guest call");
    assert!(rig.records(Level::Warn).is_empty());
}

#[test]
fn a_publish_replaces_the_whole_list() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a"), titled("b")]));
    rig.publish(&tree(&[titled("c")]));
    assert_eq!(rig.ids(), ["c"]);
}

#[test]
fn an_empty_tree_clears_the_list() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a")]));
    rig.publish(&tree(&[]));
    assert!(rig.ids().is_empty());
}

#[test]
fn a_store_nothing_was_published_to_is_empty() {
    assert!(Rig::new().ids().is_empty());
}

#[test]
fn score_and_highlights_of_an_item_are_dropped() {
    let rig = Rig::new();
    let scored = model::encode_results(
        &[titled("a")
            .subtitle("Sub")
            .title_highlights(vec![0, 1])
            .subtitle_highlights(vec![0])
            .scored(900)],
        |message: &&str| Ok((*message).to_owned()),
    )
    .tree;
    rig.publish(&scored);
    let from_scored = rig.entries();

    rig.publish(&tree(&[titled("a").subtitle("Sub")]));
    assert_eq!(from_scored, rig.entries());
}

// ---- refusals -----------------------------------------------

/// Publish a good list, then `refused`: the good list stays and one warn
/// record says what was refused.
fn assert_refused_keeps_the_list(refused: WireTree, rule: &str) {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a"), titled("b")]));
    rig.publish(&refused);

    assert_eq!(rig.ids(), ["a", "b"], "{rule}: the last good list stays");
    let warn = rig.records(Level::Warn);
    assert_eq!(warn.len(), 1, "{rule}: one record");
    assert!(
        warn[0]
            .message
            .starts_with("refused the catalog tree, the previous entries stay: "),
        "{}",
        warn[0].message
    );
    assert!(
        warn[0].message.contains(rule),
        "{rule}: {}",
        warn[0].message
    );
}

#[test]
fn a_tree_with_the_wrong_root_kind_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        WireTree {
            nodes: vec![node("ts.inline", Some("x"), vec![title("x")], vec![])],
            props: vec![],
        },
        "the root of a results tree is ts.results",
    );
}

#[test]
fn a_tree_with_an_orphan_node_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        WireTree {
            nodes: vec![
                node("ts.results", None, vec![], vec![]),
                node("ts.item", Some("x"), vec![title("x")], vec![]),
            ],
            props: vec![],
        },
        "not referred to by any node",
    );
}

#[test]
fn a_tree_with_a_backward_reference_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        WireTree {
            nodes: vec![
                node("ts.results", None, vec![], vec![2]),
                node("ts.item", Some("x"), vec![title("x")], vec![]),
                node("ts.item", Some("y"), vec![title("y")], vec![1]),
            ],
            props: vec![],
        },
        "which is not after it",
    );
}

#[test]
fn a_tree_over_the_node_cap_is_refused_and_the_list_stays() {
    let mut nodes = vec![node("ts.results", None, vec![], (1..=2_000).collect())];
    nodes.extend(
        (0..2_000).map(|i| node("ts.item", Some(&format!("k{i}")), vec![title("x")], vec![])),
    );
    assert_refused_keeps_the_list(
        WireTree {
            nodes,
            props: vec![],
        },
        "2001 nodes, the limit is 2000",
    );
}

#[test]
fn refusal_records_are_limited_to_one_per_second() {
    let rig = Rig::new();
    let refused = WireTree {
        nodes: vec![],
        props: vec![],
    };
    rig.publish(&refused);
    rig.advance(Duration::from_millis(400));
    rig.publish(&refused);
    rig.advance(Duration::from_millis(400));
    rig.publish(&refused);
    assert_eq!(rig.records(Level::Warn).len(), 1, "three inside one second");

    rig.advance(Duration::from_millis(300));
    rig.publish(&refused);
    assert_eq!(rig.records(Level::Warn).len(), 2, "one after the second");
}

// ---- repairs ------------------------------------------------

#[test]
fn data_rules_repair_the_tree_and_keep_the_other_entries() {
    let rig = Rig::new();
    let items = [
        titled("a"),
        titled("a"),
        ui::item("blank", " "),
        titled("big").primary("Go", "big"),
        titled("b"),
    ];
    // The command of `big` is one byte over the action cap.
    let encoded = model::encode_catalog(&items, |message| {
        Ok(match *message {
            "big" => "x".repeat(4_097),
            other => other.to_owned(),
        })
    });
    rig.publish(&encoded.tree);

    assert_eq!(rig.ids(), ["a", "b"]);
    let warn = rig.records(Level::Warn);
    assert_eq!(warn.len(), 1, "one repair record");
    assert!(
        warn[0].message.starts_with("repaired the catalog tree: "),
        "{}",
        warn[0].message
    );
    assert!(
        warn[0].message.contains("used by an earlier row"),
        "{}",
        warn[0].message
    );
}

#[test]
fn a_catalog_over_the_item_cap_is_cut_to_512_entries() {
    let rig = Rig::new();
    let items: Vec<_> = (0..513).map(|i| titled(&format!("k{i:03}"))).collect();
    rig.publish(&tree(&items));
    let ids = rig.ids();
    assert_eq!(ids.len(), 512);
    assert_eq!(ids.last().map(String::as_str), Some("k511"));
}

#[test]
fn repair_records_are_limited_to_one_per_second() {
    let rig = Rig::new();
    let repaired = tree(&[titled("a"), titled("a")]);
    rig.publish(&repaired);
    rig.publish(&repaired);
    assert_eq!(rig.records(Level::Warn).len(), 1);
    rig.advance(Duration::from_secs(1));
    rig.publish(&repaired);
    assert_eq!(rig.records(Level::Warn).len(), 2);
}

// ---- icons --------------------------------------------------

struct Resolver(Option<&'static str>);

impl ResolveAppIcon for Resolver {
    fn resolve(&self, _gadget_id: &str, _identifier: &str) -> Option<String> {
        self.0.map(str::to_owned)
    }
}

fn through_the_gate(resolver: &Resolver) -> impl FnOnce(&mut [CatalogEntry]) -> Vec<String> + '_ {
    move |entries| resolve_catalog_entries_asset_icons(entries, "cat", Some(resolver))
}

#[test]
fn icons_pass_the_asset_gate_when_the_list_is_read() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("parent").icon(Icon::AssetIcon("../x".into())),
        titled("abs").icon(Icon::AssetIcon("/abs".into())),
        titled("win").icon(Icon::AssetIcon("C:\\x".into())),
        titled("rel").icon(Icon::AssetIcon("assets/a.svg".into())),
        titled("app").icon(Icon::AppIcon("com.example.App".into())),
    ]));

    let resolver = Resolver(Some("/cache/app.webp"));
    let entries = rig.catalog.snapshot(through_the_gate(&resolver));

    let icons: Vec<Option<EntryIcon>> = entries.iter().map(|e| e.icon.clone()).collect();
    assert_eq!(
        icons,
        [
            None,
            None,
            None,
            Some(EntryIcon::AssetIcon(
                "torchsnap-gadget://localhost/cat/assets/a.svg".into()
            )),
            Some(EntryIcon::AssetIcon("/cache/app.webp".into())),
        ]
    );
    assert_eq!(rig.ids().len(), 5, "an entry whose icon is dropped stays");
    assert_eq!(
        rig.records(Level::Warn).len(),
        3,
        "one warning per dropped icon"
    );
}

#[test]
fn an_app_icon_that_does_not_resolve_is_dropped_with_a_warning() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("app").icon(Icon::AppIcon("com.example.App".into()))
    ]));
    let resolver = Resolver(None);
    let entries = rig.catalog.snapshot(through_the_gate(&resolver));
    assert_eq!(entries[0].icon, None);
    assert_eq!(rig.records(Level::Warn).len(), 1);
}

#[test]
fn icons_are_resolved_once_per_published_list() {
    let rig = Rig::new();
    let calls = Cell::new(0);
    let counting = || {
        |_: &mut [CatalogEntry]| {
            calls.set(calls.get() + 1);
            Vec::new()
        }
    };
    rig.publish(&tree(&[titled("a")]));
    assert_eq!(calls.get(), 0, "a publish resolves nothing");

    rig.catalog.snapshot(counting());
    rig.catalog.snapshot(counting());
    assert_eq!(calls.get(), 1, "two reads of one list resolve once");

    rig.publish(&tree(&[titled("b")]));
    let entries = rig.catalog.snapshot(counting());
    assert_eq!(calls.get(), 2, "a new list is resolved again");
    assert_eq!(entries[0].id, "b");
}

/// Answers no path on its first call and `path` on every later one, as an
/// icon cache that could not extract an icon the first time does.
struct MissesOnce {
    calls: Mutex<u32>,
    path: &'static str,
}

impl ResolveAppIcon for MissesOnce {
    fn resolve(&self, _gadget_id: &str, _identifier: &str) -> Option<String> {
        let mut calls = self.calls.lock().expect("not poisoned");
        *calls += 1;
        (*calls > 1).then(|| self.path.to_owned())
    }
}

#[test]
fn an_app_icon_that_did_not_resolve_is_resolved_again_at_the_next_read() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("app").icon(Icon::AppIcon("com.example.App".into()))
    ]));
    let resolver = MissesOnce {
        calls: Mutex::new(0),
        path: "/cache/app.webp",
    };
    let gate = |entries: &mut [CatalogEntry]| {
        resolve_catalog_entries_asset_icons(entries, "cat", Some(&resolver))
    };

    let first = rig.catalog.snapshot(gate);
    assert_eq!(first[0].icon, None, "the first read misses");
    let second = rig.catalog.snapshot(gate);

    assert_eq!(
        second[0].icon,
        Some(EntryIcon::AssetIcon("/cache/app.webp".into())),
        "the list with the missed icon was not kept"
    );
    assert_eq!(
        rig.records(Level::Warn).len(),
        1,
        "the warning of the miss is written once per list"
    );
    let third = rig
        .catalog
        .snapshot(|_| panic!("a list whose icons all resolved is kept"));
    assert_eq!(third[0].icon, second[0].icon);
}

#[test]
fn the_warnings_of_a_list_are_written_once() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("abs").icon(Icon::AssetIcon("/abs".into()))]));
    let resolver = Resolver(None);
    rig.catalog.snapshot(through_the_gate(&resolver));
    rig.catalog.snapshot(through_the_gate(&resolver));
    assert_eq!(rig.records(Level::Warn).len(), 1);
}

#[test]
fn a_list_resolved_while_a_publish_came_in_is_not_kept_for_the_new_one() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("old")]));
    let read = rig.catalog.snapshot(|_| {
        rig.publish(&tree(&[titled("new")]));
        Vec::new()
    });
    assert_eq!(
        read[0].id, "old",
        "the read answers the list it started with"
    );
    assert_eq!(rig.ids(), ["new"], "the next read sees the new list");
}

// ---- lifetimes ----------------------------------------------

#[test]
fn a_list_taken_before_a_publish_stays_as_it_was() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a")]));
    let before = rig.catalog.snapshot(|_| Vec::new());
    rig.publish(&tree(&[titled("b"), titled("c")]));
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].id, "a");
}

/// The import publishes through the store's clone of the catalog and the
/// host reads through the instance's, so both must be one store.
#[test]
fn a_publish_through_one_handle_is_read_through_the_other() {
    let rig = Rig::new();
    let catalog = Arc::new(rig.catalog);
    let in_the_store = Arc::clone(&catalog);

    in_the_store.replace(&tree(&[titled("a")]), None);

    let read = catalog.snapshot(|_| Vec::new());
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, "a");
}

#[test]
fn an_accepted_publish_says_so_and_cuts_nothing() {
    let rig = Rig::new();
    let outcome = rig.outcome_of(&tree(&[titled("a"), titled("b")]));
    assert_eq!(
        outcome,
        PublishOutcome {
            accepted: true,
            cut: 0,
            reason: None
        }
    );
}

#[test]
fn a_catalog_over_the_cap_reports_how_many_items_it_cut() {
    let rig = Rig::new();
    let items: Vec<_> = (0..515).map(|i| titled(&format!("k{i:03}"))).collect();
    let outcome = rig.outcome_of(&tree(&items));
    assert!(outcome.accepted);
    assert_eq!(outcome.cut, 3);
    assert_eq!(rig.ids().len(), 512);
}

#[test]
fn a_refused_publish_says_why_and_keeps_the_previous_entries() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a")]));
    let mut broken = tree(&[titled("b")]);
    broken.nodes[0].kind = "ts.stack".into();

    let outcome = rig.outcome_of(&broken);

    assert!(!outcome.accepted);
    assert_eq!(outcome.cut, 0);
    assert!(outcome.reason.is_some_and(|reason| !reason.is_empty()));
    assert_eq!(rig.ids(), ["a"]);
}
