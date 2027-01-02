// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of a gadget's published catalog store.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_ui_host::model;
use torchsnap_ui_kit::Actions;

use torchsnap_gadget_ui::Effect;
use torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::{Action as UiAction, Icon};

use super::*;
use crate::bindings::{IconGrants, accept_catalog_icons};
use crate::test_trees::cached_icon;
use torchsnap_base::console::{Collector, Record};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::entry_icon::{EntryIcon, GadgetAssetPath};
use torchsnap_gadget_services::host_api::gadget_contract::{GadgetEffectSink, UserStamp};
use torchsnap_gadget_services::images::icons::{CachedIcon, ResolveAppIcon};

// ---- helpers ------------------------------------------------

/// Counts how often it hears that a catalog changed.
#[derive(Default)]
struct Heard(AtomicUsize);

impl GadgetEffectSink for Heard {
    fn apply(&self, _: &GadgetId, _: Option<UserStamp>, _: Vec<Effect>) {}

    fn catalog_changed(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn tree(entries: &[ui::Item<&'static str>]) -> TreeJson {
    model::encode_catalog(entries, |message| Ok((*message).to_owned())).tree
}

fn titled(key: &str) -> ui::Item<&'static str> {
    ui::item(key, format!("Title {key}"))
}

/// A store whose records `collector` holds.
struct Rig {
    collector: Collector,
    catalog: PublishedCatalog,
}

impl Rig {
    fn new() -> Self {
        let collector = Collector::new(true);
        let catalog = PublishedCatalog::unheard(collector.log().for_gadget("cat"));
        Self { collector, catalog }
    }

    fn publish(&self, tree: &TreeJson) {
        self.catalog.replace(tree, Some(7));
    }

    /// The outcome the gadget is told of a publish.
    fn outcome_of(&self, tree: &TreeJson) -> PublishOutcome {
        self.catalog.replace(tree, Some(7))
    }

    /// The published list, with its icons as the gadget sent them.
    fn entries(&self) -> Vec<SentEntry> {
        let state = self.catalog.state.read().expect("not poisoned");
        state.raw.to_vec()
    }

    fn ids(&self) -> Vec<String> {
        self.catalog
            .snapshot(without_icons)
            .iter()
            .map(|entry| entry.id.to_string())
            .collect()
    }

    fn records(&self, level: Level) -> Vec<Arc<Record>> {
        self.collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.catalog" && record.level == level)
            .collect()
    }
}

/// A read that keeps no icon and warns of nothing, for tests that are not
/// about icons.
fn without_icons(entries: &[SentEntry]) -> (Vec<CatalogEntry>, Vec<String>) {
    let entries = entries.iter().cloned();
    let entries = entries.map(|entry| entry.and_then_icon(|_| None));
    (entries.collect(), Vec::new())
}

// ---- conversion ---------------------------------------------

#[test]
fn a_published_tree_becomes_entries_with_every_field() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        ui::item("greet", "Say Hello")
            .subtitle("Hello World WASM gadget")
            .icon(Icon::Hero("hand-raised".into()))
            .keywords(["hello", "greet"])
            .primary("Run", "run")
            .secondary("Again", "again")
            .copy("copy")
            .reveal(UiAction::labeled("Show", "reveal"))
            .delete("delete")
            .open_settings("settings"),
        titled("data").icon(Icon::Data("data:image/png;base64,AA==".into())),
        titled("asset").icon(Icon::Asset("assets/a.svg".into())),
        titled("emoji").icon(Icon::Emoji("👋".into())),
        titled("app").icon(Icon::App("com.example.App".into())),
    ]));

    let entries = rig.entries();
    assert_eq!(entries.len(), 5);
    let greet = &entries[0];
    assert_eq!(greet.id, "greet");
    assert_eq!(greet.title, "Say Hello");
    assert_eq!(greet.subtitle.as_deref(), Some("Hello World WASM gadget"));
    assert_eq!(greet.icon, Some(Icon::Hero("hand-raised".into())));
    assert_eq!(greet.keywords, ["hello", "greet"]);
    assert_eq!(
        greet.actions,
        Actions::new()
            .primary("Run", "run".to_owned())
            .secondary("Again", "again".to_owned())
            .copy("copy".to_owned())
            .reveal(UiAction::labeled("Show", "reveal".to_owned()))
            .delete("delete".to_owned())
            .open_settings("settings".to_owned())
    );
    let icons: Vec<Option<Icon>> = entries[1..].iter().map(|e| e.icon.clone()).collect();
    assert_eq!(
        icons,
        [
            Some(Icon::Data("data:image/png;base64,AA==".into())),
            Some(Icon::Asset("assets/a.svg".into())),
            Some(Icon::Emoji("👋".into())),
            Some(Icon::App("com.example.App".into())),
        ]
    );
}

