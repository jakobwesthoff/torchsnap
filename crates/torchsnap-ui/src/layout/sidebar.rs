// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Sidebar` layout component with its groups and items: the
//! navigation column of the settings window.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Text, Window, WindowControlArea, div, px,
};

use super::{Handler, tab_stop_button};
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::controls::Ring;
use crate::focus_ring::{REACH, RingGroup};
use crate::icon::Icon;
use crate::overlay::tooltip::Tooltip;
use crate::roving::{self, Arrows};
use crate::scroll::ScrollView;
use crate::scroll::scrollbar::{THUMB_WIDTH_ENGAGED, TRACK_WIDTH};
use crate::theme::{self, Palette};
use crate::traits::Selectable;

/// A column of groups. `Sidebar::WIDTH` wide and as tall as its parent.
/// The groups scroll when the parent is too short for them. Room for the
/// traffic lights stays fixed above the scrolling part.
#[derive(IntoElement)]
pub struct Sidebar {
    id: ElementId,
    under_traffic_lights: bool,
    groups: Vec<SidebarGroup>,
}

impl Sidebar {
    pub const WIDTH: f32 = 200.0;
    /// The space between the sidebar's edge and its first group.
    pub const PADDING: f32 = 8.0;
    /// The extra space at the top when the window's traffic lights sit
    /// inside the sidebar.
    pub const TRAFFIC_LIGHT_INSET: f32 = 36.0;
    /// The space between two groups.
    const GROUP_GAP: f32 = 12.0;
    /// The space between the items' right edge and the sidebar's inner
    /// edge. The scrollbar thumb is centred in a `TRACK_WIDTH` strip at
    /// that edge and is `THUMB_WIDTH_ENGAGED` wide at its widest, and the
    /// focus ring of an item reaches `REACH` beyond the item, so this keeps
    /// the ring clear of the thumb in every state.
    const END_MARGIN: f32 = (TRACK_WIDTH - THUMB_WIDTH_ENGAGED) / 2. + THUMB_WIDTH_ENGAGED + REACH;
    /// The space under the last item at the end of the scroll.
    const BOTTOM_ROOM: f32 = 8.0;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            under_traffic_lights: false,
            groups: Vec::new(),
        }
    }

    /// Leaves room above the first group for the native traffic lights
    /// and makes that room a drag area.
    #[must_use]
    pub fn under_traffic_lights(mut self, under: bool) -> Self {
        self.under_traffic_lights = under;
        self
    }

    #[must_use]
    pub fn group(mut self, group: SidebarGroup) -> Self {
        self.groups.push(group);
        self
    }
}

/// Items under an optional heading.
pub struct SidebarGroup {
    title: Option<SharedString>,
    items: Vec<SidebarItem>,
    /// The sidebar's id and the group's position in it, set when the
    /// sidebar draws the group. Keys the title's text node.
    place: Option<(ElementId, usize)>,
}

impl SidebarGroup {
    /// The height of the heading, which sits one `ITEM_GAP` above the
    /// first item.
    pub const TITLE_HEIGHT: f32 = 24.0;
    /// The space between two items.
    pub const ITEM_GAP: f32 = 2.0;

    pub fn new() -> Self {
        Self {
            title: None,
            items: Vec::new(),
            place: None,
        }
    }

    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    #[must_use]
    pub fn item(mut self, item: SidebarItem) -> Self {
        self.items.push(item);
        self
    }

    /// The title as a text node, so a reader says it. Two groups of one
    /// sidebar get distinct ids even when they share a title.
    fn title_text(&self) -> Option<Text> {
        let title = self.title.clone()?;
        let (sidebar, position) = self
            .place
            .clone()
            .unwrap_or_else(|| (ElementId::from("sidebar"), 0));
        Some(a11y_text::text(
            &sidebar,
            format!("group-{position}-title"),
            title,
        ))
    }
}

impl Default for SidebarGroup {
    fn default() -> Self {
        Self::new()
    }
}

/// One destination: an optional icon and a label.
#[derive(IntoElement)]
pub struct SidebarItem {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    selected: bool,
    on_click: Option<Handler>,
    /// Where the item sits among all items of the sidebar, set when the
    /// sidebar draws it.
    roving: Option<Roving>,
}

