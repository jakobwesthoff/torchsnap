// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ring round a control focused from the keyboard.
//!
//! The ring sits [`GAP`] outside the control, so the surface shows between
//! the two, and its corners are the control's grown by that distance.
//! A box shadow cannot do either: it keeps the corner radius of the
//! element and is a solid fill that shows through a translucent control.
//!
//! The ring is an absolutely positioned child of the control, painted in
//! the normal paint phase. It therefore has the opacity and the clip of
//! the control's ancestors, and a modal's scrim or a popover's panel,
//! which GPUI paints after the window, covers it. It paints only while the
//! control's handle has focus and the last input was the keyboard, the
//! condition of GPUI's own `focus_visible`.
//!
//! # Where the ring goes
//!
//! A ring reaches [`REACH`] beyond its control, so the control needs that
//! much free room inside every clipping ancestor, and a later sibling with
//! a fill within [`REACH`] paints over it. The call site decides from its
//! layout:
//!
//! - [`Placement::OUTSIDE`] for a control in a padded row, card, section
//!   or sidebar. The sidebar's items sit 8 px inside their scroll area on
//!   the left, and clear of the scrollbar thumb on the right. A scroll
//!   that brings an item to the area's top or bottom edge leaves the item
//!   [`REACH`] short of it.
//! - [`Placement::Inside`] for a control that runs edge to edge inside a
//!   clipping container: the console's record list fills its bordered
//!   panel. The ring then follows the control's own edge.
//! - A [`RingGroup`] for controls closer than [`REACH`] to a sibling that
//!   has a fill (the segments of a segmented control, the items of the
//!   sidebar). The group's container draws the ring of its focused member
//!   as its last child, over every member.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, Canvas, FocusHandle, Hsla, Pixels, Styled, Window, canvas, px, quad,
    transparent_black,
};

use crate::theme;

/// The distance between the control's edge and the ring.
pub const GAP: f32 = 2.;
/// The thickness of the ring.
pub const WIDTH: f32 = 2.;
/// How far the ring reaches beyond the control's edge.
pub const REACH: f32 = GAP + WIDTH;

/// Where the ring is drawn relative to the element that carries it. The
/// ring is positioned in the carrier's padding box, which lies inside its
/// border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// [`GAP`] outside the visible control. `inset` is how far the visible
    /// control's edge lies inside the carrier's padding box: positive for
    /// a control that is smaller than the carrier (padding round it),
    /// negative for a control that includes the carrier's border.
    Outside { inset: f32 },
    /// Along the edge of the carrier's padding box, inside it.
    Inside,
}

impl Placement {
    /// The ring round a control that fills the carrier's padding box.
    pub const OUTSIDE: Self = Self::Outside { inset: 0. };

    /// The ring round a control whose own border, `width` wide, belongs
    /// to the carrier.
    pub const fn bordered(width: f32) -> Self {
        Self::Outside { inset: -width }
    }

    /// How far the ring's outer edge lies beyond the padding box, and the
    /// radius of that edge for a control whose corners have `radius`.
    fn outer_edge(self, radius: f32) -> (f32, f32) {
        match self {
            Self::Outside { inset } => (REACH - inset, radius + REACH),
            Self::Inside => (0., radius),
        }
    }
}

/// Paints the ring on `bounds`, the carrier's padding box, when `handle`
/// has keyboard focus.
fn paint_ring(
    handle: &FocusHandle,
    colour: Hsla,
    bounds: Bounds<Pixels>,
    radius: f32,
    placement: Placement,
    window: &mut Window,
) {
    if !(handle.is_focused(window) && window.last_input_was_keyboard()) {
        return;
    }
    let (reach, outer_radius) = placement.outer_edge(radius);
    window.paint_quad(quad(
        bounds.dilate(px(reach)),
        px(outer_radius),
        transparent_black(),
        px(WIDTH),
        colour,
        BorderStyle::Solid,
    ));
}

