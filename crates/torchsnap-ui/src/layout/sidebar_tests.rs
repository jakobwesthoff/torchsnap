// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;

use gpui::{IntoElement, Modifiers, ParentElement, Styled, TestAppContext, div, px};

use super::*;
use crate::controls::testing::{focus_tab_stop, press};
use crate::test_support::probe;
use crate::test_support::scrollbars::SystemScrollbars;

/// A sidebar of an untitled group of two items and a group titled
/// "Gadgets" of two, in a window tall enough for all of them.
fn grouped() -> gpui::AnyElement {
    let item = |id: &'static str| SidebarItem::new(id, id);
    div()
        .h(px(400.))
        .child(
            Sidebar::new("nav")
                .group(SidebarGroup::new().item(item("a")).item(item("b")))
                .group(
                    SidebarGroup::new()
                        .title("Gadgets")
                        .item(item("c"))
                        .item(item("d")),
                ),
        )
        .into_any_element()
}

#[gpui::test]
fn the_groups_keep_their_gaps_in_the_scrolling_column(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, grouped);
    let top = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        f32::from(cx.debug_bounds(id).expect("the item").top())
    };
    let (a, b, c, d) = (
        top(cx, "sidebar-item-a"),
        top(cx, "sidebar-item-b"),
        top(cx, "sidebar-item-c"),
        top(cx, "sidebar-item-d"),
    );
    let step = f32::from(crate::theme::Metrics::standard().control_lg) + SidebarGroup::ITEM_GAP;
    assert_eq!(a, Sidebar::PADDING);
    assert_eq!(b - a, step);
    // The next group starts one `GROUP_GAP` below the last item, and
    // its first item sits below the heading.
    assert_eq!(
        c - b,
        f32::from(crate::theme::Metrics::standard().control_lg)
            + Sidebar::GROUP_GAP
            + SidebarGroup::TITLE_HEIGHT
            + SidebarGroup::ITEM_GAP
    );
    assert_eq!(d - c, step);
}

/// Too long for the sidebar even without an icon.
const LONG_NAME: &str = "A gadget whose author gave it a name that goes on and on forever";

const WHOLE_NAME: &str = "sidebar-whole-name";

fn long_named() -> gpui::AnyElement {
    div()
        .h(px(400.))
        .child(
            Sidebar::new("nav").group(
                SidebarGroup::new()
                    .item(SidebarItem::new("long", LONG_NAME).icon(Icon::fallback()))
                    .item(SidebarItem::new("next", "Next")),
            ),
        )
        .into_any_element()
}

#[gpui::test]
fn a_long_name_stays_on_one_line_inside_its_item(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_named);
    let item = cx.debug_bounds("sidebar-item-long").expect("the item");
    let label = cx
        .debug_bounds("sidebar-item-label-long")
        .expect("the label");
    assert_eq!(
        f32::from(item.size.height),
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
    assert!(
        label.size.height <= px(20.),
        "the label wrapped onto {:?} of height",
        label.size.height
    );
    assert!(
        label.right() <= item.right() - px(8.),
        "the label ends at {:?}, past the item's padding at {:?}",
        label.right(),
        item.right() - px(8.)
    );
    let next = cx.debug_bounds("sidebar-item-next").expect("the next item");
    assert!(item.bottom() <= next.top(), "the items overlap");
}

#[gpui::test]
fn a_cut_name_shows_in_full_over_its_item_as_soon_as_the_pointer_is_on_it(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_named);
    let item = cx.debug_bounds("sidebar-item-long").expect("the item");
    let next = cx.debug_bounds("sidebar-item-next").expect("the next item");
    assert!(cx.debug_bounds(WHOLE_NAME).is_none());

    // No clock advances: there is no delay.
    cx.simulate_mouse_move(item.center(), None, Modifiers::none());
    cx.run_until_parked();
    let whole = cx.debug_bounds(WHOLE_NAME).expect("the whole name");
    assert_eq!(whole.origin, item.origin);
    assert_eq!(whole.size.height, item.size.height);
    assert!(
        whole.right() > px(Sidebar::WIDTH),
        "it reaches over the page"
    );

    cx.simulate_mouse_move(next.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(WHOLE_NAME).is_none(),
        "a name that fits shows nothing more"
    );
}

