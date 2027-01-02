// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of publishing the catalog, through the harness and through the
//! adapter the component's exports call.

use crate::test_support::without_views;
use std::cell::Cell;

use serde::{Deserialize, Serialize, Serializer};
use torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui::{Cmd, ui};
use torchsnap_ui_kit::Icon;

use crate::exports::torchsnap::gadget::gadget_events::GadgetEvent as Wit;
use crate::testing::{self, Fakes};
use crate::{Gadget, GadgetEvent, StartContext, adapter, data, runtime};

thread_local! {
    /// How often `Shelf::catalog` ran on this thread.
    static ASKED: Cell<u32> = const { Cell::new(0) };
    /// State outside the gadget's value, which `Peeky` reads.
    static OUTSIDE: Cell<u32> = const { Cell::new(0) };
    /// How many entries `Huge` declares.
    static SIZE: Cell<usize> = const { Cell::new(0) };
    /// The title of each entry of `Huge`.
    static TITLE: Cell<&'static str> = const { Cell::new("Entry") };
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Add(String),
    Clear,
    Keep,
    Open(String),
}

/// A catalog of one entry per item.
struct Shelf {
    items: Vec<String>,
}

impl Gadget for Shelf {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            Shelf {
                items: vec!["a".into()],
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Add(item)) => self.items.push(item),
            GadgetEvent::Msg(Msg::Clear) => self.items.clear(),
            _ => {}
        }
        Cmd::none()
    }

    fn query(
        &mut self,
        request: &crate::QueryRequest,
    ) -> (torchsnap_gadget_ui::QueryResponse<Msg>, Cmd<Msg>) {
        let query = request.query.as_str();
        let cmd = match query {
            "later" => Cmd::task("add", async { Msg::Add("later".into()) }),
            _ => Cmd::none(),
        };
        (torchsnap_gadget_ui::QueryResponse::nothing(), cmd)
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        ASKED.with(|asked| asked.set(asked.get() + 1));
        self.items
            .iter()
            .map(|item| {
                ui::item(item.clone(), format!("Item {item}"))
                    .subtitle("on the shelf")
                    .icon(Icon::Emoji("📦".into()))
                    .keywords(["shelf"])
                    .primary("Open", Msg::Open(item.clone()))
            })
            .collect()
    }
}

/// A catalog that reads state outside its value, which a search changes.
struct Peeky;

impl Gadget for Peeky {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        OUTSIDE.with(|outside| outside.set(0));
        Ok((Peeky, Cmd::none()))
    }

    fn query(
        &mut self,
        _request: &crate::QueryRequest,
    ) -> (torchsnap_gadget_ui::QueryResponse<Msg>, Cmd<Msg>) {
        OUTSIDE.with(|outside| outside.set(outside.get() + 1));
        (torchsnap_gadget_ui::QueryResponse::nothing(), Cmd::none())
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        let count = OUTSIDE.with(Cell::get);
        vec![ui::item("peek", format!("Peeked {count} times"))]
    }
}

/// A catalog that reads a field, which a search changes.
struct Counting {
    searches: u32,
}

impl Gadget for Counting {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Counting { searches: 0 }, Cmd::none()))
    }

    fn query(
        &mut self,
        _request: &crate::QueryRequest,
    ) -> (torchsnap_gadget_ui::QueryResponse<Msg>, Cmd<Msg>) {
        self.searches += 1;
        (torchsnap_gadget_ui::QueryResponse::nothing(), Cmd::none())
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        vec![ui::item(
            "count",
            format!("Searched {} times", self.searches),
        )]
    }
}

/// Make `Huge` declare `size` entries titled "Entry" from now on.
fn declare(size: usize) {
    SIZE.with(|cell| cell.set(size));
    TITLE.with(|cell| cell.set("Entry"));
}

/// A catalog of `SIZE` entries, each titled `TITLE`.
struct Huge;

impl Gadget for Huge {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Huge, Cmd::none()))
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        (0..SIZE.with(Cell::get))
            .map(|index| ui::item(format!("k{index:04}"), TITLE.with(Cell::get)))
            .collect()
    }
}

/// A catalog of as many entries as the setting `count` says when it starts.
struct Counted {
    count: usize,
}

impl Gadget for Counted {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            Counted {
                count: crate::settings::get_or("count", 0),
            },
            Cmd::none(),
        ))
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        (0..self.count)
            .map(|index| ui::item(format!("c{index}"), "Counted"))
            .collect()
    }
}

/// A message whose `Bad` case does not encode.
#[derive(Debug, Clone, PartialEq, Deserialize)]
enum Odd {
    Fine,
    Bad,
}

