// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's excerpt and its image bytes, driven the way the host drives
//! them: the excerpt from the host state and the open request, the bytes
//! within the session's budget.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::excerpt::{MAX_EXCERPT_ITEMS, MAX_EXCERPT_NODES};
use torchsnap_gadget_ui::limits::{MAX_IMAGE_BYTES, MAX_LIVE_IMAGE_BYTES, MAX_TREE_NODES};
use torchsnap_gadget_ui::ui::{self, primitives};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, View};
use torchsnap_gadget_ui_host::index::{IndexedCollection, index};
use torchsnap_gadget_ui_host::model::Caps;
use torchsnap_gadget_ui_host::{FromWire, Root};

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

/// 10 000 books in a grid keyed `books`, each with its cover as image
/// bytes when `covers` is set, filtered by the query. The grid's cells
/// come from a source, which builds the cells of the range it is asked
/// for.
struct Shelf {
    books: Arc<[String]>,
    query: String,
    /// The bytes of each book's cover, by index, for the books that have
    /// one.
    covers: Arc<Vec<Option<Arc<[u8]>>>>,
    /// Texts in a detail beside the grid.
    detail_nodes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ShelfMsg {
    Covers { count: usize, bytes: usize },
    Uncover(usize),
    Select(String),
    Detail(usize),
}

/// One text, one node.
fn text(content: &str) -> ui::Primitive<ShelfMsg> {
    ui::Primitive::from(primitives::TextProps {
        text: ui::Block::sanitized(content),
        ..primitives::TextProps::default()
    })
}

thread_local! {
    /// The ranges the grid's source was asked for on this test's thread.
    static ASKED: RefCell<Vec<Range<usize>>> = const { RefCell::new(Vec::new()) };
}

/// The ranges the grid's source was asked for since the last call.
fn asked() -> Vec<Range<usize>> {
    ASKED.with(|asked| asked.take())
}

impl Shelf {
    /// The cell of the book at `index`: an actionable around its cover, or
    /// around its title without one. Two nodes.
    fn cell(
        books: &[String],
        covers: &[Option<Arc<[u8]>>],
        index: usize,
    ) -> ui::Primitive<ShelfMsg> {
        let book = &books[index];
        let child = match covers.get(index).cloned().flatten() {
            Some(_) => ui::Primitive::from(primitives::ImageProps {
                source: primitives::ImageSource::Key(book.clone()),
                alt: primitives::Alt::Decorative,
                fit: ui::tokens::ImageFit::default(),
            }),
            None => text(book),
        };
        ui::Primitive::from(primitives::ActionableProps {
            key: book.clone(),
            label: ui::Line::sanitized(book),
            actions: ui::Actions::new(),
            disabled: false,
            query_preview: None,
            child,
        })
    }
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
                covers: Arc::default(),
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
                self.covers = Arc::new((0..count).map(|_| Some(cover.clone())).collect());
            }
            Event::Msg(ShelfMsg::Uncover(index)) => Arc::make_mut(&mut self.covers)[index] = None,
            Event::Msg(ShelfMsg::Select(key)) => return Cmd::select(key),
            Event::Msg(ShelfMsg::Detail(nodes)) => self.detail_nodes = nodes,
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ShelfMsg> {
        let matcher = ui::Matcher::new(&self.query);
        let found: Vec<usize> = matcher
            .rank(&self.books, |book| matcher.score(&[book]))
            .into_iter()
            .map(|hit| hit.index)
            .collect();
        let (books, covers) = (Arc::clone(&self.books), Arc::clone(&self.covers));
        let cells = ui::RowSource::new(found.len(), move |range: Range<usize>| {
            ASKED.with(|asked| asked.borrow_mut().push(range.clone()));
            found[range]
                .iter()
                .map(|&index| Shelf::cell(&books, &covers, index))
                .collect()
        });
        let grid = ui::grid(ui::Grid::new(
            "books",
            ui::Line::sanitized("Books"),
            64.0,
            1.0,
            cells,
        ));
        if self.detail_nodes == 0 {
            return grid;
        }
        // The detail's texts in groups of at most 256, the children a
        // container may hold.
        let div = |children: Vec<ui::Primitive<ShelfMsg>>| {
            ui::Primitive::from(primitives::DivProps {
                children,
                ..primitives::DivProps::default()
            })
        };
        let texts: Vec<ui::Primitive<ShelfMsg>> = (0..self.detail_nodes)
            .map(|n| text(&format!("line {n}")))
            .collect();
        let mut groups = Vec::new();
        let mut texts = texts.into_iter().peekable();
        while texts.peek().is_some() {
            groups.push(div(texts.by_ref().take(256).collect()));
        }
        div(vec![grid, div(groups)])
    }

