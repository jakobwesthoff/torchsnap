// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's window and its image bytes, driven the way the host drives
//! them: the window from the host state and the open request, the bytes
//! within the session's budget.

use std::sync::Arc;
use torchsnap_gadget_ui_host::model;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::limits::{IMAGE_BYTES, LIVE_IMAGE_BYTES};
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, Prop, Value, View};
use torchsnap_gadget_ui_host::model::{Caps, ValidCollection, ValidView};
use torchsnap_ui_kit::Icon;

use crate::testing::{self, Fakes};
use crate::torchsnap::gadget::ui_types::{
    CollectionState, Event as WitEvent, HostState, OpenRequest as WitOpenRequest, ViewUpdate,
};
use crate::{Gadget, GadgetEvent, StartContext, UiGuest};

struct Library;

impl Gadget for Library {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((Library, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<()>) -> Cmd<()> {
        Cmd::none()
    }
}

/// 10 000 books, each with its cover as image bytes when `covers` is set.
struct Shelf {
    books: Vec<String>,
    query: String,
    /// The bytes of each book's cover, by index, for the books that have
    /// one.
    covers: Vec<Option<Arc<[u8]>>>,
    /// Extra nodes in a detail beside the list.
    detail_nodes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ShelfMsg {
    Covers { count: usize, bytes: usize },
    Uncover(usize),
    Select(String),
    Detail(usize),
}

impl View for Shelf {
    const NAME: &'static str = "shelf";
    type Context = Library;
    type Msg = ShelfMsg;

    fn open(_: &Library, request: OpenRequest) -> Result<(Self, Cmd<ShelfMsg>), String> {
        // An argument names the book to select as the view opens.
        let cmd = request.argument.clone().map_or_else(Cmd::none, Cmd::select);
        Ok((
            Shelf {
                books: (0..10_000).map(|n| format!("b{n}")).collect(),
                query: request.query,
                covers: Vec::new(),
                detail_nodes: 0,
            },
            cmd,
        ))
    }

