// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Sidebar` layout component with its groups and items: the
//! navigation column of the settings window.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Text, Window, WindowControlArea,
    div, px,
};

use super::{Handler, tab_stop_button};
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::icon::Icon;
use crate::roving::{self, Arrows};
use crate::theme;

/// A column of groups. `Sidebar::WIDTH` wide and as tall as its parent.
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

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            under_traffic_lights: false,
            groups: Vec::new(),
        }
    }

    /// Leaves room above the first group for the native traffic lights
    /// and makes that room a drag area.
    pub fn under_traffic_lights(mut self, under: bool) -> Self {
        self.under_traffic_lights = under;
        self
    }

    pub fn group(mut self, group: SidebarGroup) -> Self {
        self.groups.push(group);
        self
    }
}

/// Items under an optional heading.
#[derive(IntoElement)]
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

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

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

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Runs on a click, Enter or Space. The item does not select itself:
    /// the caller moves the selection.
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// The sidebar is a list of tabs, each named by the item's text.
fn list_accessible() -> Accessible {
    Accessible::new(Role::TabList)
}

fn item_accessible(label: &SharedString) -> Accessible {
    Accessible::labelled(Role::Tab, label.clone())
}

impl RenderOnce for Sidebar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);

        // The sidebar is one tab stop on the selected item, and the up and
        // down arrows move focus between all items, across the groups. An
        // arrow only moves focus: choosing a gadget's page is a press of
        // Enter or Space, as a click, so walking past a page does not
        // build it.
        let count: usize = self.groups.iter().map(|group| group.items.len()).sum();
        let handles = Rc::new(roving::handles(
            (self.id.clone(), "focus"),
            count,
            window,
            cx,
        ));
        let stop = self
            .groups
            .iter()
            .flat_map(|group| &group.items)
            .position(|item| item.selected)
            .unwrap_or(0);
        for (position, group) in self.groups.iter_mut().enumerate() {
            group.place = Some((self.id.clone(), position));
        }
        for (index, item) in self
            .groups
            .iter_mut()
            .flat_map(|group| &mut group.items)
            .enumerate()
        {
            item.roving = Some(Roving {
                index,
                is_stop: index == stop,
                handles: handles.clone(),
            });
        }

        // The inset is padding, so the groups keep the gap they have
        // between each other; the drag area lies over the padding.
        let top = if self.under_traffic_lights {
            Self::PADDING + Self::TRAFFIC_LIGHT_INSET
        } else {
            Self::PADDING
        };
        let drag_area = self.under_traffic_lights.then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(top))
                .window_control_area(WindowControlArea::Drag)
        });

        list_accessible().apply(
            div()
                .id(self.id)
                .debug_selector(|| "sidebar".into())
                .flex()
                .flex_col()
                .flex_none()
                .w(px(Self::WIDTH))
                .h_full()
                .relative()
                .p(px(Self::PADDING))
                .pt(px(top))
                .gap(px(12.))
                .bg(palette.surface_inset)
                .border_r_1()
                .border_color(palette.border)
                .children(drag_area)
                .children(self.groups),
        )
    }
}

impl RenderOnce for SidebarGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(Self::ITEM_GAP))
            .children(self.title_text().map(|title| {
                div()
                    .h(px(Self::TITLE_HEIGHT))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_muted)
                    .child(title)
            }))
            .children(self.items)
    }
}

impl RenderOnce for SidebarItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let selector = format!("sidebar-item-{}", self.id);
        // Without a handler the item still takes focus and shows the ring,
        // so a sidebar built before its pages exist keeps its tab order.
        let handler = self.on_click.unwrap_or_else(|| Rc::new(|_, _| {}));

        let button = tab_stop_button(self.id, handler, cx);
        let button = match self.roving {
            Some(Roving {
                index,
                is_stop,
                handles,
            }) => button
                .track_focus(&handles[index].clone().tab_stop(is_stop))
                .on_key_down(move |event, window, cx| {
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
                }),
            None => button,
        };

        item_accessible(&self.label).apply(
            button
                .debug_selector(move || selector)
                .aria_selected(self.selected)
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(Self::HEIGHT))
                .px(px(8.))
                .rounded(px(8.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(if self.selected {
                    palette.text_primary
                } else {
                    palette.text_secondary
                })
                .when(self.selected, |item| item.bg(palette.selection))
                .when(!self.selected, |item| {
                    item.hover(|style| style.bg(palette.selection.opacity(0.5)))
                })
                .children(self.icon.map(|icon| icon.size(16.)))
                .child(self.label),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{IntoElement, Modifiers, ParentElement, Styled, TestAppContext, div, px};

    use super::*;
    use crate::controls::testing::{focus_tab_stop, press};
    use crate::test_support::{laid_out_height, probe};

    fn group(items: usize) -> SidebarGroup {
        (0..items).fold(SidebarGroup::new(), |group, index| {
            group.item(SidebarItem::new(("item", index), "Label"))
        })
    }

    #[gpui::test]
    fn a_group_stacks_its_items_under_the_heading(cx: &mut TestAppContext) {
        let untitled = laid_out_height(cx, || group(3).into_any_element());
        assert_eq!(
            untitled,
            3.0 * SidebarItem::HEIGHT + 2.0 * SidebarGroup::ITEM_GAP
        );
        let titled = laid_out_height(cx, || group(3).title("Gadgets").into_any_element());
        assert_eq!(
            titled - untitled,
            SidebarGroup::TITLE_HEIGHT + SidebarGroup::ITEM_GAP
        );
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
            item_accessible(&"General".into()),
            Accessible::labelled(Role::Tab, "General")
        );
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