    fn image(&self, key: &str) -> Option<Arc<[u8]>> {
        let index: usize = key.strip_prefix('b')?.parse().ok()?;
        self.covers.get(index).cloned().flatten()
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
        surface: crate::torchsnap::gadget::ui_types::Surface::Launcher,
        argument: argument.map(str::to_owned),
        query: String::new(),
        collections: collection.into_iter().collect(),
    };
    <LibraryWiring as UiGuest>::open(1, request).expect("opens")
}

/// The state of the grid on an open: the excerpt the host wants first and
/// the key it remembered.
fn remembered(start: u32, count: u32, selected: Option<&str>) -> CollectionState {
    CollectionState {
        key_path: "books".into(),
        start,
        count,
        selected: selected.map(str::to_owned),
        visible: None,
    }
}

fn excerpt(start: u32, count: u32, selected: Option<&str>) -> HostState {
    HostState {
        resend: false,
        collections: vec![remembered(start, count, selected)],
        images_missing: Vec::new(),
    }
}

fn update(events: Vec<WitEvent>, state: HostState) -> ViewUpdate {
    <LibraryWiring as UiGuest>::update(1, events, state).expect("the session is open")
}

fn send(message: &ShelfMsg, state: HostState) -> ViewUpdate {
    let command = crate::data::encode(message).expect("encodes");
    update(vec![WitEvent::Action(command)], state)
}