/// An item's place in the sidebar's one tab stop (see [`roving`]).
#[derive(Clone)]
struct Roving {
    index: usize,
    /// Whether this is the item Tab reaches: the selected one, or the
    /// first if none is selected.
    is_stop: bool,
    handles: Rc<Vec<FocusHandle>>,
    /// The scroll area holding the items, and the position of each item
    /// among its children, so that focus can scroll an item into view.
    scroll: ScrollHandle,
    child_of_item: Rc<Vec<usize>>,
    /// Draws the rings of the items, which sit 2 px apart, closer than a
    /// ring reaches.
    ring_group: RingGroup,
}

impl SidebarItem {
    pub const HEIGHT: f32 = 32.0;

    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            selected: false,
            on_click: None,
            roving: None,
        }
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Runs on a click, Enter or Space. The item does not select itself:
    /// the caller moves the selection.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// The sidebar is a list of tabs, each named by the item's text.
fn list_accessible() -> Accessible {
    Accessible::new(Role::TabList)
}

impl SidebarItem {
    fn accessible(&self) -> Accessible {
        Accessible::labelled(Role::Tab, self.label.clone()).selected(self.selected)
    }
}

impl Selectable for SidebarItem {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);

        // The sidebar is one tab stop on the selected item, and the up and
        // down arrows move focus between all items, across the groups. An
        // arrow only moves focus: choosing an item's page is a press of
        // Enter or Space, as a click, so walking past a page does not
        // build it.
        let count: usize = self.groups.iter().map(|group| group.items.len()).sum();
        let handles = Rc::new(roving::handles(
            (self.id.clone(), "focus"),
            count,
            window,
            cx,
        ));
        let selected = self
            .groups
            .iter()
            .flat_map(|group| &group.items)
            .position(|item| item.selected);
        let stop = selected.unwrap_or(0);
        let scroll = window
            .use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();

        // The items are direct children of the scroll area, which is what
        // lets the scroll handle bring one into view. The gaps are margins
        // of the children for the same reason. A title is a child too, so
        // an item's position among the children is not its position among
        // the items.
        let mut child_of_item = Vec::with_capacity(count);
        let mut children_so_far = 0;
        for group in &self.groups {
            children_so_far += usize::from(group.title.is_some());
            for _ in &group.items {
                child_of_item.push(children_so_far);
                children_so_far += 1;
            }
        }
        let child_of_item = Rc::new(child_of_item);

        let ring_group = RingGroup::new();
        let mut children: Vec<AnyElement> = Vec::with_capacity(children_so_far + 2);
        let mut index = 0;
        for (position, mut group) in self.groups.into_iter().enumerate() {
            group.place = Some((self.id.clone(), position));
            let titles = group
                .title_text()
                .map(|title| title_element(title, &palette));
            let items = group.items.into_iter().map(|mut item| {
                item.roving = Some(Roving {
                    index,
                    is_stop: index == stop,
                    handles: handles.clone(),
                    scroll: scroll.clone(),
                    child_of_item: child_of_item.clone(),
                    ring_group: ring_group.clone(),
                });
                index += 1;
                item.into_any_element()
            });
            for (nth, element) in titles.into_iter().chain(items).enumerate() {
                let gap = match (children.is_empty(), nth == 0) {
                    (true, _) => Self::PADDING,
                    (false, true) => Self::GROUP_GAP,
                    (false, false) => SidebarGroup::ITEM_GAP,
                };
                children.push(
                    div()
                        .ml(px(Self::PADDING))
                        .mr(px(Self::END_MARGIN))
                        .mt(px(slot_margin(children.is_empty(), gap)))
                        .py(px(REACH))
                        .child(element)
                        .into_any_element(),
                );
            }
        }
        children.push(div().h(px(Self::BOTTOM_ROOM)).into_any_element());
        children.push(ring_group.ring(cx).into_any_element());

        // A selection that moved is brought into view once. Doing it on
        // every frame would undo the person's own scrolling.
        let shown = window.use_keyed_state((self.id.clone(), "shown"), cx, |_, _| None::<usize>);
        if let Some(selected) = selected
            && *shown.read(cx) != Some(selected)
        {
            shown.update(cx, |shown, _| *shown = Some(selected));
            // The scroll area learns its own bounds while it is drawn, so
            // a scroll asked for in the frame that first draws it has no
            // viewport to measure against. It is asked for one frame later
            // and that frame is redrawn.
            let scroll = scroll.clone();
            let child = child_of_item[selected];
            window.on_next_frame(move |window, _| {
                scroll.scroll_to_item(child);
                window.refresh();
            });
        }

        let inset = if self.under_traffic_lights {
            Self::TRAFFIC_LIGHT_INSET
        } else {
            0.0
        };
        let drag_area = self.under_traffic_lights.then(|| {
            div()
                .debug_selector(|| "sidebar-drag-area".into())
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(inset))
                .window_control_area(WindowControlArea::Drag)
        });

        list_accessible().apply(
            div()
                .id(self.id.clone())
                .debug_selector(|| "sidebar".into())
                .flex()
                .flex_col()
                .flex_none()
                .w(px(Self::WIDTH))
                .h_full()
                .relative()
                .pt(px(inset))
                .bg(palette.surface_inset)
                .border_r_1()
                .border_color(palette.border)
                .children(drag_area)
                .child(
                    ScrollView::new((self.id, "scroll"))
                        .track(&scroll)
                        .children(children),
                ),
        )
    }
}

