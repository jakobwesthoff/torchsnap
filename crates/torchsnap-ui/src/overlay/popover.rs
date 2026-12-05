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
//! A popover is controlled: the caller owns whether it is open and hears
//! about outside clicks and Escape through `on_dismiss`. The trigger's
//! bounds live in keyed state, measured while the trigger paints.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    Anchor, AnyElement, App, Bounds, ElementId, InteractiveElement, IntoElement, ParentElement,
    Pixels, Refineable, RenderOnce, StyleRefinement, Styled, Window, anchored, canvas, deferred,
    div, point, px,
};

use crate::layout::Handler;
use crate::scroll::child_id;

/// Which side of its trigger a popover opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Below,
    Above,
}

/// Where a popover goes and how tall it may be there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub side: Side,
    pub max_height: f32,
}

/// Chooses the side of a trigger spanning `trigger_top..trigger_bottom`
/// for content that wants `wanted` points of height in a window
/// `window_height` high. Below is preferred. Above wins when the content
/// does not fit below and there is more room above, and the height is then
/// capped to what the chosen side has left after `gap` and `margin`.
pub(crate) fn place(
    trigger_top: f32,
    trigger_bottom: f32,
    window_height: f32,
    wanted: f32,
    gap: f32,
    margin: f32,
) -> Placement {
    let room_below = window_height - margin - (trigger_bottom + gap);
    let room_above = trigger_top - gap - margin;
    let (side, room) = if wanted <= room_below || room_below >= room_above {
        (Side::Below, room_below)
    } else {
        (Side::Above, room_above)
    };
    Placement {
        side,
        max_height: wanted.min(room).max(0.0),
    }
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
    on_dismiss: Option<Handler>,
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
            on_dismiss: None,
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
        let trigger_bounds = measured.get();
        let window_height = f32::from(window.viewport_size().height);
        // The space kept free between the content and the window's edges.
        let window_margin = crate::theme::metrics(cx).window_margin;
        let open = self.open;
        let on_dismiss = self.on_dismiss;

        // The first frame of an open popover has no measurement yet. The
        // content waits one frame instead of flashing at the window's
        // corner. `refresh` does nothing while a frame is drawn, so it
        // runs once the frame is done.
        if open && trigger_bounds.is_none() {
            window.defer(cx, |window, _| window.refresh());
        }

        let floating = match trigger_bounds.filter(|_| open) {
            Some(trigger) => {
                let wanted = self.content_height.unwrap_or(window_height);
                let placement = place(
                    f32::from(trigger.top()),
                    f32::from(trigger.bottom()),
                    window_height,
                    wanted,
                    Self::GAP,
                    f32::from(window_margin),
                );
                let (anchor, y) = match placement.side {
                    Side::Below => (Anchor::TopLeft, trigger.bottom() + px(Self::GAP)),
                    Side::Above => (Anchor::BottomLeft, trigger.top() - px(Self::GAP)),
                };
                let dismiss = on_dismiss.clone();
                let panel = div()
                    .debug_selector(|| "popover-content".into())
                    .occlude()
                    .when(self.match_trigger_width, |panel| {
                        panel.min_w(trigger.size.width)
                    })
                    .when_some(self.content_height, |panel, height| {
                        panel.h(px(height.min(placement.max_height)))
                    })
                    .max_h(px(placement.max_height))
                    .on_mouse_down_out(move |event, window, cx| {
                        if trigger.contains(&event.position) {
                            return;
                        }
                        if let Some(dismiss) = &dismiss {
                            dismiss(window, cx);
                        }
                    })
                    .children(self.content);
                Some(
                    deferred(
                        anchored()
                            .anchor(anchor)
                            .position(point(trigger.left(), y))
                            .snap_to_window_with_margin(window_margin)
                            .child(panel),
                    )
                    .with_priority(1),
                )
            }
            None => None,
        };

        let key_dismiss = on_dismiss;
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
                move |bounds, _, _| measured.set(Some(bounds)),
                |_, _, _, _| {},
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