/// The tree an update sent, as the host takes it.
fn valid(update: &ViewUpdate) -> ui::Primitive<String> {
    let tree = crate::tree::from_wit(update.render.as_ref().expect("a tree"));
    ui::Primitive::from_wire(&tree, Root::View, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn collection(view: &ui::Primitive<String>) -> IndexedCollection {
    index(view)
        .collections
        .into_iter()
        .find(|collection| collection.key_path == "books")
        .expect("the grid")
}

/// The keys of the cells the tree holds, in order.
fn cell_keys(view: &ui::Primitive<String>) -> Vec<String> {
    index(view)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key.to_owned())
        .collect()
}

fn sent_keys(update: &ViewUpdate) -> Vec<&str> {
    update
        .images
        .iter()
        .map(|image| image.key.as_str())
        .collect()
}

// --- the excerpt -------------------------------------------------------------------

#[test]
fn the_excerpt_follows_the_host_state() {
    let first = opened(None);
    assert_eq!(collection(&valid(&first)).offset, 0);

    let scrolled = update(Vec::new(), excerpt(5_000, 60, Some("b10")));
    let collection = collection(&valid(&scrolled));
    assert_eq!((collection.offset, collection.sent), (5_000, 60));
}

#[test]
fn a_view_call_builds_only_the_cells_it_sends() {
    // Before the host asked, the first excerpt holds the cells the node
    // budget takes (two nodes each), and the source builds those and the
    // one that overflows the budget.
    let first = opened(None);
    let budget = (MAX_EXCERPT_NODES / 2).min(MAX_EXCERPT_ITEMS) as usize;
    assert_eq!(collection(&valid(&first)).sent as usize, budget);
    let built: usize = asked().iter().map(ExactSizeIterator::len).sum();
    assert_eq!(built, budget + 1, "the first excerpt");

    let scrolled = update(Vec::new(), excerpt(5_000, 60, None));
    let grid = collection(&valid(&scrolled));
    assert_eq!((grid.total, grid.offset, grid.sent), (10_000, 5_000, 60));
    let built: usize = asked().iter().map(ExactSizeIterator::len).sum();
    assert_eq!(built, 60, "the 60 cells asked for, as the ask is the limit");
}

#[test]
fn a_query_change_starts_at_the_top_and_filters_with_the_session_s_query() {
    opened(None);
    let answer = update(
        vec![WitEvent::QueryChanged("b9999".into())],
        excerpt(5_000, 60, Some("b10")),
    );
    let view = valid(&answer);
    assert_eq!(collection(&view).offset, 0);
    assert_eq!(cell_keys(&view).first().map(String::as_str), Some("b9999"));

    // The query stays with the session for later calls.
    let later = update(Vec::new(), excerpt(0, 60, None));
    assert!(later.render.is_none(), "the same matches, the same tree");
}

#[test]
fn a_select_effect_centres_the_excerpt_on_its_key() {
    opened(None);
    let answer = send(&ShelfMsg::Select("b7000".into()), excerpt(0, 50, None));
    assert_eq!(collection(&valid(&answer)).offset, 6_975);
    // The host still hears of it, to move its selection.
    let selected: Vec<&str> = answer
        .effects
        .iter()
        .map(|effect| match effect {
            crate::torchsnap::gadget::ui_types::Effect::Select(target) => target.key.as_str(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(selected, ["b7000"]);
}

#[test]
fn opening_centres_on_the_remembered_key() {
    let first = opened(Some(remembered(0, 50, Some("b7000"))));
    let offset = collection(&valid(&first)).offset;
    assert!(offset <= 7_000 && 7_000 < offset + 50, "{offset}");
}

#[test]
fn opening_takes_the_excerpt_the_host_asks_for() {
    let first = opened(Some(remembered(1_000, 20, None)));
    assert_eq!(collection(&valid(&first)).offset, 1_000);
}

/// A tree over the host's cap goes once, as it is: the host refuses it,
/// and the SDK's warn record names its node count.
#[test]
fn a_detail_too_large_beside_the_excerpt_is_sent_once_and_warned_of() {
    opened(None);
    // 1 200 detail texts in five groups and an excerpt of 250 cells of two
    // nodes: with the root, the grid, its placeholder of three nodes and
    // the detail the tree holds 1 711.
    let fits = send(&ShelfMsg::Detail(1_200), excerpt(0, 250, None));
    assert_eq!(collection(&valid(&fits)).sent, 250);

    // 1 500 texts in six groups and the 500 cells the excerpt's budget lets
    // through take 2 512 nodes.
    let over = send(&ShelfMsg::Detail(1_500), excerpt(0, 512, None));
    let tree = crate::tree::from_wit(over.render.as_ref().expect("a tree"));
    assert!(
        ui::Primitive::<String>::from_wire(&tree, Root::View, &Caps::HOST).is_err(),
        "the host refuses it"
    );
    let warned = Fakes::current().take_logs().into_iter().any(|record| {
        record
            .message
            .contains("has 2512 nodes, over the 2000 the host takes")
    });
    assert!(warned);

    let refused = send(&ShelfMsg::Detail(2_100), excerpt(0, 50, None));
    let tree = crate::tree::from_wit(refused.render.as_ref().expect("a tree"));
    assert!(
        ui::Primitive::<String>::from_wire(&tree, Root::View, &Caps::HOST).is_err(),
        "a detail of its own over the cap is refused"
    );
}

#[test]
fn a_tree_of_exactly_the_host_s_node_cap_keeps_its_excerpt() {
    opened(None);
    // 990 texts in four groups, the root, the grid, its placeholder of
    // three nodes, the detail and 500 cells of two nodes: 2 000 nodes,
    // which the host takes.
    let exact = send(&ShelfMsg::Detail(990), excerpt(0, 500, None));
    let tree = valid(&exact);
    assert_eq!(tree.node_count(), MAX_TREE_NODES);
    assert_eq!(collection(&tree).sent, 500);
    let warned = Fakes::current()
        .take_logs()
        .into_iter()
        .any(|record| record.message.contains("the host takes"));
    assert!(!warned);
}

// --- image bytes -------------------------------------------------------------------

#[test]
fn image_bytes_go_out_within_the_live_budget_and_once() {
    opened(None);
    let eight = MAX_IMAGE_BYTES as usize;
    assert_eq!(MAX_LIVE_IMAGE_BYTES, 4 * MAX_IMAGE_BYTES);

    let first = send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        excerpt(0, 50, None),
    );
    assert_eq!(
        sent_keys(&first),
        ["b0", "b1", "b2", "b3"],
        "the fifth does not fit"
    );
    assert!(first.wake.is_empty());

    let again = update(Vec::new(), excerpt(0, 50, None));
    assert!(again.images.is_empty(), "nothing is sent twice");

    let dropped = send(&ShelfMsg::Uncover(1), excerpt(0, 50, None));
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
        excerpt(0, 50, None),
    );
    // Scrolled away, the excerpt holds neither cover.
    let away = update(Vec::new(), excerpt(5_000, 50, None));
    assert!(away.images.is_empty());
    let back = update(Vec::new(), excerpt(0, 50, None));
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
        excerpt(0, 50, None),
    );
    let mut state = excerpt(0, 50, None);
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
        excerpt(0, 50, None),
    );
    let mut state = excerpt(0, 50, None);
    state.images_missing = vec!["b1".into()];
    let answer = update(Vec::new(), state);
    assert_eq!(sent_keys(&answer), ["b1"]);
}

