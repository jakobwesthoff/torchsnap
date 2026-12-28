// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Sidebar` layout component with its groups and items: the
//! navigation column of the settings window.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AvailableSpace, BoxShadow, Corners, Edges, ElementId, FocusHandle, FontWeight,
    Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Text, Window, canvas, div, px,
};

use super::Handler;
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::controls::Ring;
use crate::controls::interaction::{interactive, stop_activation_keys};
use crate::focus_ring::{GAP, REACH, RingGroup, box_ring};
use crate::icon::Icon;
use crate::roving::{self, Arrows};
use crate::scroll::ScrollSource;
use crate::scroll::ScrollView;
use crate::scroll::scrollbar::{
    ScrollbarVisibility, THUMB_WIDTH_ENGAGED, TRACK_WIDTH, reserves_strip,
};
use crate::theme::{self, Colors, IconStep, Metrics};
use crate::traits::Selectable;

/// A column of groups. `Sidebar::WIDTH` wide and as tall as its parent.
/// The groups scroll when the parent is too short for them. Room for the
/// title bar stays fixed above the scrolling part.
#[derive(IntoElement)]
pub struct Sidebar {
    id: ElementId,
    under_title_bar: bool,
    window_corners: Corners<Pixels>,
    groups: Vec<SidebarGroup>,
}