#[gpui::test]
fn the_whole_name_leaves_with_the_pointer_that_moves_onto_the_page(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_named);
    let item = cx.debug_bounds("sidebar-item-long").expect("the item");
    cx.simulate_mouse_move(item.center(), None, Modifiers::none());
    cx.run_until_parked();
    let whole = cx.debug_bounds(WHOLE_NAME).expect("the whole name");

    let over_the_page = gpui::point(whole.right() - px(4.), whole.center().y);
    cx.simulate_mouse_move(over_the_page, None, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds(WHOLE_NAME).is_none());
}

#[gpui::test]
fn a_cut_name_shows_in_full_while_its_item_has_keyboard_focus(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_named);
    focus_tab_stop(cx, 1);
    assert!(cx.debug_bounds(WHOLE_NAME).is_some());
    press(cx, "down");
    cx.run_until_parked();
    assert!(cx.debug_bounds(WHOLE_NAME).is_none());
}

#[gpui::test]
fn a_whole_name_too_long_for_the_window_ends_inside_it(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_named);
    cx.simulate_resize(gpui::size(px(Sidebar::WIDTH + 60.), px(400.)));
    let item = cx.debug_bounds("sidebar-item-long").expect("the item");
    cx.simulate_mouse_move(item.center(), None, Modifiers::none());
    cx.run_until_parked();
    let whole = cx.debug_bounds(WHOLE_NAME).expect("the whole name");
    assert_eq!(whole.right(), px(Sidebar::WIDTH + 60. - Sidebar::PADDING));
}

#[gpui::test]
fn the_sidebar_has_its_width_and_pads_its_first_group(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav")
                    .group(SidebarGroup::new().item(SidebarItem::new("general", "General"))),
            )
            .into_any_element()
    });
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let item = cx.debug_bounds("sidebar-item-general").expect("the item");
    assert_eq!(f32::from(sidebar.size.width), Sidebar::WIDTH);
    assert_eq!(f32::from(sidebar.size.height), 400.0);
    assert_eq!(item.top() - sidebar.top(), px(Sidebar::PADDING));
}

#[gpui::test]
fn room_for_the_title_bar_pushes_the_groups_down(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav")
                    .under_title_bar(true)
                    .group(SidebarGroup::new().item(SidebarItem::new("general", "General"))),
            )
            .into_any_element()
    });
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let item = cx.debug_bounds("sidebar-item-general").expect("the item");
    assert_eq!(
        item.top() - sidebar.top(),
        px(Sidebar::PADDING + Sidebar::TITLE_BAR_INSET)
    );
}

#[test]
fn a_group_title_is_a_text_node_keyed_by_sidebar_and_position() {
    let mut first = SidebarGroup::new().title("Gadgets");
    let mut second = SidebarGroup::new().title("Gadgets");
    first.place = Some((ElementId::from("nav"), 0));
    second.place = Some((ElementId::from("nav"), 1));
    let (first, second) = (
        first.title_text().expect("a titled group has a text node"),
        second.title_text().expect("a titled group has a text node"),
    );
    assert_eq!(first.text().as_ref(), "Gadgets");
    assert_ne!(first.id(), second.id());
}

#[test]
fn a_group_without_a_title_has_no_text_node() {
    let mut group = SidebarGroup::new();
    group.place = Some((ElementId::from("nav"), 0));
    assert!(group.title_text().is_none());
}

#[test]
fn items_are_tabs_in_a_tab_list() {
    assert_eq!(list_accessible().role, Role::TabList);
    assert_eq!(
        SidebarItem::new("general", "General").accessible(),
        Accessible::labelled(Role::Tab, "General").selected(false)
    );
}

#[test]
fn the_selected_item_is_reported_selected() {
    let item = SidebarItem::new("general", "General");
    assert!(!item.is_selected());
    assert_eq!(item.accessible().selected, Some(false));
    let item = item.selected(true);
    assert!(item.is_selected());
    assert_eq!(item.accessible().selected, Some(true));
}

