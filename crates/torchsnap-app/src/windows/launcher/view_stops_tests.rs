// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stops of a view, the selection's rules and the arithmetic of the
//! page keys and the scroll.

use std::sync::Arc;

use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::ui::geometry::{CollectionGeometry, LayoutGeometry, RowSize, SectionSpan};
use torchsnap_gadget_ui::ui::layout::{ROW_HEIGHT, SECTION_HEADER_HEIGHT};
use torchsnap_gadget_ui_host::model::Icons;
use torchsnap_gadget_ui_host::model::ValidView;

use super::super::results::ListState;
use super::gadget_view::list_layout;
use super::*;
use crate::ports::launcher::EntryIcon;
use torchsnap_gadget_ui_host::ValidateView as _;

/// `node` as the host's validator passes a view.
pub(super) fn view_of(node: ui::Node<String>) -> Arc<ValidView<EntryIcon>> {
    Arc::new(
        node.validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value,
    )
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn item(name: &String) -> ui::Item<String> {
    ui::item(name.as_str(), name.as_str()).primary("Copy", format!("copy {name}"))
}

/// An inline over a list of two sections, `fruit` and `tools`.
fn calc_view(fruit: &[String], tools: &[String]) -> Arc<ValidView<EntryIcon>> {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", "4", ui::text("4")).primary("Copy", "copy result".to_owned()))
        .child(
            ui::list("Things")
                .section("Fruit", fruit, |name| name.as_str(), item)
                .section("Tools", tools, |name| name.as_str(), item)
                .filter_matcher(),
        )
        .into();
    view_of(node)
}

fn stops_of(view: &ValidView<EntryIcon>, query: &str) -> (ViewStops, Option<ListLayout>) {
    let collection = view.collection();
    let filtered = collection.and_then(|collection| collection.filter_by(query));
    let layout = collection.map(|collection| {
        list_layout(
            collection,
            filtered.as_ref(),
            super::gadget_view::LIST_WIDTH,
        )
    });
    (stops(view, layout.as_ref(), filtered.as_ref()), layout)
}

fn item_stop(key: &str) -> StopKey {
    StopKey::Item(key.to_owned())
}

#[test]
fn the_inline_comes_first_and_the_items_follow_in_list_order() {
    let view = calc_view(&names(&["apple", "banana"]), &names(&["hammer"]));
    let (stops, _) = stops_of(&view, "");
    assert_eq!(
        stops.to_vec(),
        [
            StopKey::Inline("result".into()),
            item_stop("apple"),
            item_stop("banana"),
            item_stop("hammer")
        ]
    );
}

#[test]
fn the_matcher_leaves_only_the_items_that_match_and_an_empty_result_is_a_stop() {
    let view = calc_view(&names(&["apple", "banana"]), &names(&["hammer"]));
    let (stops, _) = stops_of(&view, "ban");
    assert_eq!(
        stops.to_vec(),
        [StopKey::Inline("result".into()), item_stop("banana")]
    );
    let (stops, _) = stops_of(&view, "zzz");
    assert_eq!(
        stops.to_vec(),
        [StopKey::Inline("result".into()), StopKey::Empty],
        "No matches"
    );
}

#[test]
fn an_empty_list_with_an_empty_state_has_that_state_as_its_stop() {
    let nothing: Vec<String> = Vec::new();
    let node: ui::Node<String> = ui::list("Notes")
        .items(&nothing, |name| name.as_str(), item)
        .empty(ui::empty("No notes"))
        .into();
    let view = view_of(node);
    assert_eq!(stops_of(&view, "").0.to_vec(), [StopKey::Empty]);
}

#[test]
fn an_inert_slot_is_a_stop_by_its_place() {
    let node: ui::Node<String> = ui::list("Notes")
        .item(ui::item("a", "A"))
        .item(ui::item("a", "Again"))
        .into();
    let view = view_of(node);
    assert_eq!(
        stops_of(&view, "").0.to_vec(),
        [item_stop("a"), StopKey::Inert(1)]
    );
    assert_eq!(StopKey::Inert(1).selection(), None);
    assert_eq!(item_stop("a").selection().as_deref(), Some("a"));
}

#[test]
fn the_initial_stop_is_the_inline_else_the_named_item_else_the_first() {
    let view = calc_view(&names(&["apple"]), &names(&["hammer"]));
    let (stops, _) = stops_of(&view, "");
    assert_eq!(
        initial_stop(&view, &stops),
        Some(StopKey::Inline("result".into()))
    );

    let fruit = names(&["apple", "banana"]);
    let node: ui::Node<String> = ui::list("Fruit")
        .items(&fruit, |name| name.as_str(), item)
        .initial("banana")
        .into();
    let named = view_of(node);
    let (stops, _) = stops_of(&named, "");
    assert_eq!(initial_stop(&named, &stops), Some(item_stop("banana")));

    let node: ui::Node<String> = ui::list("Fruit")
        .items(&fruit, |name| name.as_str(), item)
        .into();
    let plain = view_of(node);
    let (stops, _) = stops_of(&plain, "");
    assert_eq!(initial_stop(&plain, &stops), Some(item_stop("apple")));
}

#[test]
fn the_selection_follows_its_key_and_a_gone_key_clamps_by_place() {
    let stops = ViewStops::listed(None, &["a", "b", "c"]);
    assert_eq!(follow(&item_stop("b"), 9, &stops), Some(item_stop("b")));
    assert_eq!(follow(&item_stop("x"), 1, &stops), Some(item_stop("b")));
    assert_eq!(follow(&item_stop("x"), 7, &stops), Some(item_stop("c")));
    assert_eq!(follow(&item_stop("x"), 0, &ViewStops::default()), None);
}

#[test]
fn the_arrows_move_between_the_inline_and_the_items() {
    let stops = ViewStops::listed(Some("r"), &["a", "b"]);
    let inline = StopKey::Inline("r".into());
    assert_eq!(step(&stops, Some(&inline), 1), Some(item_stop("a")));
    assert_eq!(
        step(&stops, Some(&item_stop("a")), -1),
        Some(inline.clone())
    );
    assert_eq!(step(&stops, Some(&inline), -1), Some(inline), "clamped");
    assert_eq!(step(&stops, Some(&item_stop("b")), 1), Some(item_stop("b")));
}

/// The geometry of an inline 60 points tall at the top and a list whose
/// top is 80 points down.
fn geometry_of<'a>(
    stops: &'a ViewStops,
    layout: Option<&'a ListLayout>,
    height: f32,
) -> StopGeometry<'a> {
    StopGeometry {
        stops,
        layout,
        measure: SurfaceMeasure {
            list_top: 80.0,
            inline: Some((0.0, 60.0)),
            height,
            above: 0.0,
            list_viewport: None,
        },
    }
}

