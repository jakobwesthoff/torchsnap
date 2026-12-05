// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Sidebar` layout component with its groups and items: the
//! navigation column of the settings window.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, WindowControlArea, div, px,
};

use super::{Handler, tab_stop_button};
use crate::a11y::{Accessible, Role};
use crate::icon::Icon;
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);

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
            .children(self.title.map(|title| {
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

        item_accessible(&self.label).apply(
            tab_stop_button(self.id, handler, cx)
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
    fn items_are_tab_stops_that_fire_on_enter_and_space(cx: &mut TestAppContext) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, navigation(&log));
        cx.update(|window, cx| window.focus_next(cx));
        cx.simulate_keystrokes("enter");
        cx.update(|window, cx| window.focus_next(cx));
        cx.simulate_keystrokes("space");
        cx.simulate_keystrokes("a");
        assert_eq!(*log.borrow(), ["general", "advanced"]);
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