/// The ring for a control whose corners have `radius`, shown while
/// `handle` has keyboard focus. Add it as a child of the control; the
/// control must be a positioned element (every GPUI `div` is).
pub fn focus_ring(handle: &FocusHandle, radius: f32, placement: Placement, cx: &App) -> Canvas<()> {
    let handle = handle.clone();
    let colour = theme::palette(cx).focus_ring;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            paint_ring(&handle, colour, bounds, radius, placement, window);
        },
    )
    .absolute()
    .inset_0()
}

/// What a [`RingGroup`] knows about one member.
struct Member {
    handle: FocusHandle,
    radius: f32,
    placement: Placement,
    /// The member's padding box in the last frame.
    bounds: Option<Bounds<Pixels>>,
}

/// The rings of controls that sit closer together than [`REACH`], drawn
/// by their container. Each member registers while it renders and reports
/// its bounds while the frame is prepared. The container adds [`ring`] as
/// its last child, which paints the focused member's ring after every
/// member, so a neighbour's fill cannot cover it.
///
/// A group serves one render of its container: the container makes a new
/// one each time it renders, and each member registers under its own
/// index. A control that renders again, as a list does when it measures its
/// rows, registers under the same index with the same handle. A group that
/// outlives a render (the console's, whose members are rows that the list
/// builds) calls [`new_frame`] before the members register again.
///
/// [`ring`]: RingGroup::ring
/// [`new_frame`]: RingGroup::new_frame
#[derive(Clone, Default)]
pub struct RingGroup {
    members: Rc<RefCell<Vec<Option<Member>>>>,
}

impl RingGroup {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the members, for a group that lives longer than one render
    /// of its container.
    pub fn new_frame(&self) {
        self.members.borrow_mut().clear();
    }

    /// Registers member `index` and returns the child that reports its
    /// bounds. Add it to the member in place of [`focus_ring`].
    pub fn member(
        &self,
        index: usize,
        handle: &FocusHandle,
        radius: f32,
        placement: Placement,
    ) -> Canvas<()> {
        let mut members = self.members.borrow_mut();
        if members.len() <= index {
            members.resize_with(index + 1, || None);
        }
        debug_assert!(
            members[index]
                .as_ref()
                .is_none_or(|member| member.handle == *handle),
            "two controls registered as member {index} of a ring group"
        );
        members[index] = Some(Member {
            handle: handle.clone(),
            radius,
            placement,
            bounds: None,
        });
        drop(members);
        let members = self.members.clone();
        canvas(
            move |bounds, _, _| {
                if let Some(Some(member)) = members.borrow_mut().get_mut(index) {
                    member.bounds = Some(bounds);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// The child that paints the ring of the focused member. Add it to
    /// the container after every member.
    pub fn ring(&self, cx: &App) -> Canvas<()> {
        let members = self.members.clone();
        let colour = theme::palette(cx).focus_ring;
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                for member in members.borrow().iter().flatten() {
                    if let Some(bounds) = member.bounds {
                        paint_ring(
                            &member.handle,
                            colour,
                            bounds,
                            member.radius,
                            member.placement,
                            window,
                        );
                    }
                }
            },
        )
        .absolute()
        .size(px(0.))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, FocusHandle, InteractiveElement, ParentElement, Render, TestAppContext,
        VisualTestContext,
    };
    use gpui::{IntoElement, Window, div};

    use super::*;
    use crate::controls::testing::{
        fill_order, keyboard_input, ring_clip, ring_order, ring_quad, solid_order,
    };
    use crate::controls::{Button, SegmentOption, SegmentedControl};
    use crate::overlay::modal::Modal;
    use crate::overlay::popover::Popover;
    use crate::test_support::probe;
    use crate::test_support::ring::ring_alpha;
    use crate::theme;

    // =========================================================
    // Geometry
    // =========================================================

    /// A box of `size` at (30, 30) that carries the ring, with the debug
    /// selector `boxed`.
    struct Boxed {
        handle: FocusHandle,
        radius: f32,
        placement: Placement,
        size: (f32, f32),
        clip: bool,
        /// The width of the carrier's border.
        border: f32,
    }

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (width, height) = self.size;
            let boxed = div()
                .id("boxed")
                .debug_selector(|| "boxed".into())
                .track_focus(&self.handle)
                .w(px(width))
                .h(px(height))
                .border(px(self.border))
                .child(focus_ring(&self.handle, self.radius, self.placement, cx));
            let boxed = if self.clip {
                div()
                    .id("clip")
                    .debug_selector(|| "clip".into())
                    .overflow_hidden()
                    .child(boxed)
                    .into_any_element()
            } else {
                boxed.into_any_element()
            };
            div().p(px(30.)).child(boxed)
        }
    }