#[test]
fn a_rows_place_counts_the_section_headers_above_it() {
    let view = calc_view(&names(&["apple", "banana"]), &names(&["hammer"]));
    let (stops, layout) = stops_of(&view, "");
    let geometry = geometry_of(&stops, layout.as_ref(), 1000.0);
    assert_eq!(
        geometry.span(&StopKey::Inline("result".into())),
        (0.0, 60.0)
    );
    assert_eq!(
        geometry.span(&item_stop("apple")),
        (80.0 + SECTION_HEADER_HEIGHT, ROW_HEIGHT)
    );
    assert_eq!(
        geometry.span(&item_stop("hammer")),
        (
            80.0 + 2.0 * SECTION_HEADER_HEIGHT + 2.0 * ROW_HEIGHT,
            ROW_HEIGHT
        )
    );
}

fn long_view(count: usize) -> (Arc<ValidView<EntryIcon>>, Vec<String>) {
    let fruit: Vec<String> = (0..count).map(|index| format!("f{index:02}")).collect();
    (calc_view(&fruit, &names(&["hammer"])), fruit)
}

#[test]
fn page_down_moves_by_the_room_in_points_over_a_section_header() {
    let (view, _) = long_view(20);
    let (stops, layout) = stops_of(&view, "");
    let geometry = geometry_of(&stops, layout.as_ref(), 5000.0);
    let room = 4.0 * ROW_HEIGHT;

    // From the first fruit, 4 rows of room move 4 rows (plan 9.6 O20).
    assert_eq!(
        geometry.page_down(&item_stop("f00"), room),
        Some(item_stop("f04"))
    );
    // From the inline, the room ends inside the first rows.
    let from_inline = geometry.page_down(&StopKey::Inline("result".into()), room);
    assert_eq!(from_inline, Some(item_stop("f01")));
    // Over the Tools header the step loses the header's height.
    let near_end = geometry.page_down(&item_stop("f18"), room);
    assert_eq!(near_end, Some(item_stop("hammer")));
    assert_eq!(
        geometry.page_up(&item_stop("f03"), room),
        Some(item_stop("f00"))
    );
    assert_eq!(
        geometry.page_up(&item_stop("f00"), room),
        Some(StopKey::Inline("result".into()))
    );
}