#[test]
fn an_image_over_8_mib_is_never_sent() {
    opened(None);
    let too_large = MAX_IMAGE_BYTES as usize + 1;
    let answer = send(
        &ShelfMsg::Covers {
            count: 1,
            bytes: too_large,
        },
        excerpt(0, 50, None),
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
        .filter(|record| record.message.contains("there is room in"))
        .map(|record| record.message)
        .collect()
}

#[test]
fn a_visible_image_that_waits_for_room_is_recorded_once() {
    opened(None);
    let eight = MAX_IMAGE_BYTES as usize;

    send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        excerpt(0, 50, None),
    );
    let first = waiting_records();
    update(Vec::new(), excerpt(0, 50, None));
    let again = waiting_records();

    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("1 image of the view shelf"), "{first:?}");
    assert!(first[0].contains("\"b4\""), "{first:?}");
    assert_eq!(again, Vec::<String>::new(), "still the same wait");
}

#[test]
fn an_image_that_waits_again_after_it_was_sent_is_recorded_again() {
    opened(None);
    let eight = MAX_IMAGE_BYTES as usize;
    send(
        &ShelfMsg::Covers {
            count: 5,
            bytes: eight,
        },
        excerpt(0, 50, None),
    );
    let _ = waiting_records();

    let room = send(&ShelfMsg::Uncover(1), excerpt(0, 50, None));
    assert_eq!(sent_keys(&room), ["b4"], "the wait is over");
    let after_room = waiting_records();
    send(
        &ShelfMsg::Covers {
            count: 6,
            bytes: eight,
        },
        excerpt(0, 50, None),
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
        excerpt(5_000, 10, None),
    );
    let mut state = excerpt(895, 210, None);
    if let Some(collection) = state.collections.first_mut() {
        collection.visible = Some(crate::wit_ui_types::ItemRange {
            start: 1_000,
            count: 70,
        });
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
fn a_select_effect_of_the_open_centres_the_first_excerpt() {
    let first = opened_with(Some("b7000"), Some(remembered(0, 50, Some("b10"))));
    assert_eq!(
        collection(&valid(&first)).offset,
        6_975,
        "the effect wins over the remembered key"
    );
}
