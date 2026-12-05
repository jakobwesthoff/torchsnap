// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The harness for long views: scrolling a session's window, the image
//! bytes it sends and the key of its detail.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::limits::IMAGE_BYTES;
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, View, ui};

use crate::testing;
use crate::{Gadget, GadgetEvent, StartContext};

struct Archive;

impl Gadget for Archive {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((Archive, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<()>) -> Cmd<()> {
        Cmd::none()
    }
}

/// 10 000 letters, the first `scans` of them with a scan of `bytes`
/// bytes, and the selected letter in the detail.
struct Letters {
    letters: Vec<String>,
    /// Appended to every title; the keys stay.
    suffix: String,
    scans: usize,
    bytes: usize,
    selected: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum LettersMsg {
    Scans { count: usize, bytes: usize },
    Suffix(String),
}

impl View for Letters {
    const NAME: &'static str = "letters";
    type Context = Archive;
    type Msg = LettersMsg;

    fn open(_: &Archive, _: OpenRequest) -> Result<(Self, Cmd<LettersMsg>), String> {
        Ok((
            Letters {
                letters: (0..10_000).map(|n| format!("l{n}")).collect(),
                suffix: String::new(),
                scans: 0,
                bytes: 0,
                selected: None,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _: &Archive, event: Event<LettersMsg>) -> Cmd<LettersMsg> {
        match event {
            Event::Msg(LettersMsg::Scans { count, bytes }) => {
                self.scans = count;
                self.bytes = bytes;
            }
            Event::Msg(LettersMsg::Suffix(suffix)) => self.suffix = suffix,
            Event::Selected { stop } => self.selected = stop,
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Node<LettersMsg> {
        let scan: Arc<[u8]> = Arc::from(vec![1u8; self.bytes]);
        let list = ui::list("Letters").filter_matcher().items(
            &self.letters,
            |letter| letter.as_str(),
            |letter| {
                BUILT.with(|built| built.set(built.get() + 1));
                ui::item(letter.as_str(), format!("{letter}{}", self.suffix))
            },
        );
        let detail = self.selected.as_deref().map(|key| {
            let index: usize = key[1..].parse().expect("a number");
            let content: ui::Node<LettersMsg> = if index < self.scans {
                ui::image(ui::ImageRef::bytes(key, scan.clone()), ui::Alt::text(key)).into()
            } else {
                ui::text(key).into()
            };
            ui::detail(key, content)
        });
        ui::with_detail(list, detail).into()
    }

    fn subscriptions(&self) -> torchsnap_gadget_ui::Sub<LettersMsg> {
        torchsnap_gadget_ui::Sub::selection()
    }
}

crate::wire_gadget!(ArchiveWiring for Archive, views: [Letters]);

thread_local! {
    /// How many items the view's list built on this test's thread.
    static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn built_since(reset: bool) -> usize {
    BUILT.with(|built| {
        let count = built.get();
        if reset {
            built.set(0);
        }
        count
    })
}

fn session() -> testing::TestSession<Letters> {
    let archive = testing::start::<Archive>().expect("starts");
    testing::open::<Letters>(&archive, OpenRequest::new("")).expect("opens")
}

#[test]
fn scroll_to_asks_for_a_window_and_the_tree_answers_it() {
    let mut letters = session();
    let collection = letters.collection().expect("a collection");
    assert_eq!(collection.total(), 10_000);
    assert_eq!(collection.offset(), 0);

    let _ = letters.scroll_to(5_000, 60);
    let collection = letters.collection().expect("a collection");
    assert_eq!(collection.offset(), 5_000);
    assert_eq!(collection.items().len(), 60);
    assert_eq!(letters.item_keys()[0], "l5000");
}

#[test]
fn the_selected_key_travels_with_later_calls() {
    let mut letters = session();
    let _ = letters.scroll_to(5_000, 60);
    let _ = letters.select(Some("l5010"));
    assert_eq!(
        letters.collection().expect("a collection").selected_index(),
        Some(5_010)
    );
    assert_eq!(letters.detail(), Some("l5010"));

    let _ = letters.scroll_to(4_000, 60);
    assert_eq!(
        letters.collection().expect("a collection").selected_index(),
        Some(5_010),
        "the window moved, the selection did not"
    );
}

#[test]
fn a_query_filters_the_whole_list_with_the_matcher() {
    let mut letters = session();
    let _ = letters.query("l9999");
    let collection = letters.collection().expect("a collection");
    assert!(collection.matcher_applied());
    assert_eq!(collection.offset(), 0);
    assert_eq!(letters.item_keys(), ["l9999"]);
}

#[test]
fn images_lists_the_bytes_the_last_call_sent() {
    let mut letters = session();
    let _ = letters.send(LettersMsg::Scans {
        count: 10,
        bytes: 1_000,
    });
    assert!(
        letters.images().is_empty(),
        "nothing selected, no scan shown"
    );
    let _ = letters.select(Some("l3"));
    assert_eq!(letters.images(), [("l3".to_owned(), 1_000)]);
    let _ = letters.select(Some("l3"));
    assert!(letters.images().is_empty(), "sent once");
}

#[test]
fn an_image_over_the_cap_is_never_sent() {
    let mut letters = session();
    let _ = letters.send(LettersMsg::Scans {
        count: 1,
        bytes: IMAGE_BYTES as usize + 1,
    });
    let _ = letters.select(Some("l0"));
    assert!(letters.images().is_empty());
}

#[test]
fn detail_is_none_without_a_split_or_while_loading() {
    let letters = session();
    assert_eq!(letters.detail(), None, "the placeholder has no key");
}

#[test]
fn window_moves_under_one_query_build_only_the_window_after_the_first() {
    let mut letters = session();
    built_since(true);
    let _ = letters.query("l1");
    assert_eq!(
        built_since(true),
        10_000,
        "the query matches every letter once"
    );
    let matches = letters.collection().expect("a collection").total();

    let _ = letters.scroll_to(200, 50);
    let _ = letters.scroll_to(400, 50);
    assert!(
        built_since(true) <= 100,
        "two moves build their windows only"
    );
    let collection = letters.collection().expect("a collection");
    assert_eq!(collection.total(), matches);
    assert_eq!(collection.offset(), 400);
    assert!(collection.matcher_applied());
}

#[test]
fn titles_changed_under_the_same_keys_and_query_are_matched_again() {
    let mut letters = session();
    let _ = letters.query("zz");
    assert_eq!(letters.collection().expect("a collection").total(), 0);
    let _ = letters.send(LettersMsg::Suffix(" zz".into()));
    assert_eq!(
        letters.collection().expect("a collection").total(),
        10_000,
        "every renamed letter matches"
    );
}