#[test]
fn the_scroll_keeps_the_selected_stop_in_sight_and_a_tall_header_scrolls_out() {
    let (view, _) = long_view(20);
    let (stops, layout) = stops_of(&view, "");
    let geometry = geometry_of(&stops, layout.as_ref(), 2000.0);
    let room = 3.0 * ROW_HEIGHT;

    assert_eq!(
        geometry.scroll_to_show(&StopKey::Inline("result".into()), 500.0, room),
        0.0
    );
    let (top, height) = geometry.span(&item_stop("f10"));
    let scroll = geometry.scroll_to_show(&item_stop("f10"), 0.0, room);
    assert_eq!(scroll, top + height - room, "scrolled just enough");
    assert!(scroll > 80.0, "what stands above the list scrolled out");
    assert_eq!(
        geometry.scroll_to_show(&item_stop("f10"), scroll, room),
        scroll,
        "a stop in sight keeps the scroll"
    );
    assert_eq!(geometry.max_scroll(room), 2000.0 - room);
}

#[test]
fn a_stop_and_a_surface_stop_name_each_other() {
    let view = calc_view(&names(&["apple"]), &names(&["hammer"]));
    for stop in [StopKey::Inline("result".into()), item_stop("hammer")] {
        let surface = surface_stop(&stop, &view).expect("on the surface");
        assert_eq!(stop_of(surface, &view), Some(stop));
    }
    assert_eq!(
        surface_stop(&item_stop("hammer"), &view),
        Some(SurfaceStop::Item(1))
    );
}

#[test]
fn a_stops_footer_lists_its_filled_slots_under_its_title() {
    let view = calc_view(&names(&["apple"]), &names(&["hammer"]));
    let (actions, title) = stop_actions(&item_stop("apple"), &view).expect("an item");
    assert_eq!(title, "apple");
    assert_eq!(actions, [Action::labeled(ActionSlot::Primary, "Copy")]);
    let (_, inline_title) =
        stop_actions(&StopKey::Inline("result".into()), &view).expect("the inline");
    assert_eq!(inline_title, "4");
    assert_eq!(stop_actions(&StopKey::Inert(0), &view), None);
    assert_eq!(launcher_slot(Slot::OpenSettings), ActionSlot::OpenSettings);
}

fn stop_path(stop: &StopKey, view: &ValidView<EntryIcon>, slot: ActionSlot) -> Option<String> {
    stop_action(stop, view, slot).map(|action| action.path)
}

#[test]
fn a_slots_path_is_the_stops_own_and_an_unfilled_slot_has_none() {
    let view = calc_view(&names(&["apple"]), &names(&["hammer"]));
    let inline = StopKey::Inline("result".into());
    let inline_path = stop_path(&inline, &view, ActionSlot::Primary).expect("filled");
    let apple_path = stop_path(&item_stop("apple"), &view, ActionSlot::Primary).expect("filled");
    let hammer_path = stop_path(&item_stop("hammer"), &view, ActionSlot::Primary).expect("filled");
    assert_eq!(inline_path, view.inline().expect("an inline").path());
    assert_ne!(apple_path, hammer_path);
    assert_eq!(
        stop_path(&item_stop("apple"), &view, ActionSlot::Delete),
        None
    );
    assert_eq!(
        stop_path(&item_stop("pear"), &view, ActionSlot::Primary),
        None
    );
    assert_eq!(
        stop_path(&StopKey::Inert(0), &view, ActionSlot::Primary),
        None
    );
}