/// The top margin of a child of the scroll area that is `gap` below what
/// comes before it (the area's top edge for the first child).
///
/// Every child carries `REACH` of padding above and below it, because
/// `ScrollHandle::scroll_to_item` aligns the child's bounds, padding
/// included, with the area's edge, and the focus ring of an item reaches
/// `REACH` beyond it. The margin takes the padding back out, so the items
/// keep their distances. Between two children the padding of both counts,
/// which makes the margin negative for a gap smaller than `2 * REACH`.
fn slot_margin(first: bool, gap: f32) -> f32 {
    if first { gap - REACH } else { gap - 2. * REACH }
}

/// The heading of a group, as tall as `SidebarGroup::TITLE_HEIGHT`.
fn title_element(title: Text, palette: &Palette) -> AnyElement {
    div()
        .h(px(SidebarGroup::TITLE_HEIGHT))
        .px(px(10.))
        .flex()
        .items_center()
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_muted)
        .child(title)
        .into_any_element()
}

/// The weight and colour of an item's label. The selected one is heavier
/// and darker as well as filled, since a fill alone cannot reach 3:1
/// against the sidebar (see the colour tests).
fn label_style(selected: bool, palette: &Palette) -> (FontWeight, gpui::Hsla) {
    if selected {
        (FontWeight::MEDIUM, palette.text_primary)
    } else {
        (FontWeight::NORMAL, palette.text_secondary)
    }
}

/// The corner radius of a sidebar item, which its focus ring follows.
const ITEM_RADIUS: f32 = 8.0;