/// A sidebar of two items that records which one was activated.
fn navigation(log: &Rc<RefCell<Vec<&'static str>>>) -> impl Fn() -> gpui::AnyElement + 'static {
    let log = log.clone();
    move || {
        let (first, second) = (log.clone(), log.clone());
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav").group(
                    SidebarGroup::new()
                        .item(
                            SidebarItem::new("general", "General")
                                .selected(true)
                                .on_click(move |_, _| first.borrow_mut().push("general")),
                        )
                        .item(
                            SidebarItem::new("advanced", "Advanced")
                                .on_click(move |_, _| second.borrow_mut().push("advanced")),
                        ),
                ),
            )
            .into_any_element()
    }
}

#[gpui::test]
fn an_item_fires_on_click(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, navigation(&log));
    let advanced = cx.debug_bounds("sidebar-item-advanced").expect("the item");
    cx.simulate_click(advanced.center(), Modifiers::none());
    assert_eq!(*log.borrow(), ["advanced"]);
}

#[gpui::test]
fn the_selected_item_is_the_only_tab_stop_and_fires_on_enter_and_space(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, navigation(&log));
    focus_tab_stop(cx, 1);
    press(cx, "enter");
    // A second Tab has no other stop to go to.
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "space");
    assert_eq!(*log.borrow(), ["general", "general"]);
}

#[gpui::test]
fn down_and_up_move_focus_without_activating_and_wrap(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, navigation(&log));
    focus_tab_stop(cx, 1);
    cx.simulate_keystrokes("down");
    assert!(log.borrow().is_empty(), "an arrow only moves focus");
    press(cx, "enter");
    cx.simulate_keystrokes("down");
    press(cx, "enter");
    cx.simulate_keystrokes("up");
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["advanced", "general", "advanced"]);
}

#[gpui::test]
fn left_right_and_modified_arrows_do_nothing(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, navigation(&log));
    focus_tab_stop(cx, 1);
    for key in ["right", "left", "cmd-down", "alt-up"] {
        cx.simulate_keystrokes(key);
    }
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["general"]);
}

/// Two groups of two items, none selected.
fn two_groups(log: &Rc<RefCell<Vec<&'static str>>>) -> impl Fn() -> gpui::AnyElement + 'static {
    let log = log.clone();
    move || {
        let item = |id: &'static str| {
            let log = log.clone();
            SidebarItem::new(id, id).on_click(move |_, _| log.borrow_mut().push(id))
        };
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav")
                    .group(SidebarGroup::new().item(item("a")).item(item("b")))
                    .group(
                        SidebarGroup::new()
                            .title("Gadgets")
                            .item(item("c"))
                            .item(item("d")),
                    ),
            )
            .into_any_element()
    }
}

#[gpui::test]
fn without_a_selection_the_first_item_is_the_stop(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, two_groups(&log));
    focus_tab_stop(cx, 1);
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["a"]);
}

#[gpui::test]
fn the_arrows_run_through_the_groups_and_home_and_end_jump(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, two_groups(&log));
    focus_tab_stop(cx, 1);
    for _ in 0..2 {
        cx.simulate_keystrokes("down");
    }
    press(cx, "enter");
    cx.simulate_keystrokes("end");
    press(cx, "enter");
    cx.simulate_keystrokes("home");
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["c", "d", "a"]);
}

const SHORT_WINDOW: f32 = 200.0;
const LONG_LIST: usize = 12;

#[gpui::test]
fn the_ring_stands_off_the_focused_item_with_grown_corners_and_follows_the_arrows(
    cx: &mut TestAppContext,
) {
    use crate::controls::testing::{focus_first_tab_stop, press, ring_quad};
    use crate::focus_ring::REACH;

    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, two_groups(&log));
    let reach = px(REACH);
    focus_first_tab_stop(cx);
    for (selector, key) in [("sidebar-item-a", Some("down")), ("sidebar-item-b", None)] {
        if let Some(key) = key {
            // Down moves the focus to b, which the next pass checks.
            let item = cx.debug_bounds(selector).expect(selector);
            let (ring, radius) = ring_quad(cx).expect("a ring round the focused item");
            assert_eq!(
                ring.origin,
                item.origin - gpui::point(reach, reach),
                "{selector}"
            );
            assert_eq!(ring.size, item.size + gpui::size(reach * 2., reach * 2.));
            assert_eq!(radius, 8. + REACH, "{selector}");
            press(cx, key);
            cx.run_until_parked();
        } else {
            let item = cx.debug_bounds(selector).expect(selector);
            let (ring, _) = ring_quad(cx).expect("the ring moved with the focus");
            assert_eq!(
                ring.origin,
                item.origin - gpui::point(reach, reach),
                "{selector}"
            );
        }
    }
}