#[test]
fn an_empty_state_runs_its_action_by_enter_only() {
    let nothing: Vec<String> = Vec::new();
    let node: ui::Node<String> = ui::list("Notes")
        .items(&nothing, |name| name.as_str(), item)
        .empty(ui::empty("No notes").action("New note", "new".to_owned()))
        .into();
    let view = view_of(node);
    let path = stop_path(&StopKey::Empty, &view, ActionSlot::Primary).expect("its action");
    assert_eq!(path, view.collection().expect("a list").empty_path());
    assert_eq!(stop_path(&StopKey::Empty, &view, ActionSlot::Copy), None);
}

#[test]
fn a_stops_fingerprint_follows_what_it_shows_and_a_missing_stop_has_none() {
    let before = calc_view(&names(&["apple"]), &names(&["hammer"]));
    let same = calc_view(&names(&["apple"]), &names(&["hammer"]));
    let apple = item_stop("apple");
    assert_eq!(
        stop_fingerprint(&apple, &before),
        stop_fingerprint(&apple, &same)
    );
    let renamed: ui::Node<String> = ui::list("Things")
        .item(ui::item("apple", "Apple pie").primary("Copy", "copy apple".to_owned()))
        .into();
    assert_ne!(
        stop_fingerprint(&apple, &before),
        stop_fingerprint(&apple, &view_of(renamed))
    );
    assert_eq!(stop_fingerprint(&item_stop("pear"), &before), None);
    assert!(stop_fingerprint(&StopKey::Inline("result".into()), &before).is_some());
    assert_eq!(stop_fingerprint(&StopKey::Empty, &before), None);
}

#[test]
fn a_stop_action_says_whether_it_asks_for_a_confirmation() {
    let books = names(&["dune"]);
    let node: ui::Node<String> = ui::list("Books")
        .items(
            &books,
            |book| book.as_str(),
            |book| {
                ui::item(book.as_str(), book.as_str())
                    .primary("Open", format!("open {book}"))
                    .delete(
                        torchsnap_gadget_ui::Action::new(format!("delete {book}")).destructive(),
                    )
            },
        )
        .into();
    let view = view_of(node);
    let dune = item_stop("dune");
    let delete = stop_action(&dune, &view, ActionSlot::Delete).expect("filled");
    let open = stop_action(&dune, &view, ActionSlot::Primary).expect("filled");
    assert!(delete.destructive);
    assert!(!open.destructive);
    assert_eq!(delete.path, open.path, "both run on the same stop");

    let (actions, _) = stop_actions(&dune, &view).expect("an item");
    assert_eq!(
        actions,
        [
            Action::labeled(ActionSlot::Primary, "Open"),
            Action::unlabeled(ActionSlot::Delete).destructive(),
        ],
        "the footer's slots carry the flag too"
    );
}

// ---- a long list ----

/// A list of 10 000 letters of which the tree holds `l5000` to `l5049`.
fn windowed_view() -> Arc<ValidView<EntryIcon>> {
    let letters: Vec<String> = (0..10_000).map(|n| format!("l{n}")).collect();
    let request = torchsnap_gadget_ui::window::WindowRequest {
        start: 5_000,
        count: 50,
        ..torchsnap_gadget_ui::window::WindowRequest::default()
    };
    // The list turns into a node inside the scope, as in a view's `view`.
    torchsnap_gadget_ui::window::scope(request, || {
        view_of(
            ui::list("Letters")
                .items(&letters, |name| name.as_str(), item)
                .into(),
        )
    })
}

#[test]
fn a_long_lists_stops_are_its_places_held_or_not() {
    let view = windowed_view();
    let (stops, _) = stops_of(&view, "");
    assert_eq!(stops.len(), 10_000);
    assert_eq!(stops.get(5_010), Some(item_stop("l5010")));
    assert_eq!(stops.get(20), Some(StopKey::Pending(20)));
    assert_eq!(stops.position(&item_stop("l5010")), Some(5_010));
    assert_eq!(stops.position(&StopKey::Pending(5_010)), None, "it is held");
}

#[test]
fn a_held_place_and_its_surface_stop_name_each_other_by_their_place_in_the_whole_list() {
    let view = windowed_view();
    assert_eq!(
        stop_of(SurfaceStop::Item(5_010), &view),
        Some(item_stop("l5010")),
        "hover or click on place 5 010 selects the held item there"
    );
    assert_eq!(
        surface_stop(&item_stop("l5010"), &view),
        Some(SurfaceStop::Item(5_010))
    );
    assert_eq!(
        stop_of(SurfaceStop::Item(20), &view),
        Some(StopKey::Pending(20))
    );
    assert_eq!(stop_of(SurfaceStop::Item(10_000), &view), None);
}