#[test]
fn an_accepted_publish_writes_a_debug_record_with_the_count() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a"), titled("b")]));
    let debug = rig.records(Level::Debug);
    assert_eq!(debug.len(), 1);
    assert_eq!(debug[0].message, "Published 2 catalog entries");
    assert_eq!(
        debug[0].fields,
        [("entries".to_owned(), torchsnap_base::console::Value::Int(2))]
    );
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

// ---- text ---------------------------------------------------

/// The row builder a gadget publishes with cleans its texts, so a title
/// from data passes the check the host makes of a sent tree.
#[test]
fn a_title_with_control_characters_or_line_breaks_arrives_clean() {
    let rig = Rig::new();

    rig.publish(&tree(&[ui::item("a", "one\ntwo\u{0}three")]));

    assert_eq!(rig.entries()[0].title, "onetwothree");
}

// ---- refusals -----------------------------------------------

/// Publish a good list, then `refused`: the good list stays and one warn
/// record says what was refused.
fn assert_refused_keeps_the_list(refused: TreeJson, rule: &str) {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a"), titled("b")]));
    assert_refused_keeps_the_list_of(&rig, &refused, rule);
    assert_eq!(rig.ids(), ["a", "b"], "{rule}: the last good list stays");
}

/// Publish `refused` to `rig`: its one new warn record says what was
/// refused.
fn assert_refused_keeps_the_list_of(rig: &Rig, refused: &TreeJson, rule: &str) {
    let before = rig.records(Level::Warn).len();
    rig.publish(refused);

    let warn = rig.records(Level::Warn);
    assert_eq!(warn.len(), before + 1, "{rule}: one record");
    let warn = &warn[before..];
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
fn a_sent_title_that_is_no_clean_line_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        TreeJson::from_json(r#"{"items":[{"item":{"key":"a","title":"one\ntwo"}}]}"#),
        "catalog.items[0].item.title",
    );
}

#[test]
fn a_tree_of_the_wrong_shape_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        TreeJson::from_json(r#"{"items":5}"#),
        "catalog.items: invalid type",
    );
}

#[test]
fn a_row_without_a_key_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(
        TreeJson::from_json(r#"{"items":[{"item":{"title":"x"}}]}"#),
        "missing field `key`",
    );
}

#[test]
fn text_that_is_no_json_is_refused_and_the_list_stays() {
    assert_refused_keeps_the_list(TreeJson::from_json("{"), "catalog: ");
}

