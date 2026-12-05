// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The harness for long views: scrolling a session's excerpt by key path,
//! the image bytes it sends and what the view shows beside its list.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::limits::IMAGE_BYTES;
use torchsnap_gadget_ui::ui::{self, primitives};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, View};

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

/// 10 000 letters in a list keyed `letters`, filtered by the query, the
/// first `scans` of them with a scan of `bytes` bytes, and the selected
/// letter in a detail beside the list.
struct Letters {
    letters: Vec<String>,
    query: String,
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

/// A letter's title as the matcher reads it.
struct Title(String);

impl ui::MatchFields for Title {
    fn match_fields(&self) -> Option<ui::Fields<'_>> {
        Some(ui::Fields {
            title: &self.0,
            subtitle: None,
            keywords: &[],
        })
    }
}

impl Letters {
    fn index_of(key: &str) -> Option<usize> {
        key.strip_prefix('l')?.parse().ok()
    }
}

impl View for Letters {
    const NAME: &'static str = "letters";
    type Context = Archive;
    type Msg = LettersMsg;

    fn open(_: &Archive, request: OpenRequest) -> Result<(Self, Cmd<LettersMsg>), String> {
        Ok((
            Letters {
                letters: (0..10_000).map(|n| format!("l{n}")).collect(),
                query: request.query,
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
            Event::Query(query) => self.query = query,
            Event::Selected { key, .. } => self.selected = key,
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<LettersMsg> {
        let titles: Vec<Title> = self
            .letters
            .iter()
            .map(|letter| Title(format!("{letter}{}", self.suffix)))
            .collect();
        let found = ui::filter_list(&titles, &self.query);
        let rows: Vec<_> = found
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .map(|hit| {
                ui::list_entry(ui::ListEntry::new(
                    self.letters[hit.index].as_str(),
                    ui::Line::sanitized(&titles[hit.index].0),
                ))
            })
            .collect();
        let list = ui::list(
            "letters",
            ui::Line::sanitized("Letters"),
            ui::EntrySize::Single,
            rows,
            Vec::new(),
        );
        let detail = self.selected.as_deref().map(|key| {
            let scanned = Self::index_of(key).is_some_and(|index| index < self.scans);
            if scanned {
                ui::Primitive::from(primitives::ImageProps {
                    source: primitives::ImageSource::Key(key.to_owned()),
                    alt: primitives::Alt::Text(ui::Line::sanitized(key)),
                    fit: ui::tokens::ImageFit::default(),
                })
            } else {
                ui::status_line(&ui::Line::sanitized(key))
            }
        });
        ui::Primitive::from(primitives::DivProps {
            children: std::iter::once(list).chain(detail).collect(),
            ..primitives::DivProps::default()
        })
    }

    fn image(&self, key: &str) -> Option<Arc<[u8]>> {
        let index = Self::index_of(key)?;
        (index < self.scans).then(|| Arc::from(vec![1u8; self.bytes]))
    }

    fn subscriptions(&self) -> torchsnap_gadget_ui::Sub<LettersMsg> {
        torchsnap_gadget_ui::Sub::selection()
    }
}

/// A tabgroup `tools` and a list `rows` that both hold a key `a`, and a
/// line that names the last selection the view was told.
struct Pick {
    told: String,
}

impl View for Pick {
    const NAME: &'static str = "pick";
    type Context = Archive;
    type Msg = ();

    fn open(_: &Archive, _: OpenRequest) -> Result<(Self, Cmd<()>), String> {
        Ok((
            Pick {
                told: "nothing".into(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _: &Archive, event: Event<()>) -> Cmd<()> {
        match event {
            Event::Selected { stop_key_path, key } => {
                self.told = format!("{key:?} in {stop_key_path:?}");
            }
            Event::Msg(()) => self.told = "ran".into(),
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<()> {
        let entry = |key: &str| ui::list_entry(ui::ListEntry::new(key, ui::Line::sanitized(key)));
        let tools = ui::Primitive::from(primitives::TabgroupProps {
            key: "tools".into(),
            active: false,
            initial: None,
            child: ui::Primitive::from(primitives::DivProps {
                children: vec![entry("a"), entry("b")],
                ..primitives::DivProps::default()
            }),
        });
        // A disabled lone button and a disabled row, which run nothing.
        let disabled = |key: &str| {
            ui::Primitive::from(primitives::ActionableProps {
                key: key.into(),
                label: ui::Line::sanitized(key),
                actions: ui::Actions::new().primary("Run", ()),
                disabled: true,
                child: ui::status_line(&ui::Line::sanitized(key)),
            })
        };
        let rows = ui::list(
            "rows",
            ui::Line::sanitized("Rows"),
            ui::EntrySize::Single,
            vec![entry("a"), disabled("c")],
            Vec::new(),
        );
        ui::Primitive::from(primitives::DivProps {
            children: vec![
                tools,
                disabled("off"),
                rows,
                ui::status_line(&ui::Line::sanitized(&self.told)),
            ],
            ..primitives::DivProps::default()
        })
    }

    fn subscriptions(&self) -> torchsnap_gadget_ui::Sub<()> {
        torchsnap_gadget_ui::Sub::selection()
    }
}

crate::wire_gadget!(ArchiveWiring for Archive, views: [Letters, Pick]);

/// The host tells a view the key path of the stop the selection rests in
/// beside the key, as keys are unique only among siblings (F19).
#[test]
fn a_selection_reaches_the_view_with_its_stop_s_key_path() {
    let archive = testing::start::<Archive>().expect("starts");
    let mut pick = testing::open::<Pick>(&archive, OpenRequest::new("")).expect("opens");
    let told = |pick: &testing::TestSession<Pick>| pick.texts().last().cloned();
    let _ = pick.select(Some("a"));
    assert_eq!(
        told(&pick).as_deref(),
        Some("Some(\"a\") in Some(\"tools\")"),
        "the first stop that holds the key"
    );
    let _ = pick.select_in("rows", "a");
    assert_eq!(
        told(&pick).as_deref(),
        Some("Some(\"a\") in Some(\"rows\")")
    );
    let _ = pick.select(None);
    assert_eq!(told(&pick).as_deref(), Some("None in None"));
}

fn session() -> testing::TestSession<Letters> {
    let archive = testing::start::<Archive>().expect("starts");
    testing::open::<Letters>(&archive, OpenRequest::new("")).expect("opens")
}

#[test]
fn scroll_to_asks_for_an_excerpt_and_the_tree_answers_it() {
    let mut letters = session();
    let collection = letters.collection("letters").expect("the list");
    assert_eq!((collection.total, collection.offset), (10_000, 0));

    let _ = letters.scroll_to("letters", 5_000, 60);
    let collection = letters.collection("letters").expect("the list");
    assert_eq!((collection.offset, collection.sent), (5_000, 60));
    assert_eq!(letters.item_keys()[0], "l5000");
}

#[test]
fn the_selected_key_reaches_the_view_and_stays_as_the_excerpt_moves() {
    let mut letters = session();
    let _ = letters.scroll_to("letters", 5_000, 60);
    let _ = letters.select(Some("l5010"));
    assert_eq!(letters.texts().last().map(String::as_str), Some("l5010"));

    let _ = letters.scroll_to("letters", 4_000, 60);
    assert_eq!(
        letters.texts().last().map(String::as_str),
        Some("l5010"),
        "the excerpt moved, the selection did not"
    );
}

#[test]
fn a_query_the_view_filters_by_reaches_its_list() {
    let mut letters = session();
    let _ = letters.query("l9999");
    assert_eq!(letters.collection("letters").expect("the list").offset, 0);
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
fn titles_changed_under_the_same_keys_and_query_are_matched_again() {
    let mut letters = session();
    let _ = letters.query("zz");
    assert_eq!(letters.collection("letters").expect("the list").total, 0);
    let _ = letters.send(LettersMsg::Suffix(" zz".into()));
    assert_eq!(
        letters.collection("letters").expect("the list").total,
        10_000,
        "every renamed letter matches"
    );
}

/// The harness takes a disabled actionable as the host does: it runs
/// nothing, and it is no stop, while a disabled row stays one to select.
#[test]
fn a_disabled_actionable_runs_nothing_and_only_a_disabled_row_stays_a_stop() {
    let archive = testing::start::<Archive>().expect("starts");
    let mut pick = testing::open::<Pick>(&archive, OpenRequest::new("")).expect("opens");
    assert_eq!(pick.stop_keys(), ["a", "b", "a", "c"]);
    let told = |pick: &testing::TestSession<Pick>| pick.texts().last().cloned();
    for key in ["off", "c"] {
        assert_eq!(
            pick.run_slot(key, torchsnap_ui_kit::Slot::Primary),
            Cmd::none()
        );
        assert_eq!(told(&pick).as_deref(), Some("nothing"), "{key} ran");
    }
}