#[test]
fn page_down_in_a_long_list_moves_by_a_page_of_places() {
    let view = windowed_view();
    let (stops, layout) = stops_of(&view, "");
    let geometry = StopGeometry {
        stops: &stops,
        layout: layout.as_ref(),
        measure: SurfaceMeasure {
            list_top: 0.0,
            inline: None,
            height: 10_000.0 * ROW_HEIGHT,
            above: 0.0,
            list_viewport: None,
        },
    };
    assert_eq!(
        geometry.page_down(&StopKey::Pending(0), 4.0 * ROW_HEIGHT),
        Some(StopKey::Pending(4))
    );
    assert_eq!(
        geometry.page_up(&StopKey::Pending(9_999), 4.0 * ROW_HEIGHT),
        Some(StopKey::Pending(9_995))
    );
}

// =========================================================
// The result list's rows against a view's rows
// =========================================================

const ROW_COUNTS: [usize; 6] = [1, 2, 5, 8, 9, 20];
const PAGES: [usize; 4] = [1, 3, 5, 8];

/// The stops and the layout of `count` untitled rows of the single row
/// height, with an inline stop above them when `inline` is set: what a view
/// shows for as many rows as the result list holds.
fn plain_rows(count: usize, inline: bool) -> (ViewStops, ListLayout) {
    let keys: Vec<String> = (0..count).map(|index| format!("r{index:02}")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let layout = ListLayout {
        order: ListOrder::Whole(count),
        geometry: CollectionGeometry::new(
            &[SectionSpan {
                titled: false,
                count: count as u32,
            }],
            LayoutGeometry::Rows(RowSize::Single),
        ),
    };
    (ViewStops::listed(inline.then_some("inline"), &keys), layout)
}

fn row_stop(index: usize) -> StopKey {
    item_stop(&format!("r{index:02}"))
}

/// The geometry of `plain_rows` with the rows' top at the surface's top.
fn rows_geometry<'a>(
    stops: &'a ViewStops,
    layout: &'a ListLayout,
    count: usize,
) -> StopGeometry<'a> {
    StopGeometry {
        stops,
        layout: Some(layout),
        measure: SurfaceMeasure {
            list_top: 0.0,
            inline: None,
            height: count as f32 * ROW_HEIGHT,
            above: 0.0,
            list_viewport: None,
        },
    }
}

/// The result list's states over `count` rows with `page` rows shown: a
/// selection on each row, once with the window where the selection put it
/// and once after the wheel moved it a row either way.
fn list_states(count: usize, page: usize) -> Vec<ListState> {
    let mut states = Vec::new();
    for from in 0..count {
        let mut base = ListState::default();
        base.set_page_size(page, count);
        base.select(from, count);
        states.push(base);
        for delta in [1.0, -1.0] {
            let mut wheeled = base;
            if wheeled.wheel(delta, count) {
                states.push(wheeled);
            }
        }
    }
    states
}