impl RenderOnce for SidebarItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        let (label_weight, label_colour) = label_style(self.selected, &palette);
        let selector = format!("sidebar-item-{}", self.id);
        let label_selector = format!("sidebar-item-label-{}", self.id);
        // Without a handler the item still takes focus and shows the ring,
        // so a sidebar built before its pages exist keeps its tab order.
        let handler = self.on_click.unwrap_or_else(|| Rc::new(|_, _| {}));

        // A roving item is one stop of the group, and its handle belongs
        // to the group. Its ring follows the item's own handle.
        let ring = match &self.roving {
            Some(roving) => Ring::new(
                roving.handles[roving.index]
                    .clone()
                    .tab_stop(roving.is_stop),
                ITEM_RADIUS,
            )
            .in_group(&roving.ring_group, roving.index),
            None => Ring::kept((self.id.clone(), "focus"), ITEM_RADIUS, window, cx),
        };
        let button = tab_stop_button(self.id, handler, ring, cx);
        let button = match self.roving {
            Some(Roving {
                index,
                handles,
                scroll,
                child_of_item,
                ..
            }) => button.on_key_down(move |event, window, cx| {
                let Some(next) = roving::target(
                    &event.keystroke.key,
                    &event.keystroke.modifiers,
                    index,
                    handles.len(),
                    Arrows::Vertical,
                ) else {
                    return;
                };
                cx.stop_propagation();
                handles[next].focus(window, cx);
                scroll.scroll_to_item(child_of_item[next]);
            }),
            None => button,
        };

        accessible.apply(
            button
                .debug_selector(move || selector)
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(Self::HEIGHT))
                .px(px(8.))
                .rounded(px(ITEM_RADIUS))
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(label_weight)
                .text_color(label_colour)
                .when(self.selected, |item| item.bg(palette.sidebar_selection))
                .when(!self.selected, |item| {
                    item.hover(|style| style.bg(palette.sidebar_hover))
                })
                .children(self.icon.map(|icon| icon.size(16.)))
                // A name wider than the entry is cut to one line, and the
                // tooltip carries the whole of it.
                .tooltip(Tooltip::text(self.label.clone()))
                .child(
                    div()
                        .debug_selector(move || label_selector)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.label),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{IntoElement, Modifiers, ParentElement, Styled, TestAppContext, div, px};

    use super::*;
    use crate::controls::testing::{focus_tab_stop, press};
    use crate::test_support::probe;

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
        let step = SidebarItem::HEIGHT + SidebarGroup::ITEM_GAP;
        assert_eq!(a, Sidebar::PADDING);
        assert_eq!(b - a, step);
        // The next group starts one `GROUP_GAP` below the last item, and
        // its first item sits below the heading.
        assert_eq!(
            c - b,
            SidebarItem::HEIGHT
                + Sidebar::GROUP_GAP
                + SidebarGroup::TITLE_HEIGHT
                + SidebarGroup::ITEM_GAP
        );
        assert_eq!(d - c, step);
    }

    /// Sixty characters in a 200 pt sidebar: wider than the 162 pt a
    /// label has even without an icon.
    const LONG_NAME: &str = "A gadget whose author gave it a name that goes on and on forever";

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
        assert_eq!(f32::from(item.size.height), SidebarItem::HEIGHT);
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
    fn a_long_name_shows_in_full_as_a_tooltip_on_hover(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, long_named);
        let item = cx.debug_bounds("sidebar-item-long").expect("the item");
        assert!(cx.debug_bounds("tooltip").is_none());

        cx.simulate_mouse_move(item.center(), None, Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some(), "no tooltip on hover");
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
    fn room_for_the_traffic_lights_pushes_the_groups_down(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            div()
                .h(px(400.))
                .child(
                    Sidebar::new("nav")
                        .under_traffic_lights(true)
                        .group(SidebarGroup::new().item(SidebarItem::new("general", "General"))),
                )
                .into_any_element()
        });
        let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
        let item = cx.debug_bounds("sidebar-item-general").expect("the item");
        assert_eq!(
            item.top() - sidebar.top(),
            px(Sidebar::PADDING + Sidebar::TRAFFIC_LIGHT_INSET)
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
    fn the_selected_item_is_the_only_tab_stop_and_fires_on_enter_and_space(
        cx: &mut TestAppContext,
    ) {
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

    fn palette_of(cx: &mut gpui::VisualTestContext) -> Palette {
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
        let palette = Palette::light();
        assert_eq!(
            label_style(true, &palette),
            (FontWeight::MEDIUM, palette.text_primary)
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
    fn long_list(selected: Option<usize>, lights: bool) -> impl Fn() -> gpui::AnyElement + 'static {
        move || {
            div()
                .h(px(SHORT_WINDOW))
                .child(
                    Sidebar::new("nav")
                        .under_traffic_lights(lights)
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
    #[gpui::test]
    fn the_ring_of_an_item_ends_left_of_the_widest_scrollbar_thumb(cx: &mut TestAppContext) {
        use crate::test_support::ring::{keyboard_input, ring_quad};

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
    fn the_drag_area_stays_put_while_the_groups_scroll(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, long_list(Some(LONG_LIST - 1), true));
        settle(cx);
        let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
        let drag = cx.debug_bounds("sidebar-drag-area").expect("the drag area");
        assert_eq!(drag.top(), sidebar.top());
        assert_eq!(f32::from(drag.size.height), Sidebar::TRAFFIC_LIGHT_INSET);
        let first = entry(cx, 0);
        assert!(
            first.bottom() <= drag.bottom() || first.top() >= drag.bottom(),
            "the first item at {first:?} runs under the drag area {drag:?}"
        );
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
}