#[gpui::test]
fn the_ring_of_an_item_paints_over_the_selected_item_below_it(cx: &mut TestAppContext) {
    use crate::controls::testing::{fill_order, focus_first_tab_stop, press, ring_order};

    let (_, cx) = probe(cx, || {
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav").group(
                    SidebarGroup::new()
                        .item(SidebarItem::new("a", "a"))
                        .item(SidebarItem::new("b", "b").selected(true)),
                ),
            )
            .into_any_element()
    });
    // Tab reaches the selected item, and Up moves to the one above it,
    // 2 px away, closer than its ring reaches.
    focus_first_tab_stop(cx);
    press(cx, "up");
    cx.run_until_parked();
    let ring = ring_order(cx).expect("a ring round the focused item");
    let selected = fill_order(cx, "sidebar-item-b").expect("the selected item has a fill");
    assert!(
        ring > selected,
        "ring at {ring}, selected fill at {selected}"
    );
}

/// A sidebar of an unselected item "a" and a selected item "b".
fn one_selected() -> gpui::AnyElement {
    div()
        .h(px(400.))
        .child(
            Sidebar::new("nav").group(
                SidebarGroup::new()
                    .item(SidebarItem::new("a", "a"))
                    .item(SidebarItem::new("b", "b").selected(true)),
            ),
        )
        .into_any_element()
}

fn palette_of(cx: &mut gpui::VisualTestContext) -> Colors {
    cx.update(|_, cx| theme::palette(cx))
}

#[gpui::test]
fn the_selected_item_is_filled_with_the_sidebar_selection(cx: &mut TestAppContext) {
    use crate::test_support::ring::fill_colour;

    let (_, cx) = probe(cx, one_selected);
    let palette = palette_of(cx);
    assert_eq!(
        fill_colour(cx, "sidebar-item-b"),
        Some(palette.sidebar_selection)
    );
}

#[gpui::test]
fn an_item_under_the_pointer_is_filled_with_the_sidebar_hover(cx: &mut TestAppContext) {
    use crate::test_support::ring::fill_colour;

    let (_, cx) = probe(cx, one_selected);
    let palette = palette_of(cx);
    assert_eq!(
        fill_colour(cx, "sidebar-item-a"),
        None,
        "an item without pointer or selection has no fill"
    );
    let item = cx.debug_bounds("sidebar-item-a").expect("the item");
    cx.simulate_mouse_move(item.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        fill_colour(cx, "sidebar-item-a"),
        Some(palette.sidebar_hover)
    );
}

#[gpui::test]
fn the_hover_leaves_the_selected_fill_alone(cx: &mut TestAppContext) {
    use crate::test_support::ring::fill_colour;

    let (_, cx) = probe(cx, one_selected);
    let palette = palette_of(cx);
    let item = cx.debug_bounds("sidebar-item-b").expect("the item");
    cx.simulate_mouse_move(item.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        fill_colour(cx, "sidebar-item-b"),
        Some(palette.sidebar_selection)
    );
}

#[test]
fn a_selected_label_is_medium_and_primary_the_others_regular_and_secondary() {
    let palette = Colors::light();
    assert_eq!(
        label_style(true, &palette),
        (FontWeight::MEDIUM, palette.text)
    );
    assert_eq!(
        label_style(false, &palette),
        (FontWeight::NORMAL, palette.text_secondary)
    );
}

#[gpui::test]
fn the_heavier_label_of_the_selected_item_shifts_no_layout(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav").group(
                    SidebarGroup::new()
                        .item(SidebarItem::new("a", "General").icon(Icon::fallback()))
                        .item(
                            SidebarItem::new("b", "General")
                                .icon(Icon::fallback())
                                .selected(true),
                        ),
                ),
            )
            .into_any_element()
    });
    let size_of = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let bounds = cx.debug_bounds(id).expect("the element");
        (bounds.size, bounds.left())
    };
    assert_eq!(size_of(cx, "sidebar-item-a"), size_of(cx, "sidebar-item-b"));
    assert_eq!(
        size_of(cx, "sidebar-item-label-a"),
        size_of(cx, "sidebar-item-label-b"),
        "the label box keeps its size and left edge"
    );
}

