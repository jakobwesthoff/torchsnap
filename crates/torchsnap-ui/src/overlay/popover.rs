// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Popover`: content that opens next to a trigger, inside the window.
//!
//! The content is drawn through `deferred(anchored(..))`, so it paints
//! above the rest of the window and is not clipped by scrolling parents.
//! macOS rejects GPUI's `AnchoredPopup` window kind, hence the in-window
//! overlay.
//!
//! Two things GPUI's `anchored` does not do are done here. A flip to the
//! other side would put the content over the trigger, as `anchored`
//! mirrors around the anchor point, so [`place`] picks the side from the
//! trigger's bounds and the content's height. And an outside click on the
//! trigger itself must not dismiss, or the trigger's own click would
//! reopen what the dismissal just closed.
//!
//! [`Popover::within`] keeps the content inside an area, such as a card or
//! the whole window. GPUI's snapping acts at the window's edge only, so the
//! side, the height and the horizontal alignment follow the area. Without
//! an area the content starts at the trigger's left edge and GPUI keeps it
//! inside the window.
//!
//! A popover is controlled: the caller owns whether it is open and hears
//! about outside clicks and Escape through `on_dismiss`, and about the
//! pointer leaving trigger and content through `on_leave`. The trigger's
//! bounds live in keyed state, measured while the trigger paints.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    Anchor, AnyElement, App, Bounds, DispatchPhase, ElementId, InteractiveElement, IntoElement,
    MouseMoveEvent, ParentElement, Pixels, Point, Refineable, RenderOnce, StyleRefinement, Styled,
    Window, anchored, canvas, deferred, div, point, px,
};

use crate::layout::Handler;
use crate::scroll::child_id;

/// Which side of its trigger a popover opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Below,
    Above,
}

/// Where a popover goes and how large it may be there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub side: Side,
    pub max_height: f32,
    /// The content ends at the trigger's right edge instead of starting at
    /// its left one.
    pub right_aligned: bool,
    pub max_width: f32,
}

/// Chooses where content that wants `wanted` points of height goes next to
/// `trigger`, inside `area`. Below is preferred. Above wins when the content
/// does not fit below and there is more room above, and the height is then
/// capped to what the chosen side has left after `gap` and `margin`. The
/// content may be as wide as the area less its margins, and it ends at the
/// trigger's right edge when the trigger's centre is in the right half of
/// the area, so it does not run out of the area's right edge.
pub(crate) fn place(
    trigger: Bounds<Pixels>,
    area: Bounds<Pixels>,
    wanted: f32,
    gap: f32,
    margin: f32,
) -> Placement {
    let room_below = f32::from(area.bottom()) - margin - (f32::from(trigger.bottom()) + gap);
    let room_above = f32::from(trigger.top()) - gap - (f32::from(area.top()) + margin);
    let (side, room) = if wanted <= room_below || room_below >= room_above {
        (Side::Below, room_below)
    } else {
        (Side::Above, room_above)
    };
    Placement {
        side,
        max_height: wanted.min(room).max(0.0),
        right_aligned: trigger.center().x > area.center().x,
        max_width: (f32::from(area.size.width) - 2.0 * margin).max(0.0),
    }
}

/// The strip between trigger and content, as wide as the two overlap, or
/// `None` when they overlap neither in width nor are one above the other.
fn gap_between(trigger: Bounds<Pixels>, content: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let left = trigger.left().max(content.left());
    let right = trigger.right().min(content.right());
    if left >= right {
        return None;
    }
    let (top, bottom) = if trigger.bottom() <= content.top() {
        (trigger.bottom(), content.top())
    } else if content.bottom() <= trigger.top() {
        (content.bottom(), trigger.top())
    } else {
        return None;
    };
    Some(Bounds::from_corners(point(left, top), point(right, bottom)))
}

/// Whether a pointer at `position` still counts as on the popover: on the
/// trigger, on the content or in the gap between them, which the pointer
/// crosses on its way from one to the other.
fn in_hover_zone(
    position: Point<Pixels>,
    trigger: Bounds<Pixels>,
    content: Bounds<Pixels>,
) -> bool {
    trigger.contains(&position)
        || content.contains(&position)
        || gap_between(trigger, content).is_some_and(|gap| gap.contains(&position))
}

/// The trigger's bounds as the last frame painted them.
type MeasuredBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    trigger: Option<AnyElement>,
    content: Vec<AnyElement>,
    open: bool,
    content_height: Option<f32>,
    match_trigger_width: bool,
    area: Option<Bounds<Pixels>>,
    on_dismiss: Option<Handler>,
    on_leave: Option<Handler>,
    style: StyleRefinement,
}