#[test]
fn a_tree_over_the_node_cap_is_refused_and_the_list_stays() {
    let rows: Vec<String> = (0..2 * MAX_CATALOG_ENTRIES)
        .map(|i| format!(r#"{{"item":{{"key":"k{i}","title":"x"}}}}"#))
        .collect();
    assert_refused_keeps_the_list(
        TreeJson::from_json(format!(r#"{{"items":[{}]}}"#, rows.join(","))),
        "40001 nodes, the limit is 40000",
    );
}

/// The JSON of a catalog of `count` entries keyed `k000`, `k001` and so on.
fn catalog_json(count: usize) -> TreeJson {
    let rows: Vec<String> = (0..count)
        .map(|i| format!(r#"{{"item":{{"key":"k{i:03}","title":"x"}}}}"#))
        .collect();
    TreeJson::from_json(format!(r#"{{"items":[{}]}}"#, rows.join(",")))
}

#[test]
fn a_catalog_of_the_most_entries_is_kept_and_one_more_is_refused() {
    let rig = Rig::new();
    rig.publish(&catalog_json(MAX_CATALOG_ENTRIES));
    assert_eq!(rig.ids().len(), MAX_CATALOG_ENTRIES);

    assert_refused_keeps_the_list_of(
        &rig,
        &catalog_json(MAX_CATALOG_ENTRIES + 1),
        "20001 rows, the limit is 20000",
    );
    assert_eq!(rig.ids().len(), MAX_CATALOG_ENTRIES);
}

#[test]
fn a_row_that_breaks_a_rule_refuses_the_whole_catalog_and_the_list_stays() {
    let encode = |items: &[ui::Item<&'static str>]| {
        model::encode_catalog(items, |message| {
            Ok(match *message {
                "big" => "x".repeat(4_097),
                other => other.to_owned(),
            })
        })
        .tree
    };
    let cases = [
        (
            encode(&[titled("a"), titled("a")]),
            "used by an earlier row",
        ),
        (
            encode(&[titled("a"), ui::item("blank", " ")]),
            "needs a title",
        ),
        // The command of `big` is one byte over the action cap.
        (
            encode(&[titled("a"), titled("big").primary("Go", "big")]),
            "an action command is over 4096 bytes",
        ),
        (
            TreeJson::from_json(r#"{"items":[{"item":{"key":"a","title":"x\u0007"}}]}"#),
            "catalog.items[0].item.title",
        ),
    ];
    for (refused, rule) in cases {
        assert_refused_keeps_the_list(refused, rule);
    }
}

// ---- icons --------------------------------------------------

struct Resolver(Option<CachedIcon>);

impl ResolveAppIcon for Resolver {
    fn resolve(&self, _gadget_id: &GadgetId, _identifier: &str) -> Option<CachedIcon> {
        self.0.clone()
    }
}

fn through_the_gate(
    resolver: &dyn ResolveAppIcon,
) -> impl FnOnce(&[SentEntry]) -> (Vec<CatalogEntry>, Vec<String>) + '_ {
    move |entries| {
        let cat = gid("cat");
        let grants = IconGrants {
            gadget: &cat,
            launchables: None,
            app_icons: Some(resolver),
            favicons: false,
        };
        accept_catalog_icons(entries, &grants)
    }
}

#[test]
fn icons_pass_the_asset_gate_when_the_list_is_read() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("parent").icon(Icon::Asset("../x".into())),
        titled("abs").icon(Icon::Asset("/abs".into())),
        titled("win").icon(Icon::Asset("C:\\x".into())),
        titled("rel").icon(Icon::Asset("assets/a.svg".into())),
        titled("app").icon(Icon::App("com.example.App".into())),
    ]));

    let dir = tempfile::tempdir().expect("a temp dir");
    let cached = cached_icon(dir.path(), "app");
    let resolver = Resolver(Some(cached.clone()));
    let entries = rig.catalog.snapshot(through_the_gate(&resolver));

    let icons: Vec<Option<EntryIcon>> = entries.iter().map(|e| e.icon.clone()).collect();
    assert_eq!(
        icons,
        [
            None,
            None,
            None,
            Some(EntryIcon::GadgetFile {
                gadget: gid("cat"),
                path: GadgetAssetPath::parse("assets/a.svg").expect("a relative path"),
            }),
            Some(EntryIcon::Cached(cached)),
        ]
    );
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
        titled("app").icon(Icon::App("com.example.App".into()))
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
        |entries: &[SentEntry]| {
            calls.set(calls.get() + 1);
            without_icons(entries)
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

/// Answers no file on its first call and `icon` on every later one, as an
/// icon cache that could not extract an icon the first time does.
struct MissesOnce {
    calls: Mutex<u32>,
    icon: CachedIcon,
}

impl ResolveAppIcon for MissesOnce {
    fn resolve(&self, _gadget_id: &GadgetId, _identifier: &str) -> Option<CachedIcon> {
        let mut calls = self.calls.lock().expect("not poisoned");
        *calls += 1;
        (*calls > 1).then(|| self.icon.clone())
    }
}

#[test]
fn an_app_icon_that_did_not_resolve_is_resolved_again_at_the_next_read() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("app").icon(Icon::App("com.example.App".into()))
    ]));
    let dir = tempfile::tempdir().expect("a temp dir");
    let cached = cached_icon(dir.path(), "app");
    let resolver = MissesOnce {
        calls: Mutex::new(0),
        icon: cached.clone(),
    };
    let gate = |entries: &[SentEntry]| through_the_gate(&resolver)(entries);

    let first = rig.catalog.snapshot(gate);
    assert_eq!(first[0].icon, None, "the first read misses");
    let second = rig.catalog.snapshot(gate);

    assert_eq!(
        second[0].icon,
        Some(EntryIcon::Cached(cached)),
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
fn a_read_after_a_miss_asks_only_for_the_missing_icons_and_keeps_the_list() {
    let rig = Rig::new();
    rig.publish(&tree(&[
        titled("plain"),
        titled("app").icon(Icon::App("com.example.App".into())),
        titled("emoji").icon(Icon::Emoji("👋".into())),
    ]));
    let first = rig.catalog.snapshot(without_icons);

    let asked = |entries: &[SentEntry]| {
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["app"]);
        without_icons(entries)
    };
    let second = rig.catalog.snapshot(asked);

    assert!(Arc::ptr_eq(&first, &second), "nothing appeared");
}

#[test]
fn the_warnings_of_a_list_are_written_once() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("abs").icon(Icon::Asset("/abs".into()))]));
    let resolver = Resolver(None);
    rig.catalog.snapshot(through_the_gate(&resolver));
    rig.catalog.snapshot(through_the_gate(&resolver));
    assert_eq!(rig.records(Level::Warn).len(), 1);
}

#[test]
fn a_list_resolved_while_a_publish_came_in_is_not_kept_for_the_new_one() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("old")]));
    let read = rig.catalog.snapshot(|entries| {
        rig.publish(&tree(&[titled("new")]));
        without_icons(entries)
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
    let before = rig.catalog.snapshot(without_icons);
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

    let read = catalog.snapshot(without_icons);
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, "a");
}