    fn boxed(
        cx: &mut TestAppContext,
        radius: f32,
        placement: Placement,
        clip: bool,
        border: f32,
    ) -> &mut VisualTestContext {
        let (_, cx) = cx.add_window_view(|_, cx| Boxed {
            handle: cx.focus_handle().tab_stop(true),
            radius,
            placement,
            size: (80., 24.),
            clip,
            border,
        });
        cx.run_until_parked();
        cx
    }

    /// Tab to the box, the way a person reaches it.
    fn focus_boxed(cx: &mut VisualTestContext) {
        crate::controls::testing::focus_first_tab_stop(cx);
    }

    #[gpui::test]
    fn an_outside_ring_stands_the_reach_off_the_control_with_grown_corners(
        cx: &mut TestAppContext,
    ) {
        let cx = boxed(cx, 6., Placement::OUTSIDE, false, 0.);
        focus_boxed(cx);
        let control = cx.debug_bounds("boxed").expect("laid out");
        let (ring, radius) = ring_quad(cx).expect("a ring");
        let reach = px(REACH);
        assert_eq!(ring.origin, control.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, control.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(radius, 6. + REACH);
    }

    #[gpui::test]
    fn padding_inside_the_carrier_counts_towards_the_gap(cx: &mut TestAppContext) {
        let cx = boxed(cx, 6., Placement::Outside { inset: 2. }, false, 0.);
        focus_boxed(cx);
        let control = cx.debug_bounds("boxed").expect("laid out");
        let (ring, _) = ring_quad(cx).expect("a ring");
        let reach = px(REACH - 2.);
        assert_eq!(ring.origin, control.origin - gpui::point(reach, reach));
    }

    #[gpui::test]
    fn a_border_of_the_carrier_belongs_to_the_control(cx: &mut TestAppContext) {
        let cx = boxed(cx, 6., Placement::bordered(1.), false, 1.);
        focus_boxed(cx);
        let control = cx.debug_bounds("boxed").expect("laid out");
        let (ring, _) = ring_quad(cx).expect("a ring");
        let reach = px(REACH);
        assert_eq!(ring.origin, control.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, control.size + gpui::size(reach * 2., reach * 2.));
    }

    #[gpui::test]
    fn an_inside_ring_follows_the_edge_of_the_bounds(cx: &mut TestAppContext) {
        let cx = boxed(cx, 4., Placement::Inside, false, 0.);
        focus_boxed(cx);
        let control = cx.debug_bounds("boxed").expect("laid out");
        let (ring, radius) = ring_quad(cx).expect("a ring");
        assert_eq!(ring, control);
        assert_eq!(radius, 4.);
    }

    #[gpui::test]
    fn the_ring_keeps_the_clip_of_its_ancestors(cx: &mut TestAppContext) {
        let cx = boxed(cx, 6., Placement::OUTSIDE, true, 0.);
        focus_boxed(cx);
        let clip = cx.debug_bounds("clip").expect("laid out");
        let mask = ring_clip(cx).expect("a ring");
        assert_eq!(
            clip.intersect(&mask),
            mask,
            "the ring is clipped to {mask:?}, outside the ancestor {clip:?}"
        );
    }

    /// A box inside an ancestor at `opacity`, with the ring at full colour.
    struct Faded {
        handle: FocusHandle,
        opacity: f32,
    }

    impl Render for Faded {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().p(px(30.)).opacity(self.opacity).child(
                div()
                    .id("faded")
                    .track_focus(&self.handle)
                    .w(px(80.))
                    .h(px(24.))
                    .child(focus_ring(&self.handle, 6., Placement::OUTSIDE, cx)),
            )
        }
    }