impl Popover {
    /// The space between the trigger and the content.
    pub const GAP: f32 = 4.0;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            trigger: None,
            content: Vec::new(),
            open: false,
            content_height: None,
            match_trigger_width: false,
            area: None,
            on_dismiss: None,
            on_leave: None,
            style: StyleRefinement::default(),
        }
    }

    /// The element the content opens next to. A click on it is the
    /// caller's to handle: it never counts as an outside click.
    #[must_use]
    pub fn trigger(mut self, trigger: impl IntoElement) -> Self {
        self.trigger = Some(trigger.into_any_element());
        self
    }

    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The height the content takes when nothing limits it. It decides
    /// the side the content opens on, and the content is given this
    /// height, or less where the window has no more room, so a scrolling
    /// child can fill it.
    #[must_use]
    pub fn content_height(mut self, height: f32) -> Self {
        self.content_height = Some(height);
        self
    }

    /// Makes the content at least as wide as the trigger.
    #[must_use]
    pub fn match_trigger_width(mut self, match_width: bool) -> Self {
        self.match_trigger_width = match_width;
        self
    }

    /// Keeps the content inside `area`.
    #[must_use]
    pub fn within(mut self, area: Bounds<Pixels>) -> Self {
        self.area = Some(area);
        self
    }

    /// Runs when the pointer leaves the trigger and the content.
    #[must_use]
    pub fn on_leave(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_leave = Some(Rc::new(handler));
        self
    }

    /// Runs on a click outside the content and the trigger, and on
    /// Escape while focus is inside the popover's tree.
    #[must_use]
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl Styled for Popover {
    /// Styles the box around the trigger, whose bounds the content
    /// aligns to.
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Popover {
    /// The children are the content.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let measured: MeasuredBounds = window
            .use_keyed_state(child_id(&self.id, "trigger-bounds"), cx, |_, _| {
                MeasuredBounds::default()
            })
            .read(cx)
            .clone();
        let content_measured: MeasuredBounds = window
            .use_keyed_state(child_id(&self.id, "content-bounds"), cx, |_, _| {
                MeasuredBounds::default()
            })
            .read(cx)
            .clone();
        let trigger_bounds = measured.get();
        let window_bounds = Bounds::new(point(px(0.0), px(0.0)), window.viewport_size());
        // The space kept free between the content and the area's edges.
        let window_margin = crate::theme::metrics(cx).window_margin;
        let open = self.open;
        let on_dismiss = self.on_dismiss;
        let area = self.area;

        // The first frame of an open popover has no measurement yet. The
        // content waits one frame instead of flashing at the window's
        // corner. `refresh` does nothing while a frame is drawn, so it
        // runs once the frame is done.
        if open && trigger_bounds.is_none() {
            window.defer(cx, |window, _| window.refresh());
        }

        let floating = match trigger_bounds.filter(|_| open) {
            Some(trigger) => {
                let keep_inside = area.unwrap_or(window_bounds);
                let wanted = self
                    .content_height
                    .unwrap_or_else(|| f32::from(keep_inside.size.height));
                let placement = place(
                    trigger,
                    keep_inside,
                    wanted,
                    Self::GAP,
                    f32::from(window_margin),
                );
                let right = area.is_some() && placement.right_aligned;
                let (anchor, x, y) = match (placement.side, right) {
                    (Side::Below, false) => (
                        Anchor::TopLeft,
                        trigger.left(),
                        trigger.bottom() + px(Self::GAP),
                    ),
                    (Side::Below, true) => (
                        Anchor::TopRight,
                        trigger.right(),
                        trigger.bottom() + px(Self::GAP),
                    ),
                    (Side::Above, false) => (
                        Anchor::BottomLeft,
                        trigger.left(),
                        trigger.top() - px(Self::GAP),
                    ),
                    (Side::Above, true) => (
                        Anchor::BottomRight,
                        trigger.right(),
                        trigger.top() - px(Self::GAP),
                    ),
                };
                let dismiss = on_dismiss.clone();
                let measure_content = content_measured.clone();
                // A flex column, so a child that may shrink (`min_h_0`)
                // scrolls in the height the room leaves.
                let panel = div()
                    .debug_selector(|| "popover-content".into())
                    .relative()
                    .flex()
                    .flex_col()
                    .occlude()
                    .when(self.match_trigger_width, |panel| {
                        panel.min_w(trigger.size.width)
                    })
                    .when_some(self.content_height, |panel, height| {
                        panel.h(px(height.min(placement.max_height)))
                    })
                    .when(area.is_some(), |panel| panel.max_w(px(placement.max_width)))
                    .max_h(px(placement.max_height))
                    .on_mouse_down_out(move |event, window, cx| {
                        if trigger.contains(&event.position) {
                            return;
                        }
                        if let Some(dismiss) = &dismiss {
                            dismiss(window, cx);
                        }
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| measure_content.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(self.content);
                Some(
                    deferred(
                        anchored()
                            .anchor(anchor)
                            .position(point(x, y))
                            .snap_to_window_with_margin(window_margin)
                            .child(panel),
                    )
                    .with_priority(1),
                )
            }
            None => None,
        };

        let key_dismiss = on_dismiss;
        let on_leave = self.on_leave.filter(|_| open);
        // Whether the pointer was on the popover at the last move, so
        // `on_leave` runs once per exit and not on every move outside.
        let was_on = window
            .use_keyed_state(child_id(&self.id, "pointer-on"), cx, |_, _| {
                Rc::new(Cell::new(true))
            })
            .read(cx)
            .clone();
        if !open {
            was_on.set(true);
        }
        let mut host = div().id(self.id).relative();
        host.style().refine(&self.style);
        host.on_key_down(move |event, window, cx| {
            if open
                && event.keystroke.key == "escape"
                && !event.keystroke.modifiers.modified()
                && let Some(dismiss) = &key_dismiss
            {
                cx.stop_propagation();
                dismiss(window, cx);
            }
        })
        .child(
            canvas(
                move |bounds, _, _| {
                    measured.set(Some(bounds));
                    bounds
                },
                move |_, trigger, window, _| {
                    let Some(on_leave) = on_leave else { return };
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let Some(content) = content_measured.get() else {
                            return;
                        };
                        let on = in_hover_zone(event.position, trigger, content);
                        if was_on.replace(on) && !on {
                            on_leave(window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
        .children(self.trigger)
        .children(floating)
    }
}

#[cfg(test)]
#[path = "popover_tests.rs"]
mod tests;