#[test]
fn an_accepted_publish_says_so() {
    let rig = Rig::new();
    let outcome = rig.outcome_of(&tree(&[titled("a"), titled("b")]));
    assert_eq!(
        outcome,
        PublishOutcome {
            accepted: true,
            reason: None
        }
    );
}

#[test]
fn a_catalog_over_the_cap_is_refused_and_says_so() {
    let rig = Rig::new();
    let outcome = rig.outcome_of(&catalog_json(MAX_CATALOG_ENTRIES + 3));
    assert!(!outcome.accepted);
    assert!(
        outcome
            .reason
            .is_some_and(|reason| reason.contains("20003 rows, the limit is 20000"))
    );
    assert!(rig.ids().is_empty());
}

#[test]
fn a_refused_publish_says_why_and_keeps_the_previous_entries() {
    let rig = Rig::new();
    rig.publish(&tree(&[titled("a")]));
    let broken = TreeJson::from_json(tree(&[titled("b")]).as_str().replace("\"key\"", "\"kee\""));

    let outcome = rig.outcome_of(&broken);

    assert!(!outcome.accepted);
    assert!(outcome.reason.is_some_and(|reason| !reason.is_empty()));
    assert_eq!(rig.ids(), ["a"]);
}

#[test]
fn a_taken_list_is_announced_and_a_refused_one_is_not() {
    let mut rig = Rig::new();
    let heard = Arc::new(Heard::default());
    rig.catalog = PublishedCatalog::new(
        rig.collector.log().for_gadget("cat"),
        Arc::clone(&heard) as Arc<dyn GadgetEffectSink>,
    );

    rig.publish(&tree(&[titled("a")]));
    rig.publish(&catalog_json(MAX_CATALOG_ENTRIES + 1));

    assert_eq!(heard.0.load(Ordering::SeqCst), 1);
}

#[test]
fn a_list_with_a_launchable_icon_still_a_glyph_is_read_again() {
    let rig = Rig::new();
    let icon = Icon::Launchable(torchsnap_ui_kit::LaunchableIcon::new("ab"));
    rig.publish(&tree(&[titled("a").icon(icon)]));
    let reads = Cell::new(0);
    let read = |drawn: EntryIcon| {
        let reads = &reads;
        rig.catalog.snapshot(move |sent| {
            reads.set(reads.get() + 1);
            let entries = sent.iter().cloned();
            let entries = entries.map(|entry| entry.and_then_icon(|_| Some(drawn.clone())));
            (entries.collect(), Vec::new())
        })
    };

    let dir = tempfile::tempdir().expect("a temp dir");
    let picture = EntryIcon::Cached(cached_icon(dir.path(), "ab"));
    read(EntryIcon::Hero("cog-6-tooth".into()));
    read(picture.clone());
    let kept = read(EntryIcon::Hero("cog-6-tooth".into()));

    assert_eq!(reads.get(), 2, "the drawn picture ends the reads");
    assert_eq!(kept[0].icon, Some(picture));
}

#[test]
fn a_read_after_a_glyph_asks_only_for_the_launchables_without_their_picture() {
    let rig = Rig::new();
    let launchable =
        |key: &str| titled(key).icon(Icon::Launchable(torchsnap_ui_kit::LaunchableIcon::new(key)));
    rig.publish(&tree(&[
        launchable("drawn"),
        launchable("gone"),
        launchable("waits"),
    ]));
    let glyph = EntryIcon::Hero("rocket-launch".into());
    let dir = tempfile::tempdir().expect("a temp dir");
    let picture = EntryIcon::Cached(cached_icon(dir.path(), "ab"));
    // Answers `icon_of` the entry's id and checks which entries are asked for.
    let read = |asked: &[&str], icon_of: &dyn Fn(&str) -> Option<EntryIcon>| {
        rig.catalog.snapshot(|sent| {
            let ids: Vec<&str> = sent.iter().map(|entry| entry.id.as_str()).collect();
            assert_eq!(ids, asked);
            let entries = sent.iter().cloned().map(|entry| {
                let icon = icon_of(entry.id.as_str());
                entry.and_then_icon(|_| icon)
            });
            (entries.collect(), Vec::new())
        })
    };

    read(&["drawn", "gone", "waits"], &|_| Some(glyph.clone()));
    let second = read(&["drawn", "gone", "waits"], &|id| match id {
        "drawn" => Some(picture.clone()),
        "gone" => None,
        _ => Some(glyph.clone()),
    });
    let third = read(&["waits"], &|_| Some(glyph.clone()));

    let icons: Vec<_> = second.iter().map(|entry| entry.icon.clone()).collect();
    assert_eq!(icons, [Some(picture), None, Some(glyph)]);
    assert!(
        Arc::ptr_eq(&second, &third),
        "nothing appeared, so nothing is copied"
    );
}