/// A sidebar of `LONG_LIST` items in a window too short to show them
/// all, with item `selected` marked as the selection.
fn long_list(selected: Option<usize>, under_bar: bool) -> impl Fn() -> gpui::AnyElement + 'static {
    move || {
        div()
            .h(px(SHORT_WINDOW))
            .child(
                Sidebar::new("nav")
                    .under_title_bar(under_bar)
                    .group((0..LONG_LIST).fold(SidebarGroup::new(), |group, index| {
                        group.item(
                            SidebarItem::new(("entry", index), format!("Entry {index}"))
                                .selected(selected == Some(index)),
                        )
                    })),
            )
            .into_any_element()
    }
}

fn entry(cx: &mut gpui::VisualTestContext, index: usize) -> gpui::Bounds<gpui::Pixels> {
    // `debug_bounds` wants a `'static` selector.
    let selector: &'static str = Box::leak(format!("sidebar-item-entry-{index}").into());
    cx.debug_bounds(selector).expect("the item is laid out")
}

/// Delivers the frame in which a requested scroll takes effect.
fn settle(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn inside(item: gpui::Bounds<gpui::Pixels>, sidebar: gpui::Bounds<gpui::Pixels>) -> bool {
    item.top() >= sidebar.top() && item.bottom() <= sidebar.bottom()
}

#[gpui::test]
fn a_sidebar_taller_than_its_window_scrolls_to_its_last_item(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(None, false));
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    assert!(
        !inside(entry(cx, LONG_LIST - 1), sidebar),
        "the last item fits, the test list is too short"
    );
    cx.simulate_event(gpui::ScrollEvent {
        position: sidebar.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-1000.))),
        ..Default::default()
    });
    settle(cx);
    let last = entry(cx, LONG_LIST - 1);
    assert!(
        inside(last, sidebar),
        "the last item is at {last:?}, outside the sidebar {sidebar:?}"
    );
}

#[gpui::test]
fn a_selected_item_below_the_fold_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(Some(LONG_LIST - 1), false));
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let last = entry(cx, LONG_LIST - 1);
    assert!(
        inside(last, sidebar),
        "the selected item is at {last:?}, outside the sidebar {sidebar:?}"
    );
}

#[gpui::test]
fn a_redraw_leaves_the_position_the_person_scrolled_to(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    cx.simulate_event(gpui::ScrollEvent {
        position: sidebar.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-1000.))),
        ..Default::default()
    });
    settle(cx);
    let scrolled = entry(cx, 0).top();
    assert!(scrolled < sidebar.top(), "the list did not scroll");
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(entry(cx, 0).top(), scrolled);
}

#[gpui::test]
fn a_selection_that_moves_below_the_fold_is_scrolled_into_view(cx: &mut TestAppContext) {
    let selected = Rc::new(std::cell::Cell::new(0));
    let (_, cx) = probe(cx, {
        let selected = selected.clone();
        move || long_list(Some(selected.get()), false)()
    });
    settle(cx);
    selected.set(LONG_LIST - 1);
    cx.update(|window, _| window.refresh());
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let last = entry(cx, LONG_LIST - 1);
    assert!(
        inside(last, sidebar),
        "the selected item is at {last:?}, outside the sidebar {sidebar:?}"
    );
}

#[gpui::test]
fn an_arrow_to_an_item_below_the_fold_scrolls_it_into_view(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    focus_tab_stop(cx, 1);
    cx.simulate_keystrokes("end");
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let last = entry(cx, LONG_LIST - 1);
    assert!(
        inside(last, sidebar),
        "the focused item is at {last:?}, outside the sidebar {sidebar:?}"
    );
}

