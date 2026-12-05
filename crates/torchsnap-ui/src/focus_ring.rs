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
//!
//! The renderer draws the ring of a primitive `div` whose look asks for it
//! with [`box_ring`], round the `div`'s border box. Whether it shows there
//! is the tree owner's focused state, not the condition above.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, Canvas, Edges, FocusHandle, Hsla, Pixels, Styled, Window, canvas, px,
    quad, transparent_black,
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

/// The ring round the box that carries it as a child, in `colour`: its
/// outer edge [`REACH`] beyond the box's border box, with the box's corners
/// grown by as much. `border` is how wide the border of each side is, which
/// lies outside the padding box the child fills, and `radius` the corner
/// radius of the border box, `None` for half its shorter side. The caller
/// adds it only while the ring shows.
pub fn box_ring(border: Edges<Pixels>, radius: Option<Pixels>, colour: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let control = bounds.extend(border);
            let half = f32::from(control.size.width).min(f32::from(control.size.height)) / 2.;
            let radius = radius.map_or(half, |radius| f32::from(radius).min(half));
            window.paint_quad(quad(
                control.dilate(px(REACH)),
                px(radius + REACH),
                transparent_black(),
                px(WIDTH),
                colour,
                BorderStyle::Solid,
            ));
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
#[path = "focus_ring_tests.rs"]
mod tests;