impl Serialize for Odd {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Odd::Fine => serializer.serialize_unit_variant("Odd", 0, "Fine"),
            Odd::Bad => Err(serde::ser::Error::custom("cannot encode")),
        }
    }
}

struct Broken;

impl Gadget for Broken {
    type Msg = Odd;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Odd>), String> {
        Ok((Broken, Cmd::none()))
    }

    fn catalog(&self) -> Vec<ui::Item<Odd>> {
        vec![
            ui::item("bad", "Bad").primary("Go", Odd::Bad),
            ui::item("good", "Good").primary("Go", Odd::Fine),
        ]
    }
}

/// A gadget that declares no catalog.
struct Bare;

impl Gadget for Bare {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Bare, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }
}

// ---- helpers ------------------------------------------------

fn published() -> Vec<TreeJson> {
    Fakes::current().published_catalogs()
}

/// The JSON of a published tree, parsed for comparing.
fn written(tree: &TreeJson) -> serde_json::Value {
    serde_json::from_str(tree.as_str()).expect("the SDK writes JSON")
}

/// The entries of a published tree.
fn entries(tree: &TreeJson) -> Vec<serde_json::Value> {
    written(tree)["items"]
        .as_array()
        .expect("a catalog lists its items")
        .clone()
}

/// The keys of the items of a published tree.
fn keys(tree: &TreeJson) -> Vec<String> {
    entries(tree)
        .iter()
        .map(|entry| {
            entry["item"]["key"]
                .as_str()
                .expect("an item has a key")
                .to_owned()
        })
        .collect()
}

fn last_keys() -> Vec<String> {
    keys(published().last().expect("something was published"))
}

fn asked() -> u32 {
    ASKED.with(Cell::get)
}

fn shelf() -> testing::TestGadget<Shelf> {
    ASKED.with(|asked| asked.set(0));
    testing::start::<Shelf>().expect("the shelf starts")
}

fn add(item: &str) -> GadgetEvent<Msg> {
    GadgetEvent::Msg(Msg::Add(item.into()))
}

/// An `action` event of `gadget-events.update` for `msg`.
fn action(msg: &Msg) -> Wit {
    Wit::Action(data::encode(msg).expect("a message encodes"))
}

/// Start `G` through the component's `enable` export on fresh fakes.
fn enabled<G: Gadget>() {
    testing::fakes();
    runtime::stop();
    adapter::enable::<G>().expect("enables");
}

// ---- when the catalog is published --------------------------

#[test]
fn a_gadget_without_a_catalog_publishes_nothing() {
    let mut gadget = testing::start::<Bare>().expect("starts");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Keep));
    let _ = testing::query(&gadget, "q");
    assert_eq!(testing::published(&gadget), 0);
}

#[test]
fn start_publishes_the_catalog_once() {
    let gadget = shelf();
    assert_eq!(testing::published(&gadget), 1);
    assert_eq!(last_keys(), ["a"]);
}

#[test]
fn an_update_that_leaves_the_catalog_publishes_nothing() {
    let mut gadget = shelf();
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Keep));
    assert_eq!(testing::published(&gadget), 1);
}

#[test]
fn an_update_that_changes_the_catalog_publishes_the_new_list() {
    let mut gadget = shelf();
    let _ = testing::update(&mut gadget, add("b"));
    assert_eq!(testing::published(&gadget), 2);
    assert_eq!(last_keys(), ["a", "b"]);
}

#[test]
fn a_catalog_that_becomes_empty_publishes_the_empty_tree() {
    let mut gadget = shelf();
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Clear));
    assert_eq!(testing::published(&gadget), 2);
    let empty = published().pop().expect("published");
    assert!(entries(&empty).is_empty());

    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Keep));
    assert_eq!(testing::published(&gadget), 2, "empty stays empty");
}

#[test]
fn a_search_that_runs_no_update_does_not_ask_the_catalog() {
    let gadget = shelf();
    let after_start = asked();
    let _ = testing::query(&gadget, "q");
    let _ = testing::query(&gadget, "qu");
    assert_eq!(asked(), after_start);
}

#[test]
fn a_search_whose_task_changes_the_catalog_publishes_after_the_drive() {
    let gadget = shelf();
    let _ = testing::query(&gadget, "later");
    assert_eq!(testing::published(&gadget), 2);
    assert_eq!(last_keys(), ["a", "later"]);
}

#[test]
fn a_restart_publishes_the_catalog_again() {
    let mut gadget = shelf();
    testing::restart(&mut gadget).expect("restarts");
    assert_eq!(
        testing::published(&gadget),
        2,
        "the new instance on the host holds nothing until it is published to"
    );
}