#[test]
fn a_list_of_rows_and_a_view_with_equal_stops_page_identically() {
    for inline in [false, true] {
        for count in ROW_COUNTS {
            let (stops, layout) = plain_rows(count, inline);
            let geometry = rows_geometry(&stops, &layout, count);
            let row_of = |stop: Option<StopKey>| stop.and_then(|stop| stops.list_position(&stop));
            for page in PAGES {
                let room = page as f32 * ROW_HEIGHT;
                for state in list_states(count, page) {
                    let from = state.selected();
                    let case = format!("row {from} of {count}, page {page}, inline {inline}");

                    let mut down = state;
                    down.move_by(page as isize, count);
                    assert_eq!(
                        row_of(geometry.page_down(&row_stop(from), room)),
                        Some(down.selected()),
                        "PageDown from {case}"
                    );

                    let up = geometry.page_up(&row_stop(from), room);
                    if inline && from == 0 {
                        assert_eq!(
                            up,
                            Some(StopKey::Inline("inline".into())),
                            "PageUp from the first row reaches the inline: {case}"
                        );
                    } else {
                        let mut back = state;
                        back.move_by(-(page as isize), count);
                        assert_eq!(row_of(up), Some(back.selected()), "PageUp from {case}");
                    }

                    let mut next = state;
                    next.move_by(1, count);
                    assert_eq!(
                        row_of(step(&stops, Some(&row_stop(from)), 1)),
                        Some(next.selected()),
                        "Down from {case}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_window_follows_a_page_key_like_scroll_to_show() {
    for count in ROW_COUNTS {
        let (stops, layout) = plain_rows(count, false);
        let geometry = rows_geometry(&stops, &layout, count);
        for page in PAGES {
            let room = page as f32 * ROW_HEIGHT;
            for state in list_states(count, page) {
                let from = row_stop(state.selected());
                let before = state.visible(count).start as f32 * ROW_HEIGHT;
                for (delta, target) in [
                    (page as isize, geometry.page_down(&from, room)),
                    (-(page as isize), geometry.page_up(&from, room)),
                ] {
                    let mut moved = state;
                    moved.move_by(delta, count);
                    let target = target.expect("rows to page to");
                    assert_eq!(
                        moved.visible(count).start as f32 * ROW_HEIGHT,
                        geometry.scroll_to_show(&target, before, room),
                        "window after {delta:+} from row {} of {count}, page {page}, \
                         window at {}",
                        state.selected(),
                        state.visible(count).start
                    );
                }
            }
        }
    }
}

#[test]
fn the_inline_stop_pages_like_a_view_paged_from_its_inline() {
    // The inline stands above the list and does not scroll, so the list's
    // pane is the page's rows and the geometry starts at the first row.
    for count in [0, 1, 2, 5, 8, 9, 20] {
        let (stops, layout) = plain_rows(count, true);
        for page in PAGES {
            let geometry = StopGeometry {
                stops: &stops,
                layout: Some(&layout),
                measure: SurfaceMeasure {
                    list_top: 0.0,
                    inline: None,
                    height: count as f32 * ROW_HEIGHT,
                    above: 56.0,
                    list_viewport: None,
                },
            };
            let target = geometry
                .page_down(&StopKey::Inline("inline".into()), page as f32 * ROW_HEIGHT)
                .expect("a stop to page to");

            // The result list shows the first row and moves down a page
            // less one.
            let mut list = ListState::default();
            list.set_page_size(page, count);
            list.select_first();
            list.move_by(page as isize - 1, count);
            let expected = (count > 0).then(|| list.selected());
            let reached = stops.list_position(&target);
            assert_eq!(reached, expected, "{count} rows, page {page}");
            if count == 0 {
                assert_eq!(target, StopKey::Inline("inline".into()), "no rows to enter");
            }
        }
    }
}

#[test]
fn the_scroll_moves_only_as_far_as_the_shown_stop_needs() {
    let (stops, layout) = plain_rows(20, false);
    let geometry = StopGeometry {
        stops: &stops,
        layout: Some(&layout),
        measure: SurfaceMeasure {
            list_top: 0.0,
            inline: None,
            height: 20.0 * ROW_HEIGHT,
            above: 0.0,
            list_viewport: None,
        },
    };
    let viewport = 5.0 * ROW_HEIGHT;
    let row = |index: usize| stops.get(index).expect("a row");
    // A row that ends exactly where the viewport does is in sight.
    assert_eq!(geometry.scroll_to_show(&row(4), 0.0, viewport), 0.0);
    // One that ends a row past it moves the scroll by that row, and one
    // far below by what it takes to end at the viewport's end.
    assert_eq!(geometry.scroll_to_show(&row(5), 0.0, viewport), ROW_HEIGHT);
    assert_eq!(
        geometry.scroll_to_show(&row(10), 0.0, viewport),
        6.0 * ROW_HEIGHT
    );
    // A row inside the viewport leaves a scroll that is not at the top as it
    // is.
    assert_eq!(
        geometry.scroll_to_show(&row(4), 2.0 * ROW_HEIGHT, viewport),
        2.0 * ROW_HEIGHT
    );
    // A row above the viewport moves it up to the row's top.
    assert_eq!(
        geometry.scroll_to_show(&row(2), 8.0 * ROW_HEIGHT, viewport),
        2.0 * ROW_HEIGHT
    );
}

#[test]
fn a_result_row_is_as_tall_as_a_single_row_of_a_view() {
    assert_eq!(
        RowSize::Single.points(),
        torchsnap_ui::list::ListRow::HEIGHT
    );
}

#[test]
fn a_result_list_builds_the_stops_of_its_rows() {
    let rows = ResultStops::new(Some("calc"), 3);
    assert_eq!(
        rows.geometry().stops.to_vec(),
        [
            StopKey::Inline("calc".into()),
            StopKey::Inert(0),
            StopKey::Inert(1),
            StopKey::Inert(2)
        ]
    );
    assert_eq!(rows.inline(), Some(StopKey::Inline("calc".into())));
    assert_eq!(rows.row(2), StopKey::Inert(2));
    assert_eq!(rows.row_of(&StopKey::Inert(2)), Some(2));
    assert_eq!(rows.row_of(&StopKey::Inline("calc".into())), None);

    let bare = ResultStops::new(None, 0);
    assert_eq!(bare.geometry().stops.len(), 0);
    assert_eq!(bare.inline(), None);
}

#[test]
fn the_stops_of_a_result_list_page_like_a_views_rows() {
    for inline in [false, true] {
        for count in ROW_COUNTS {
            let (view_stops, layout) = plain_rows(count, inline);
            let view = rows_geometry(&view_stops, &layout, count);
            let results = ResultStops::new(inline.then_some("inline"), count);
            let geometry = results.geometry();
            for page in PAGES {
                let room = page as f32 * ROW_HEIGHT;
                for from in 0..count {
                    let case = format!("row {from} of {count}, page {page}, inline {inline}");
                    let place = |stop: Option<StopKey>, stops: &ViewStops| {
                        stop.and_then(|stop| stops.list_position(&stop))
                    };
                    assert_eq!(
                        place(geometry.page_down(&results.row(from), room), geometry.stops),
                        place(view.page_down(&row_stop(from), room), &view_stops),
                        "PageDown from {case}"
                    );
                    let up = geometry.page_up(&results.row(from), room);
                    let view_up = view.page_up(&row_stop(from), room);
                    assert_eq!(
                        up.as_ref().map(|stop| matches!(stop, StopKey::Inline(_))),
                        view_up
                            .as_ref()
                            .map(|stop| matches!(stop, StopKey::Inline(_))),
                        "PageUp reaches the inline alike from {case}"
                    );
                    assert_eq!(
                        place(up, geometry.stops),
                        place(view_up, &view_stops),
                        "PageUp from {case}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_rows_of_a_page_follow_the_room() {
    // Rows of 56 points: a room below one row still holds one, and a room
    // holds as many rows as divide into it.
    for (room, rows) in [
        (-10.0, 1),
        (0.0, 1),
        (55.9, 1),
        (56.0, 1),
        (111.9, 1),
        (112.0, 2),
        (448.0, 8),
        (1000.0, 17),
    ] {
        assert_eq!(ResultStops::rows_in(room), rows, "room {room}");
    }
}

// =========================================================
// Stops beside the list, grids and the keys that find no cell
// =========================================================

#[test]
fn a_list_holds_no_place_for_the_inline_or_the_empty_state() {
    let stops = ViewStops::listed(Some("r"), &["a", "b"]);
    let list = stops.list.as_ref().expect("a list");
    assert_eq!(list.position(&StopKey::Inline("r".into())), None);
    assert_eq!(list.position(&StopKey::Empty), None);
    assert_eq!(list.position(&item_stop("b")), Some(1));
    assert_eq!(list.position(&StopKey::Inert(0)), Some(0));
}

#[test]
fn the_empty_state_takes_the_room_below_the_list_top() {
    let stops = ViewStops {
        empty: true,
        ..ViewStops::default()
    };
    assert_eq!(
        geometry_of(&stops, None, 500.0).span(&StopKey::Empty),
        (80.0, 420.0)
    );
    assert_eq!(
        geometry_of(&stops, None, 50.0).span(&StopKey::Empty),
        (80.0, 0.0),
        "a surface shorter than the list's top leaves no height"
    );
}

#[test]
fn a_stop_the_geometry_does_not_place_stands_at_the_list_top_with_no_height() {
    let (stops, layout) = plain_rows(3, false);
    let geometry = geometry_of(&stops, Some(&layout), 1000.0);
    assert_eq!(geometry.span(&item_stop("ghost")), (80.0, 0.0), "not held");
    let without_layout = geometry_of(&stops, None, 1000.0);
    assert_eq!(
        without_layout.span(&row_stop(1)),
        (80.0, 0.0),
        "a list without a layout has no rows to measure"
    );
}

#[test]
fn without_a_layout_the_page_keys_step_to_the_next_and_the_previous_stop() {
    let stops = ViewStops::listed(Some("r"), &["a", "b", "c"]);
    let geometry = geometry_of(&stops, None, 1000.0);
    let room = 4.0 * ROW_HEIGHT;
    assert_eq!(
        geometry.page_down(&StopKey::Inline("r".into()), room),
        Some(item_stop("a"))
    );
    assert_eq!(
        geometry.page_down(&item_stop("a"), room),
        Some(item_stop("b"))
    );
    assert_eq!(
        geometry.page_down(&item_stop("c"), room),
        Some(item_stop("c")),
        "the last stop stays"
    );
    assert_eq!(
        geometry.page_up(&item_stop("c"), room),
        Some(item_stop("b"))
    );
    assert_eq!(
        geometry.page_up(&StopKey::Inline("r".into()), room),
        Some(StopKey::Inline("r".into()))
    );
}

#[test]
fn up_and_down_move_by_cell_and_clamp_from_the_inline() {
    let (stops, layout) = plain_rows(3, true);
    let geometry = rows_geometry(&stops, &layout, 3);
    let inline = StopKey::Inline("inline".into());
    assert_eq!(geometry.down(&row_stop(0)), Some(row_stop(1)));
    assert_eq!(geometry.down(&row_stop(2)), None, "nothing below the last");
    assert_eq!(geometry.up(&row_stop(2)), Some(row_stop(1)));
    assert_eq!(geometry.up(&row_stop(0)), Some(inline.clone()));
    // The inline stands outside the list: the arrows step through the stops.
    assert_eq!(geometry.down(&inline), Some(row_stop(0)));
    assert_eq!(geometry.up(&inline), Some(inline));

    let (bare, bare_layout) = plain_rows(3, false);
    assert_eq!(
        rows_geometry(&bare, &bare_layout, 3).up(&row_stop(0)),
        None,
        "no inline above the first row"
    );
}

#[test]
fn a_stop_past_the_end_of_the_geometry_has_no_cell_to_go_to() {
    // Three stops over a geometry of two rows: the third has no place in it.
    let (stops, _) = plain_rows(3, false);
    let (_, short) = plain_rows(2, false);
    let geometry = rows_geometry(&stops, &short, 2);
    assert_eq!(geometry.up(&row_stop(2)), None);
    assert_eq!(geometry.down(&row_stop(2)), None);
    assert_eq!(
        geometry.page_up(&row_stop(2), 4.0 * ROW_HEIGHT),
        Some(row_stop(1)),
        "a page key still moves to the previous stop"
    );
}

#[test]
fn an_inert_slot_and_the_empty_state_are_the_stops_of_their_surface_stops() {
    let node: ui::Node<String> = ui::list("Notes")
        .item(ui::item("a", "A"))
        .item(ui::item("a", "Again"))
        .into();
    let view = view_of(node);
    assert_eq!(
        stop_of(SurfaceStop::Item(1), &view),
        Some(StopKey::Inert(1))
    );
    assert_eq!(stop_of(SurfaceStop::Empty, &view), Some(StopKey::Empty));
}

#[test]
fn every_slot_of_the_model_has_the_launchers_slot() {
    for (slot, expected) in [
        (Slot::Primary, ActionSlot::Primary),
        (Slot::Secondary, ActionSlot::Secondary),
        (Slot::Copy, ActionSlot::Copy),
        (Slot::Reveal, ActionSlot::Reveal),
        (Slot::Delete, ActionSlot::Delete),
        (Slot::OpenSettings, ActionSlot::OpenSettings),
    ] {
        assert_eq!(launcher_slot(slot), expected);
    }
}

#[test]
fn a_place_without_an_item_has_no_fingerprint() {
    let view = windowed_view();
    assert_eq!(stop_fingerprint(&StopKey::Inert(3), &view), None);
    assert_eq!(stop_fingerprint(&StopKey::Pending(20), &view), None);
    assert!(stop_fingerprint(&item_stop("l5010"), &view).is_some());
}