#[test]
fn a_slot_margin_takes_the_padding_of_the_slots_back_out() {
    // The first child sits `gap` below the top edge: its own padding
    // counts once. Between two children both paddings count.
    assert_eq!(
        slot_margin(true, Sidebar::PADDING),
        Sidebar::PADDING - REACH
    );
    assert_eq!(slot_margin(false, SidebarGroup::ITEM_GAP), -6.);
    assert_eq!(slot_margin(false, Sidebar::GROUP_GAP), 4.);
}

#[gpui::test]
fn the_last_item_keeps_the_padding_below_it_at_the_end_of_the_scroll(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(None, false));
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    cx.simulate_event(gpui::ScrollEvent {
        position: sidebar.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-1000.))),
        ..Default::default()
    });
    settle(cx);
    let last = entry(cx, LONG_LIST - 1);
    assert_eq!(sidebar.bottom() - last.bottom(), px(Sidebar::BOTTOM_ROOM));
}

/// The thumb is at its widest while the pointer is on the track. A key
/// press ends that hover and the pointer hides the ring, so the test
/// measures the widest thumb first and the ring after a key.
fn the_ring_ends_left_of_the_widest_thumb(cx: &mut TestAppContext, hides: bool) {
    use crate::test_support::ring::{keyboard_input, ring_quad};

    let _system = SystemScrollbars::hiding(hides);
    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    focus_tab_stop(cx, 1);
    cx.simulate_keystrokes("end");
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    // The track is the 12 px strip inside the sidebar's right border.
    cx.simulate_mouse_move(
        gpui::point(sidebar.right() - px(8.), sidebar.center().y),
        None,
        Modifiers::none(),
    );
    settle(cx);
    let widest = cx
        .debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
        .expect("the list overflows, so the thumb shows");
    assert_eq!(f32::from(widest.size.width), 8., "the thumb is not engaged");
    keyboard_input(cx);
    settle(cx);
    let (ring, _) = ring_quad(cx).expect("a ring round the focused item");
    assert!(
        ring.right() <= widest.left(),
        "the ring ends at {:?}, past the widest thumb's left edge at {:?}",
        ring.right(),
        widest.left()
    );
}

#[gpui::test]
fn the_ring_of_an_item_ends_left_of_the_widest_scrollbar_thumb(cx: &mut TestAppContext) {
    the_ring_ends_left_of_the_widest_thumb(cx, true);
}

#[gpui::test]
fn the_ring_of_an_item_ends_left_of_the_widest_thumb_in_its_strip(cx: &mut TestAppContext) {
    the_ring_ends_left_of_the_widest_thumb(cx, false);
}

/// The width of the sidebar's right border.
const BORDER: f32 = 1.0;

/// How far the right edge of the first item is from the sidebar's right
/// edge, once the scroll area has seen its layout.
fn gap_right_of_the_items(
    cx: &mut TestAppContext,
    hides: bool,
    build: impl Fn() -> gpui::AnyElement + 'static,
) -> f32 {
    let _system = SystemScrollbars::hiding(hides);
    let (_, cx) = probe(cx, build);
    settle(cx);
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let first = cx
        .debug_bounds("sidebar-item-entry-0")
        .expect("the first item");
    f32::from(sidebar.right() - first.right())
}

#[gpui::test]
fn items_stand_beside_the_strip_of_an_always_shown_thumb(cx: &mut TestAppContext) {
    let gap = gap_right_of_the_items(cx, false, long_list(None, false));
    assert_eq!(gap, BORDER + TRACK_WIDTH + REACH);
}

#[gpui::test]
fn items_stay_clear_of_an_overlay_thumb_on_a_hiding_system(cx: &mut TestAppContext) {
    let gap = gap_right_of_the_items(cx, true, long_list(None, false));
    let thumb_and_ring = (TRACK_WIDTH - THUMB_WIDTH_ENGAGED) / 2. + THUMB_WIDTH_ENGAGED + REACH;
    assert_eq!(gap, BORDER + thumb_and_ring);
}