#[test]
fn a_change_through_with_gadget_publishes_at_the_next_call() {
    let mut gadget = shelf();
    testing::with_gadget(&mut gadget, |shelf| shelf.items.push("z".into()));
    assert_eq!(testing::published(&gadget), 1);
    let entries = testing::catalog(&gadget);
    assert_eq!(testing::published(&gadget), 2);
    let keys: Vec<&str> = entries.iter().map(|entry| entry.key()).collect();
    assert_eq!(keys, ["a", "z"]);
}

#[test]
fn an_empty_catalog_after_a_restart_is_what_the_new_instance_holds() {
    let mut gadget =
        testing::start_with::<Counted>(|fakes| fakes.set_setting("count", "1")).expect("starts");
    assert_eq!(testing::catalog(&gadget).len(), 1);

    Fakes::current().set_setting("count", "0");
    testing::restart(&mut gadget).expect("restarts");

    assert!(
        testing::catalog(&gadget).is_empty(),
        "the new instance published nothing and holds nothing"
    );
    assert_eq!(
        testing::published(&gadget),
        1,
        "only the first start published"
    );
}

// ---- the adapter --------------------------------------------

#[test]
fn enable_publishes_the_catalog() {
    enabled::<Shelf>();
    assert_eq!(published().len(), 1);
    assert_eq!(last_keys(), ["a"]);
}

#[test]
fn a_batch_of_three_changing_events_publishes_once() {
    enabled::<Shelf>();
    adapter::gadget_events_update::<Shelf>(crate::test_support::wire_update(vec![
        action(&Msg::Add("b".into())),
        action(&Msg::Add("c".into())),
        action(&Msg::Add("d".into())),
    ]))
    .expect("the update succeeds");
    assert_eq!(published().len(), 2);
    assert_eq!(last_keys(), ["a", "b", "c", "d"]);
}

#[test]
fn a_search_export_whose_task_changes_the_catalog_publishes() {
    enabled::<Shelf>();
    let _ = adapter::query::<Shelf>(crate::test_support::wire_request("later", None));
    assert_eq!(published().len(), 2);
    assert_eq!(last_keys(), ["a", "later"]);
}

#[test]
fn a_search_export_without_an_update_publishes_nothing() {
    enabled::<Shelf>();
    let _ = adapter::query::<Shelf>(crate::test_support::wire_request("q", None));
    assert_eq!(published().len(), 1);
}

#[test]
fn stop_then_enable_publishes_again() {
    enabled::<Shelf>();
    adapter::disable::<Shelf>();
    adapter::enable::<Shelf>().expect("enables again");
    assert_eq!(published().len(), 2);
}

// ---- the published tree -------------------------------------

#[test]
fn the_published_tree_holds_every_field_of_an_entry_and_no_score() {
    enabled::<Shelf>();
    let tree = published().pop().expect("published");
    let entry = &entries(&tree)[0];
    let item = &entry["item"];
    assert_eq!(item["title"], "Item a");
    assert_eq!(item["subtitle"], "on the shelf");
    assert!(item["icon"]["emoji"].is_string());
    assert_eq!(item["keywords"], serde_json::json!(["shelf"]));
    assert_eq!(item["actions"]["primary"]["label"], "Open");
    assert!(entry.get("score").is_none(), "{entry}");
    let command = item["actions"]["primary"]["command"]
        .as_str()
        .expect("the primary action has a command");
    assert_eq!(data::decode::<Msg>(command), Ok(Msg::Open("a".into())));
}

#[test]
fn an_entry_whose_message_does_not_encode_is_dropped_with_a_warning() {
    enabled::<Broken>();
    assert_eq!(last_keys(), ["good"]);
    let warnings: Vec<String> = Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, crate::logging::Level::Warn))
        .map(|record| record.message)
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("`bad`"), "{}", warnings[0]);
}

// ---- what testing::catalog checks ---------------------------

#[test]
#[should_panic(expected = "the catalog changed since it was last published")]
fn the_harness_fails_a_catalog_that_reads_state_outside_the_value() {
    let gadget = testing::start::<Peeky>().expect("starts");
    let _ = testing::query(&gadget, "q");
    let _ = testing::catalog(&gadget);
}

#[test]
#[should_panic(expected = "the catalog changed since it was last published")]
fn a_query_that_changes_what_the_catalog_reads_publishes_nothing() {
    let gadget = testing::start::<Counting>().expect("starts");
    let _ = testing::query(&gadget, "q");
    let _ = testing::catalog(&gadget);
}

#[test]
#[should_panic(expected = "does not survive its JSON")]
fn the_harness_fails_a_catalog_entry_whose_message_does_not_encode() {
    let gadget = testing::start::<Broken>().expect("starts");
    let _ = testing::catalog(&gadget);
}