    fn update(&mut self, _: &Library, event: Event<ShelfMsg>) -> Cmd<ShelfMsg> {
        match event {
            Event::Query(query) => self.query = query,
            Event::Msg(ShelfMsg::Covers { count, bytes }) => {
                // One buffer for every cover: the keys differ, which is
                // all the session's budget counts by.
                let cover: Arc<[u8]> = Arc::from(vec![7u8; bytes]);
                self.covers = (0..count).map(|_| Some(cover.clone())).collect();
            }
            Event::Msg(ShelfMsg::Uncover(index)) => self.covers[index] = None,
            Event::Msg(ShelfMsg::Select(key)) => return Cmd::select(key),
            Event::Msg(ShelfMsg::Detail(nodes)) => self.detail_nodes = nodes,
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Node<ShelfMsg> {
        let grid = ui::grid("Books", ui::CellSize::Small, ui::Aspect::Square)
            .filter_matcher()
            .items(
                &self.books,
                |book| book.as_str(),
                |book| {
                    let index: usize = book[1..].parse().expect("a number");
                    let item = ui::item(book.as_str(), book.as_str());
                    match self.covers.get(index).cloned().flatten() {
                        Some(bytes) => item.cell(ui::Cell::image(
                            ui::ImageRef::bytes(book.as_str(), bytes),
                            ui::Alt::decorative(),
                        )),
                        None => item,
                    }
                },
            );
        if self.detail_nodes == 0 {
            return grid.into();
        }
        let mut detail = ui::vstack();
        for n in 0..self.detail_nodes {
            detail = detail.child(ui::text(format!("line {n}")));
        }
        ui::with_detail(grid, Some(ui::detail("b0", detail))).into()
    }
}

crate::wire_gadget!(LibraryWiring for Library, views: [Shelf]);

fn opened(collection: Option<CollectionState>) -> ViewUpdate {
    opened_with(None, collection)
}

fn opened_with(argument: Option<&str>, collection: Option<CollectionState>) -> ViewUpdate {
    testing::fakes();
    crate::runtime::start::<Library>().expect("starts");
    let request = WitOpenRequest {
        view: "shelf".into(),
        argument: argument.map(str::to_owned),
        query: String::new(),
        collection,
        props: Vec::new(),
    };
    <LibraryWiring as UiGuest>::open(1, request).expect("opens")
}

/// The collection state of an open: the window the host wants first and
/// the key it remembered.
fn remembered(start: u32, count: u32, selected: Option<&str>) -> CollectionState {
    CollectionState {
        start,
        count,
        selected: selected.map(str::to_owned),
        props: Vec::new(),
    }
}

fn window(start: u32, count: u32, selected: Option<&str>) -> HostState {
    HostState {
        resend: false,
        collection: Some(CollectionState {
            start,
            count,
            selected: selected.map(str::to_owned),
            props: Vec::new(),
        }),
        props: Vec::new(),
    }
}

fn update(events: Vec<WitEvent>, state: HostState) -> ViewUpdate {
    <LibraryWiring as UiGuest>::update(1, events, state).expect("the session is open")
}

fn send(message: &ShelfMsg, state: HostState) -> ViewUpdate {
    let command = crate::data::encode(message).expect("encodes");
    update(vec![WitEvent::Action(command)], state)
}

fn valid(update: &ViewUpdate) -> ValidView<Icon> {
    let tree = crate::tree::from_wit(update.render.as_ref().expect("a tree"));
    model::validate_view(&tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("refused: {refusal}"))
        .value
}

fn collection(view: &ValidView<Icon>) -> &ValidCollection<Icon> {
    view.collection().expect("a collection")
}

fn sent_keys(update: &ViewUpdate) -> Vec<&str> {
    update
        .images
        .iter()
        .map(|image| image.key.as_str())
        .collect()
}

// --- the window -------------------------------------------------------------------

#[test]
fn the_window_follows_the_host_state() {
    let first = opened(None);
    assert_eq!(collection(&valid(&first)).offset(), 0);

    let scrolled = update(Vec::new(), window(5_000, 60, Some("b10")));
    let view = valid(&scrolled);
    let collection = collection(&view);
    assert_eq!(collection.offset(), 5_000);
    assert_eq!(collection.items().len(), 60);
    assert_eq!(collection.selected_index(), Some(10));
}

#[test]
fn a_query_change_starts_at_the_top_and_filters_with_the_session_s_query() {
    opened(None);
    let answer = update(
        vec![WitEvent::QueryChanged("b9999".into())],
        window(5_000, 60, Some("b10")),
    );
    let view = valid(&answer);
    let collection = collection(&view);
    assert_eq!(collection.offset(), 0);
    assert_eq!(collection.selected_index(), None);
    assert!(collection.matcher_applied());
    assert_eq!(
        collection.items()[0].item().expect("an item").key(),
        "b9999"
    );

    // The query stays with the session for later calls.
    let later = update(Vec::new(), window(0, 60, None));
    assert!(later.render.is_none(), "the same matches, the same tree");
}

#[test]
fn a_select_effect_centres_the_window_on_its_key() {
    opened(None);
    let answer = send(&ShelfMsg::Select("b7000".into()), window(0, 50, None));
    let view = valid(&answer);
    let collection = collection(&view);
    assert_eq!(collection.select_index(), Some(7_000));
    assert_eq!(collection.offset(), 6_975);
}

#[test]
fn opening_centres_on_the_remembered_key() {
    let first = opened(Some(remembered(0, 50, Some("b7000"))));
    let view = valid(&first);
    let collection = collection(&view);
    assert_eq!(collection.selected_index(), Some(7_000));
    assert!(collection.offset() <= 7_000 && 7_000 < collection.offset() + 50);
}

#[test]
fn opening_takes_the_window_the_host_asks_for() {
    let first = opened(Some(remembered(1_000, 20, None)));
    let view = valid(&first);
    let collection = collection(&view);
    assert_eq!(collection.offset(), 1_000);
    assert_eq!(collection.selected_index(), None);
}

#[test]
fn a_detail_too_large_beside_the_window_shortens_the_window() {
    opened(None);
    // 1 200 detail texts and a window of 250 cells: with the split, the
    // grid, the detail and its stack the tree holds 1 454 nodes.
    let fits = send(&ShelfMsg::Detail(1_200), window(0, 250, None));
    assert_eq!(collection(&valid(&fits)).items().len(), 250);

    // 1 500 texts and 512 cells would take 2 016 nodes; the view runs again
    // with the 496 the other 1 504 nodes leave.
    let shortened = send(&ShelfMsg::Detail(1_500), window(0, 512, None));
    let tree = crate::tree::from_wit(shortened.render.as_ref().expect("a tree"));
    let node: torchsnap_gadget_ui::ui::Node<String> =
        serde_json::from_str(tree.as_str()).expect("a view's tree");
    assert_eq!(node.wire_nodes(), 2_000);
    assert_eq!(collection(&valid(&shortened)).items().len(), 496);
    let warned = Fakes::current()
        .take_logs()
        .into_iter()
        .any(|record| record.message.contains("ran the view again"));
    assert!(warned);

    let refused = send(&ShelfMsg::Detail(2_100), window(0, 50, None));
    let tree = crate::tree::from_wit(refused.render.as_ref().expect("a tree"));
    assert!(
        model::validate_view(&tree, &Caps::HOST).is_err(),
        "a detail of its own over the cap is refused as before"
    );
}

#[test]
fn a_tree_of_exactly_the_host_s_node_cap_keeps_its_window() {
    opened(None);
    // 1 484 texts, the split, the grid, the detail and its stack, and 512
    // cells: 2 000 nodes, which the host takes.
    let exact = send(&ShelfMsg::Detail(1_484), window(0, 512, None));
    let tree = crate::tree::from_wit(exact.render.as_ref().expect("a tree"));
    let node: torchsnap_gadget_ui::ui::Node<String> =
        serde_json::from_str(tree.as_str()).expect("a view's tree");
    assert_eq!(node.wire_nodes(), 2_000);
    assert_eq!(collection(&valid(&exact)).items().len(), 512);
    let warned = Fakes::current()
        .take_logs()
        .into_iter()
        .any(|record| record.message.contains("ran the view again"));
    assert!(!warned);
}

// --- image bytes -------------------------------------------------------------------

#[test]
fn image_bytes_go_out_within_the_live_budget_and_once() {
    opened(None);
    let eight = IMAGE_BYTES as usize;
    assert_eq!(LIVE_IMAGE_BYTES, 4 * IMAGE_BYTES);

    let first = send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        window(0, 50, None),
    );
    assert_eq!(
        sent_keys(&first),
        ["b0", "b1", "b2", "b3"],
        "the fifth does not fit"
    );
    assert!(first.wake.is_empty());

    let again = update(Vec::new(), window(0, 50, None));
    assert!(again.images.is_empty(), "nothing is sent twice");

    let dropped = send(&ShelfMsg::Uncover(1), window(0, 50, None));
    assert_eq!(sent_keys(&dropped), ["b4"], "the dropped cover made room");
}

#[test]
fn a_key_the_tree_no_longer_names_is_forgotten_and_sent_again() {
    opened(None);
    send(
        &ShelfMsg::Covers {
            count: 2,
            bytes: 10,
        },
        window(0, 50, None),
    );
    // Scrolled away, the window holds neither cover.
    let away = update(Vec::new(), window(5_000, 50, None));
    assert!(away.images.is_empty());
    let back = update(Vec::new(), window(0, 50, None));
    assert_eq!(sent_keys(&back), ["b0", "b1"]);
}

#[test]
fn resend_sends_every_named_image_again() {
    opened(None);
    send(
        &ShelfMsg::Covers {
            count: 2,
            bytes: 10,
        },
        window(0, 50, None),
    );
    let mut state = window(0, 50, None);
    state.resend = true;
    let resent = update(Vec::new(), state);
    assert!(resent.render.is_some());
    assert_eq!(sent_keys(&resent), ["b0", "b1"]);
}

#[test]
fn an_image_the_host_reports_missing_is_sent_again() {
    opened(None);
    send(
        &ShelfMsg::Covers {
            count: 2,
            bytes: 10,
        },
        window(0, 50, None),
    );
    let mut state = window(0, 50, None);
    state.props.push(crate::effects::encode_prop(Prop::new(
        "images-missing",
        Value::Texts(vec!["b1".into()]),
    )));
    let answer = update(Vec::new(), state);
    assert_eq!(sent_keys(&answer), ["b1"]);
}

#[test]
fn an_image_over_8_mib_is_never_sent() {
    opened(None);
    let too_large = IMAGE_BYTES as usize + 1;
    let answer = send(
        &ShelfMsg::Covers {
            count: 1,
            bytes: too_large,
        },
        window(0, 50, None),
    );
    assert!(answer.images.is_empty());
    let warned = Fakes::current()
        .take_logs()
        .into_iter()
        .any(|record| record.message.contains("over the 8 MiB"));
    assert!(warned);
}

/// The records about images that wait for room in the live budget.
fn waiting_records() -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| record.message.contains("for room in"))
        .map(|record| record.message)
        .collect()
}

#[test]
fn a_visible_image_that_waits_for_room_is_recorded_once() {
    opened(None);
    let eight = IMAGE_BYTES as usize;

    send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        window(0, 50, None),
    );
    let first = waiting_records();
    update(Vec::new(), window(0, 50, None));
    let again = waiting_records();

    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("1 image of the view shelf"), "{first:?}");
    assert!(first[0].contains("\"b4\""), "{first:?}");
    assert_eq!(again, Vec::<String>::new(), "still the same wait");
}