#[gpui::test]
fn a_sidebar_that_fits_keeps_the_overlay_margin_on_a_system_that_shows_bars(
    cx: &mut TestAppContext,
) {
    let all_fit =
        || {
            div()
                .h(px(SHORT_WINDOW * 4.))
                .child(Sidebar::new("nav").group(
                    SidebarGroup::new().item(SidebarItem::new(("entry", 0usize), "Entry 0")),
                ))
                .into_any_element()
        };
    let shown = gap_right_of_the_items(cx, false, all_fit);
    let hidden = gap_right_of_the_items(cx, true, all_fit);
    assert_eq!(shown, hidden, "no thumb, no strip, nothing moves");
}

/// Focus reaches the last item with `end` and the list scrolls to put
/// it flush with the bottom edge of the scroll area.
#[gpui::test]
fn the_ring_of_an_item_scrolled_to_the_bottom_edge_is_whole(cx: &mut TestAppContext) {
    use crate::test_support::ring::ring_is_clipped;

    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    focus_tab_stop(cx, 1);
    cx.simulate_keystrokes("end");
    settle(cx);
    assert_eq!(
        ring_is_clipped(cx),
        Some(false),
        "the scroll area clips the ring of the last item"
    );
}

/// The list is scrolled to the bottom, then `home` brings the first item
/// back flush with the top edge.
#[gpui::test]
fn the_ring_of_an_item_scrolled_to_the_top_edge_is_whole(cx: &mut TestAppContext) {
    use crate::test_support::ring::ring_is_clipped;

    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    focus_tab_stop(cx, 1);
    cx.simulate_keystrokes("end");
    settle(cx);
    cx.simulate_keystrokes("home");
    settle(cx);
    assert_eq!(
        ring_is_clipped(cx),
        Some(false),
        "the scroll area clips the ring of the first item"
    );
}

#[gpui::test]
fn the_room_for_the_title_bar_stays_put_while_the_groups_scroll(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, long_list(Some(LONG_LIST - 1), true));
    settle(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let room_bottom = sidebar.top() + px(Sidebar::TITLE_BAR_INSET);
    let first = entry(cx, 0);
    assert!(
        first.bottom() <= room_bottom || first.top() >= room_bottom,
        "the first item at {first:?} runs under the title bar's room ending at {room_bottom:?}"
    );
}

/// In a window whose frame the app draws with rounded corners, the
/// sidebar's fill keeps to the corners it shares with the window.
#[gpui::test]
fn the_sidebar_rounds_the_window_corners_it_fills(cx: &mut TestAppContext) {
    let radius = px(17.);
    let (_, cx) = probe(cx, move || {
        div()
            .h(px(400.))
            .child(
                Sidebar::new("nav")
                    .window_corners(gpui::Corners::all(radius))
                    .group(SidebarGroup::new().item(SidebarItem::new("general", "General"))),
            )
            .into_any_element()
    });
    let fill = palette_of(cx).surface_subtle;
    let radii = cx.update(|window, _| {
        let scale = window.scale_factor();
        crate::test_support::quads::painted_quads(window)
            .into_iter()
            .find(|quad| quad.background.as_solid() == Some(fill))
            .map(|quad| {
                let radii = quad.corner_radii;
                [
                    radii.top_left,
                    radii.top_right,
                    radii.bottom_right,
                    radii.bottom_left,
                ]
                .map(|radius| radius.0 / scale)
            })
    });
    // The right corners border the page, not the window.
    assert_eq!(radii, Some([17.0, 0.0, 0.0, 17.0]));
}

#[gpui::test]
fn an_item_without_a_handler_survives_a_click(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        Sidebar::new("nav")
            .group(SidebarGroup::new().item(SidebarItem::new("general", "General")))
            .into_any_element()
    });
    let item = cx.debug_bounds("sidebar-item-general").expect("the item");
    cx.simulate_click(item.center(), Modifiers::none());
}

#[gpui::test]
fn a_click_on_an_item_leaves_the_ring_off_and_a_key_shows_it(cx: &mut TestAppContext) {
    use crate::test_support::ring::{keyboard_input, ring_quad};

    let (_, cx) = probe(cx, long_list(Some(0), false));
    settle(cx);
    let item = entry(cx, 2);
    cx.simulate_click(item.center(), Modifiers::none());
    settle(cx);
    assert!(ring_quad(cx).is_none(), "a mouse click shows the ring");
    keyboard_input(cx);
    settle(cx);
    assert!(ring_quad(cx).is_some(), "a key does not show the ring");
}