impl Sidebar {
    pub const WIDTH: f32 = 220.0;
    /// The space between the sidebar's edge and its first group.
    pub const PADDING: f32 = 8.0;
    /// The extra space at the top when the window's title bar runs over
    /// the sidebar, with the traffic lights or the drawn window buttons.
    pub const TITLE_BAR_INSET: f32 = 36.0;
    /// The space between two groups.
    const GROUP_GAP: f32 = 12.0;
    /// The space between the items' right edge and the sidebar's inner
    /// edge, or the strip the scroll area reserved for its bar. The focus
    /// ring of an item reaches `REACH` beyond the item, so the strip needs
    /// that much. An overlay thumb is centred in a `TRACK_WIDTH` strip at
    /// the edge and is `THUMB_WIDTH_ENGAGED` wide at its widest, so
    /// without a strip the ring stays clear of the thumb in every state
    /// only with that much more.
    fn end_margin(strip: bool) -> f32 {
        if strip {
            REACH
        } else {
            (TRACK_WIDTH - THUMB_WIDTH_ENGAGED) / 2. + THUMB_WIDTH_ENGAGED + REACH
        }
    }
    /// The space under the last item at the end of the scroll.
    const BOTTOM_ROOM: f32 = 8.0;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            under_title_bar: false,
            window_corners: Corners::default(),
            groups: Vec::new(),
        }
    }

    /// Leaves room above the first group for the window's title bar.
    #[must_use]
    pub fn under_title_bar(mut self, under: bool) -> Self {
        self.under_title_bar = under;
        self
    }

    /// The radii of the window's rounded corners, of which the sidebar
    /// rounds its left ones: GPUI clips no fill to a rounded frame, so the
    /// sidebar keeps its own inside it.
    #[must_use]
    pub fn window_corners(mut self, radii: Corners<Pixels>) -> Self {
        self.window_corners = radii;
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

        // The scroll area below reserves a strip for its bar by the same
        // rule, from the same layout.
        let end_margin = Self::end_margin(reserves_strip(
            cx,
            ScrollbarVisibility::FollowSystem,
            scroll.metrics(),
        ));
        let ring_group = RingGroup::new();
        let mut children: Vec<AnyElement> = Vec::with_capacity(children_so_far + 2);
        let mut index = 0;
        for (position, mut group) in self.groups.into_iter().enumerate() {
            group.place = Some((self.id.clone(), position));
            let titles = group
                .title_text()
                .map(|title| title_element(title, &palette, &theme::metrics(cx)));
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
                        .mr(px(end_margin))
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

        let inset = if self.under_title_bar {
            Self::TITLE_BAR_INSET
        } else {
            0.0
        };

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
                .bg(palette.surface_subtle)
                .rounded_tl(self.window_corners.top_left)
                .rounded_bl(self.window_corners.bottom_left)
                .border_r_1()
                .border_color(palette.border)
                .child(
                    ScrollView::new((self.id, "scroll"))
                        .track(&scroll)
                        .size_full()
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
fn title_element(title: Text, palette: &Colors, metrics: &Metrics) -> AnyElement {
    div()
        .h(px(SidebarGroup::TITLE_HEIGHT))
        .px(px(10.))
        .flex()
        .items_center()
        .text_scale(TextSize::Xs, metrics)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_muted)
        .child(title)
        .into_any_element()
}

/// The weight and colour of an item's label. The selected one is heavier
/// and darker as well as filled, since a fill alone cannot reach 3:1
/// against the sidebar (see the colour tests).
fn label_style(selected: bool, palette: &Colors) -> (FontWeight, gpui::Hsla) {
    if selected {
        (FontWeight::MEDIUM, palette.text)
    } else {
        (FontWeight::NORMAL, palette.text_secondary)
    }
}

/// A whole entry of the sidebar, drawn over the one whose name is cut.
struct WholeName {
    icon: Option<Icon>,
    label: SharedString,
    weight: FontWeight,
    colour: Hsla,
    fill: Hsla,
    /// The entry has keyboard focus. Its own ring ends under this one, so
    /// this one draws a ring as well.
    focused: bool,
}

impl WholeName {
    const BORDER: f32 = 1.;

    /// The entry on one line, at most `max_width` wide. Icon and name stand
    /// where the entry below has them. It takes no part in hit testing, so
    /// the pointer still meets the entry, or the page, under it.
    fn element(self, max_width: Pixels, cx: &App) -> AnyElement {
        let palette = theme::palette(cx);
        let metrics = theme::metrics(cx);
        let mut shadow = vec![
            BoxShadow::new(px(0.), px(4.), palette.elevation_shadow_near).blur_radius(px(16.)),
        ];
        if self.focused {
            // Fills the space up to the ring, where the end of the cut
            // entry's ring would show.
            shadow.push(
                BoxShadow::new(px(0.), px(0.), palette.surface_subtle).spread_radius(px(GAP)),
            );
        }
        div()
            .debug_selector(|| "sidebar-whole-name".into())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(metrics.control_lg)
            .max_w(max_width)
            .px(px(8. - Self::BORDER))
            .border(px(Self::BORDER))
            .border_color(palette.border)
            .rounded(metrics.radius_lg)
            .bg(self.fill)
            .shadow(shadow)
            .text_scale(TextSize::Base, &metrics)
            .font_weight(self.weight)
            .text_color(self.colour)
            .children(self.icon.map(|icon| icon.size(IconStep::Sm)))
            .child(div().min_w_0().truncate().child(self.label))
            .when(self.focused, |entry| {
                entry.child(box_ring(
                    Edges::all(px(Self::BORDER)),
                    Some(metrics.radius_lg),
                    palette.focus_ring,
                ))
            })
            .into_any_element()
    }

    /// A child of the entry that draws this over it if the entry is too
    /// narrow for it, above everything else in the window.
    fn over_a_cut_entry(self) -> impl IntoElement {
        canvas(
            move |entry, window, cx| {
                let room = window.viewport_size().width - entry.left() - px(Sidebar::PADDING);
                let mut whole = self.element(room, cx);
                let size = whole.layout_as_root(AvailableSpace::min_size(), window, cx);
                if size.width > entry.size.width {
                    window.defer_draw(whole, entry.origin, 0, None);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

impl RenderOnce for SidebarItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        let (label_weight, label_colour) = label_style(self.selected, &palette);
        // The focus ring follows the item's corners.
        let item_radius = crate::theme::metrics(cx).radius_lg;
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
                f32::from(item_radius),
            )
            .in_group(&roving.ring_group, roving.index),
            None => Ring::kept(
                (self.id.clone(), "focus"),
                f32::from(item_radius),
                window,
                cx,
            ),
        };
        let hovered = window.use_keyed_state((self.id.clone(), "hovered"), cx, |_, _| false);
        let focused = window.last_input_was_keyboard()
            && self
                .roving
                .as_ref()
                .is_some_and(|roving| roving.handles[roving.index].is_focused(window));
        let whole_name = (*hovered.read(cx) || focused).then(|| {
            WholeName {
                icon: self.icon.clone(),
                label: self.label.clone(),
                weight: label_weight,
                colour: label_colour,
                fill: if self.selected {
                    palette.sidebar_selection
                } else {
                    palette.sidebar_hover
                },
                focused,
            }
            .over_a_cut_entry()
        });
        let button = stop_activation_keys(interactive(
            div().id(self.id),
            accessible,
            Some(handler),
            ring,
            cx,
        ));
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

        button
            .debug_selector(move || selector)
            .flex()
            .items_center()
            .gap(px(8.))
            .h(crate::theme::metrics(cx).control_lg)
            .px(px(8.))
            .rounded(item_radius)
            .text_scale(TextSize::Base, &crate::theme::metrics(cx))
            .font_weight(label_weight)
            .text_color(label_colour)
            .when(self.selected, |item| item.bg(palette.sidebar_selection))
            .when(!self.selected, |item| {
                item.hover(|style| style.bg(palette.sidebar_hover))
            })
            .children(self.icon.map(|icon| icon.size(IconStep::Sm)))
            .on_hover(move |now, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *now;
                    cx.notify();
                });
            })
            .child(
                div()
                    .debug_selector(move || label_selector)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.label),
            )
            .children(whole_name)
    }
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