#[test]
fn an_image_that_waits_again_after_it_was_sent_is_recorded_again() {
    opened(None);
    let eight = IMAGE_BYTES as usize;
    send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        window(0, 50, None),
    );
    let _ = waiting_records();

    let room = send(&ShelfMsg::Uncover(1), window(0, 50, None));
    assert_eq!(sent_keys(&room), ["b4"], "the wait is over");
    let after_room = waiting_records();
    send(
        &ShelfMsg::Covers {
            count: 6,
            bytes: eight,
        },
        window(0, 50, None),
    );

    assert_eq!(after_room, Vec::<String>::new());
    assert_eq!(waiting_records().len(), 1, "a new wait");
}

#[test]
fn visible_images_go_out_first() {
    opened(None);
    // 1 100 covers of 250 KB: 131 fit the 32 MiB budget, so the visible
    // ones must come before the margin.
    send(
        &ShelfMsg::Covers {
            count: 1_100,
            bytes: 250 * 1024,
        },
        window(5_000, 10, None),
    );
    let mut state = window(895, 210, None);
    if let Some(collection) = &mut state.collection {
        collection.props = vec![
            crate::effects::encode_prop(Prop::new("visible-start", Value::Int(1_000))),
            crate::effects::encode_prop(Prop::new("visible-count", Value::Int(70))),
        ];
    }
    let answer = update(Vec::new(), state);
    let keys = sent_keys(&answer);
    for index in 1_000..1_070 {
        assert!(keys.contains(&format!("b{index}").as_str()), "b{index}");
    }
    assert_eq!(keys.len(), 131);
    assert_eq!(
        waiting_records(),
        Vec::<String>::new(),
        "only margin images wait, which is no news"
    );
}

#[test]
fn a_select_effect_of_the_open_centres_the_first_window() {
    let first = opened_with(Some("b7000"), Some(remembered(0, 50, Some("b10"))));
    let view = valid(&first);
    let collection = collection(&view);
    assert_eq!(collection.select_index(), Some(7_000));
    assert_eq!(
        collection.offset(),
        6_975,
        "the effect wins over the remembered key"
    );
    assert_eq!(collection.selected_index(), Some(10));
}