#[test]
#[should_panic(expected = "the host refuses the catalog")]
fn the_harness_fails_a_catalog_the_host_refuses() {
    declare(3);
    TITLE.with(|title| title.set("   "));
    let gadget = testing::start::<Huge>().expect("starts");
    let _ = testing::catalog(&gadget);
}

#[test]
fn the_harness_passes_a_catalog_over_the_hosts_limit_that_the_sdk_cuts() {
    declare(MAX_CATALOG_ENTRIES + 88);
    let gadget = testing::start::<Huge>().expect("starts");

    assert_eq!(
        testing::catalog(&gadget).len(),
        MAX_CATALOG_ENTRIES + 88,
        "the declared list"
    );

    let last = Fakes::current()
        .published_catalogs()
        .pop()
        .expect("published");
    assert_eq!(
        entries(&last).len(),
        MAX_CATALOG_ENTRIES,
        "the list the host holds"
    );
}

#[test]
fn the_harness_passes_a_gadget_without_a_catalog() {
    let gadget = testing::start::<Bare>().expect("starts");
    assert!(testing::catalog(&gadget).is_empty());
}

without_views!(Bare, Broken, Counted, Counting, Huge, Peeky, Shelf);

// ---- what the host says of a publish ------------------------

/// The warn records the gadget's console holds, oldest first.
fn warnings() -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, crate::logging::Level::Warn))
        .map(|record| record.message)
        .collect()
}

#[test]
fn a_refused_catalog_is_reported_and_published_again() {
    declare(3);
    TITLE.with(|title| title.set("   "));
    enabled::<Huge>();
    assert_eq!(published().len(), 1);
    let first = warnings();
    assert_eq!(
        first,
        [
            "Could not publish the catalog, so the host keeps the entries it had: \
             /k0000: a row needs a title that shows something"
        ]
    );

    // The host kept no list, so the same list goes out again after the
    // next call that may have changed it.
    adapter::gadget_events_update::<Huge>(crate::test_support::wire_update(vec![action(
        &Msg::Keep,
    )]))
    .expect("the update succeeds");
    assert_eq!(published().len(), 2);
    // The same refusal again is not the gadget's news.
    let second = warnings();
    assert!(
        !second
            .iter()
            .any(|line| line.contains("Could not publish the catalog")),
        "{second:?}"
    );
}

#[test]
fn a_refusal_after_an_accepted_catalog_is_reported_again() {
    let update = || {
        adapter::gadget_events_update::<Huge>(crate::test_support::wire_update(vec![action(
            &Msg::Keep,
        )]))
        .expect("the update succeeds");
    };
    let refusals = || {
        warnings()
            .iter()
            .filter(|line| line.contains("Could not publish the catalog"))
            .count()
    };

    declare(3);
    TITLE.with(|title| title.set("   "));
    enabled::<Huge>();
    assert_eq!(refusals(), 1);

    TITLE.with(|title| title.set("Entry"));
    update();
    assert_eq!(refusals(), 0);

    TITLE.with(|title| title.set("   "));
    update();
    assert_eq!(refusals(), 1);
}

#[test]
fn a_refused_catalog_leaves_the_list_the_host_holds_as_published() {
    // A is accepted, B is refused and the host keeps A, then the gadget
    // has nothing to list: the empty list must reach the host.
    declare(3);
    enabled::<Huge>();
    assert_eq!(published().len(), 1);

    TITLE.with(|title| title.set("   "));
    adapter::gadget_events_update::<Huge>(crate::test_support::wire_update(vec![action(
        &Msg::Keep,
    )]))
    .expect("the update succeeds");
    assert_eq!(published().len(), 2, "the refused list went out");

    declare(0);
    adapter::gadget_events_update::<Huge>(crate::test_support::wire_update(vec![action(
        &Msg::Keep,
    )]))
    .expect("the update succeeds");
    let last = published().pop().expect("something was published");
    assert_eq!(published().len(), 3);
    assert!(
        entries(&last).len() <= 1,
        "the host still holds the first list: {} entries",
        entries(&last).len()
    );
}

#[test]
fn a_catalog_over_the_hosts_limit_is_cut_by_the_sdk_and_reported_with_the_count() {
    declare(MAX_CATALOG_ENTRIES + 88);
    enabled::<Huge>();
    let lines = warnings();
    assert!(
        lines.iter().any(|line| line.contains(
            "Left out 88 entries of the catalog: they are past the host's limit of 20000"
        )),
        "{lines:?}"
    );
    assert_eq!(entries(&published()[0]).len(), MAX_CATALOG_ENTRIES);
}

#[test]
fn an_accepted_catalog_is_not_reported() {
    enabled::<Shelf>();
    assert!(warnings().is_empty());
}