    #[gpui::test]
    fn a_ring_under_a_faded_ancestor_is_painted_faded(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, cx| Faded {
            handle: cx.focus_handle().tab_stop(true),
            opacity: 0.3,
        });
        cx.run_until_parked();
        focus_boxed(cx);
        let alpha = ring_alpha(cx).expect("a ring");
        assert!((alpha - 0.3).abs() < 0.01, "the ring is painted at {alpha}");
    }

    #[gpui::test]
    fn the_ring_is_gone_without_keyboard_focus(cx: &mut TestAppContext) {
        let cx = boxed(cx, 6., Placement::OUTSIDE, false, 0.);
        assert!(ring_quad(cx).is_none());
    }

    // =========================================================
    // Paint order
    // =========================================================

    /// Three segments with the middle one selected, so that its fill
    /// lies where the first segment's ring reaches.
    #[gpui::test]
    fn the_ring_of_a_segment_paints_over_the_selected_segment_next_to_it(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            SegmentedControl::new(
                "view",
                "View",
                vec![
                    SegmentOption::new("a", "Tree"),
                    SegmentOption::new("b", "List"),
                    SegmentOption::new("c", "Grid"),
                ],
                "b",
            )
            .into_any_element()
        });
        // The group is one tab stop, on the shown segment: Shift+Tab-free
        // way to the first one is the arrow key of the roving group.
        crate::controls::testing::focus_first_tab_stop(cx);
        crate::controls::testing::press(cx, "left");
        cx.run_until_parked();
        let ring = ring_order(cx).expect("the first segment shows a ring");
        let selected = fill_order(cx, "segment-1").expect("the selected segment has a fill");
        assert!(
            ring > selected,
            "ring at {ring}, selected fill at {selected}"
        );
    }

    // =========================================================
    // Overlays
    // =========================================================

    /// A window with a focusable button behind an open modal.
    struct BehindModal {
        behind: FocusHandle,
    }

    impl Render for BehindModal {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .size_full()
                .child(
                    div()
                        .p(px(20.))
                        .child(Button::new("behind", "Behind").track_focus(&self.behind)),
                )
                .child(
                    Modal::new("dialog", "Install")
                        .child(div().child("Review."))
                        .primary(Button::new("confirm", "Install")),
                )
        }
    }

    fn behind_modal(cx: &mut TestAppContext) -> (&mut VisualTestContext, FocusHandle) {
        let (view, cx) = cx.add_window_view(|_, cx| BehindModal {
            behind: cx.focus_handle(),
        });
        cx.run_until_parked();
        let behind = view.read_with(cx, |view, _| view.behind.clone());
        (cx, behind)
    }

    #[gpui::test]
    fn a_modal_scrim_covers_the_ring_of_a_control_behind_it(cx: &mut TestAppContext) {
        let (cx, behind) = behind_modal(cx);
        keyboard_input(cx);
        cx.update(|window, cx| window.focus(&behind, cx));
        cx.run_until_parked();
        let ring = ring_order(cx).expect("the control behind the modal has a ring");
        let scrim = cx.update(|_, cx| theme::palette(cx).modal_scrim);
        let scrim = solid_order(cx, scrim).expect("the scrim is painted");
        assert!(ring < scrim, "ring at {ring}, scrim at {scrim}");
    }

    #[gpui::test]
    fn a_control_in_a_modal_draws_its_ring_over_the_modal(cx: &mut TestAppContext) {
        // The modal moves focus onto its primary button when it opens.
        let (cx, _) = behind_modal(cx);
        keyboard_input(cx);
        cx.run_until_parked();
        let ring = ring_order(cx).expect("the control in the modal has a ring");
        let card = fill_order(cx, "modal-card").expect("the card is painted");
        assert!(ring > card, "ring at {ring}, card at {card}");
    }

    /// A focusable button as the popover's trigger, and another one in its
    /// content.
    struct WithPopover {
        trigger: FocusHandle,
        content: FocusHandle,
    }

    impl Render for WithPopover {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().p(px(20.)).child(
                Popover::new("menu")
                    .open(true)
                    .content_height(60.)
                    .trigger(Button::new("trigger", "Open").track_focus(&self.trigger))
                    .child(
                        div()
                            .debug_selector(|| "inner".into())
                            .w(px(120.))
                            .h(px(60.))
                            .bg(gpui::white())
                            .child(Button::new("inner", "Inside").track_focus(&self.content)),
                    ),
            )
        }
    }

    fn with_popover(cx: &mut TestAppContext) -> (&mut VisualTestContext, FocusHandle, FocusHandle) {
        let (view, cx) = cx.add_window_view(|_, cx| WithPopover {
            trigger: cx.focus_handle(),
            content: cx.focus_handle(),
        });
        cx.run_until_parked();
        let (trigger, content) =
            view.read_with(cx, |view, _| (view.trigger.clone(), view.content.clone()));
        (cx, trigger, content)
    }

    #[gpui::test]
    fn an_open_popover_covers_the_ring_of_its_trigger(cx: &mut TestAppContext) {
        let (cx, trigger, _) = with_popover(cx);
        keyboard_input(cx);
        cx.update(|window, cx| window.focus(&trigger, cx));
        cx.run_until_parked();
        let ring = ring_order(cx).expect("the trigger has a ring");
        let panel = fill_order(cx, "inner").expect("the panel is painted");
        assert!(ring < panel, "ring at {ring}, panel at {panel}");
    }

    #[gpui::test]
    fn a_control_in_a_popover_draws_its_ring_over_the_panel(cx: &mut TestAppContext) {
        let (cx, _, content) = with_popover(cx);
        keyboard_input(cx);
        cx.update(|window, cx| window.focus(&content, cx));
        cx.run_until_parked();
        let ring = ring_order(cx).expect("the control in the popover has a ring");
        let panel = fill_order(cx, "inner").expect("the panel is painted");
        assert!(ring > panel, "ring at {ring}, panel at {panel}");
    }

    /// A modal whose body opens a popover over a control below its trigger.
    struct PopoverInModal {
        under: FocusHandle,
    }

    impl Render for PopoverInModal {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Modal::new("dialog", "Pick").child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        Popover::new("menu")
                            .open(true)
                            .content_height(60.)
                            .trigger(Button::new("trigger", "Open"))
                            .child(
                                div()
                                    .debug_selector(|| "inner".into())
                                    .w(px(120.))
                                    .h(px(60.))
                                    .bg(gpui::white()),
                            ),
                    )
                    .child(Button::new("under", "Under").track_focus(&self.under)),
            )
        }
    }

    #[gpui::test]
    fn a_popover_in_a_modal_covers_the_ring_of_a_control_under_its_panel(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| PopoverInModal {
            under: cx.focus_handle(),
        });
        cx.run_until_parked();
        let under = view.read_with(cx, |view, _| view.under.clone());
        keyboard_input(cx);
        cx.update(|window, cx| window.focus(&under, cx));
        cx.run_until_parked();
        let (ring, _) = ring_quad(cx).expect("the control under the panel has a ring");
        let panel = cx.debug_bounds("inner").expect("the panel is laid out");
        assert!(
            ring.intersects(&panel),
            "the ring {ring:?} does not reach the panel {panel:?}"
        );
        let ring_at = ring_order(cx).expect("a ring");
        let panel_at = fill_order(cx, "inner").expect("the panel is painted");
        assert!(ring_at < panel_at, "ring at {ring_at}, panel at {panel_at}");
    }
}
