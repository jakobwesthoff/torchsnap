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

use crate::focus_ring;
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
    /// The space kept free between the content and the window's edges.
    pub const WINDOW_MARGIN: f32 = 8.0;
    /// The priority the content draws at, above the default of a modal's
    /// scrim and of the focus rings behind it.
    const LAYER_PRIORITY: usize = 1;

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
                    Self::WINDOW_MARGIN,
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
                    .children(
                        self.content
                            .into_iter()
                            .map(|content| focus_ring::layer(content, Self::LAYER_PRIORITY)),
                    );
                Some(
                    deferred(
                        anchored()
                            .anchor(anchor)
                            .position(point(trigger.left(), y))
                            .snap_to_window_with_margin(px(Self::WINDOW_MARGIN))
                            .child(panel),
                    )
                    .with_priority(Self::LAYER_PRIORITY),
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
mod tests {
    use gpui::{
        Bounds, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render,
        StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, div, point, px,
    };

    use super::*;
    use crate::controls::testing::{Count, focus_first_tab_stop, press};

    const TRIGGER: (f32, f32) = (80.0, 28.0);
    const CONTENT: (f32, f32) = (200.0, 120.0);

    /// A window holding one popover whose trigger sits at `(x, y)`.
    struct Host {
        x: f32,
        y: f32,
        open: bool,
        content: (f32, f32),
        dismissed: Count,
        match_width: bool,
    }

    impl Host {
        fn at(x: f32, y: f32, dismissed: &Count) -> Self {
            Self {
                x,
                y,
                open: true,
                content: CONTENT,
                dismissed: dismissed.clone(),
                match_width: false,
            }
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
            let dismissed = self.dismissed.clone();
            let (width, height) = self.content;
            div().size_full().child(
                div().absolute().left(px(self.x)).top(px(self.y)).child(
                    Popover::new("popover")
                        .open(self.open)
                        .content_height(height)
                        .match_trigger_width(self.match_width)
                        .on_dismiss(move |_, _| dismissed.bump())
                        .trigger(
                            div()
                                .id("trigger")
                                .tab_stop(true)
                                .focusable()
                                .debug_selector(|| "popover-trigger".into())
                                .w(px(TRIGGER.0))
                                .h(px(TRIGGER.1)),
                        )
                        .child(
                            div()
                                .debug_selector(|| "inner".into())
                                .w(px(width))
                                .h(px(height)),
                        ),
                ),
            )
        }
    }

    fn host(
        cx: &mut TestAppContext,
        build: impl FnOnce(&Count) -> Host,
    ) -> (&mut VisualTestContext, Count, gpui::Entity<Host>) {
        let count = Count::default();
        let host = build(&count);
        let (view, cx) = cx.add_window_view(|_, _| host);
        cx.run_until_parked();
        (cx, count, view)
    }

    fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn window_size(cx: &mut VisualTestContext) -> (f32, f32) {
        cx.update(|window, _| {
            let size = window.viewport_size();
            (f32::from(size.width), f32::from(size.height))
        })
    }

    #[gpui::test]
    fn a_closed_popover_draws_only_its_trigger(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host {
            open: false,
            ..Host::at(100.0, 100.0, count)
        });
        assert!(cx.debug_bounds("popover-trigger").is_some());
        assert!(cx.debug_bounds("popover-content").is_none());
    }

    #[gpui::test]
    fn an_open_popover_sits_below_its_trigger_aligned_to_its_left_edge(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        let trigger = bounds(cx, "popover-trigger");
        let content = bounds(cx, "popover-content");
        assert_eq!(content.left(), trigger.left());
        assert_eq!(
            f32::from(content.top()),
            f32::from(trigger.bottom()) + Popover::GAP
        );
        assert_eq!(f32::from(content.size.height), CONTENT.1);
    }

    #[gpui::test]
    fn a_trigger_near_the_bottom_opens_the_content_above_without_covering_it(
        cx: &mut TestAppContext,
    ) {
        let (_, height) = {
            let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
            window_size(cx)
        };
        let (cx, _, _) = host(cx, |count| {
            Host::at(100.0, height - TRIGGER.1 - 10.0, count)
        });
        let trigger = bounds(cx, "popover-trigger");
        let content = bounds(cx, "popover-content");
        assert_eq!(
            f32::from(content.bottom()),
            f32::from(trigger.top()) - Popover::GAP
        );
        assert!(content.top() >= px(0.));
    }

    #[gpui::test]
    fn a_trigger_at_the_top_edge_opens_below(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host::at(100.0, 0.0, count));
        let trigger = bounds(cx, "popover-trigger");
        let content = bounds(cx, "popover-content");
        assert!(content.top() >= trigger.bottom());
    }

    #[gpui::test]
    fn a_trigger_at_the_right_edge_keeps_the_content_inside_the_window(cx: &mut TestAppContext) {
        let width = {
            let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
            window_size(cx).0
        };
        let (cx, _, _) = host(cx, |count| Host::at(width - TRIGGER.0, 100.0, count));
        let content = bounds(cx, "popover-content");
        assert_eq!(f32::from(content.right()), width - Popover::WINDOW_MARGIN);
    }

    #[gpui::test]
    fn a_trigger_at_the_left_edge_keeps_the_content_inside_the_window(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host::at(0.0, 100.0, count));
        let content = bounds(cx, "popover-content");
        assert!(content.left() >= px(0.));
        assert!(content.right() <= px(window_size(cx).0));
    }

    #[gpui::test]
    fn content_taller_than_the_room_is_capped_to_the_window(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host {
            content: (200.0, 5000.0),
            ..Host::at(100.0, 100.0, count)
        });
        let (_, height) = window_size(cx);
        let content = bounds(cx, "popover-content");
        assert!(content.top() >= px(0.));
        assert!(f32::from(content.bottom()) <= height - Popover::WINDOW_MARGIN);
    }

    #[gpui::test]
    fn the_content_can_be_as_wide_as_the_trigger(cx: &mut TestAppContext) {
        let (cx, _, _) = host(cx, |count| Host {
            content: (20.0, 40.0),
            match_width: true,
            ..Host::at(100.0, 100.0, count)
        });
        assert_eq!(
            bounds(cx, "popover-content").size.width,
            bounds(cx, "popover-trigger").size.width
        );
    }

    #[gpui::test]
    fn a_click_outside_dismisses_once(cx: &mut TestAppContext) {
        let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        cx.simulate_click(point(px(600.), px(500.)), Modifiers::default());
        assert_eq!(dismissed.get(), 1);
    }

    #[gpui::test]
    fn a_click_inside_the_content_does_not_dismiss(cx: &mut TestAppContext) {
        let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        let content = bounds(cx, "popover-content");
        cx.simulate_click(content.center(), Modifiers::default());
        assert_eq!(dismissed.get(), 0);
    }

    #[gpui::test]
    fn a_click_on_the_trigger_is_not_an_outside_click(cx: &mut TestAppContext) {
        let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        let trigger = bounds(cx, "popover-trigger");
        cx.simulate_click(trigger.center(), Modifiers::default());
        assert_eq!(dismissed.get(), 0);
    }

    #[gpui::test]
    fn a_click_outside_a_closed_popover_dismisses_nothing(cx: &mut TestAppContext) {
        let (cx, dismissed, _) = host(cx, |count| Host {
            open: false,
            ..Host::at(100.0, 100.0, count)
        });
        cx.simulate_click(point(px(600.), px(500.)), Modifiers::default());
        assert_eq!(dismissed.get(), 0);
    }

    #[gpui::test]
    fn escape_dismisses_an_open_popover_and_ignores_a_closed_one(cx: &mut TestAppContext) {
        let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        focus_first_tab_stop(cx);
        press(cx, "escape");
        assert_eq!(dismissed.get(), 1);

        let (cx, dismissed, _) = host(cx, |count| Host {
            open: false,
            ..Host::at(100.0, 100.0, count)
        });
        focus_first_tab_stop(cx);
        press(cx, "escape");
        assert_eq!(dismissed.get(), 0);
    }

    #[gpui::test]
    fn the_trigger_keeps_its_place_when_the_popover_opens(cx: &mut TestAppContext) {
        let (cx, _, view) = host(cx, |count| Host {
            open: false,
            ..Host::at(100.0, 100.0, count)
        });
        let closed = bounds(cx, "popover-trigger");
        view.update(cx, |host, cx| {
            host.open = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(bounds(cx, "popover-trigger"), closed);
        assert!(cx.debug_bounds("popover-content").is_some());
    }

    const GAP: f32 = 4.0;
    const MARGIN: f32 = 8.0;

    fn at(top: f32, bottom: f32, wanted: f32) -> Placement {
        place(top, bottom, 600.0, wanted, GAP, MARGIN)
    }

    #[test]
    fn content_that_fits_below_opens_below_at_its_full_height() {
        assert_eq!(
            at(100.0, 128.0, 200.0),
            Placement {
                side: Side::Below,
                max_height: 200.0
            }
        );
    }

    #[test]
    fn content_that_does_not_fit_below_flips_above_when_there_is_room() {
        assert_eq!(
            at(400.0, 428.0, 300.0),
            Placement {
                side: Side::Above,
                max_height: 300.0
            }
        );
    }

    #[test]
    fn content_that_fits_neither_side_takes_the_roomier_side_capped() {
        // Below: 600 - 8 - (428 + 4) = 160. Above: 400 - 4 - 8 = 388.
        assert_eq!(
            at(400.0, 428.0, 500.0),
            Placement {
                side: Side::Above,
                max_height: 388.0
            }
        );
        // Below: 600 - 8 - (110 + 4) = 478. Above: 80 - 4 - 8 = 68.
        assert_eq!(
            at(80.0, 110.0, 800.0),
            Placement {
                side: Side::Below,
                max_height: 478.0
            }
        );
    }

    #[test]
    fn equal_room_prefers_below() {
        // Below: 600 - 8 - (308 + 4) = 280. Above: 292 - 4 - 8 = 280.
        let placement = place(292.0, 308.0, 600.0, 900.0, GAP, MARGIN);
        assert_eq!(placement.side, Side::Below);
    }

    #[test]
    fn a_trigger_with_no_room_on_either_side_gets_zero_height_not_negative() {
        let placement = place(0.0, 600.0, 600.0, 100.0, GAP, MARGIN);
        assert_eq!(placement.max_height, 0.0);
    }

    #[test]
    fn zero_wanted_height_stays_zero() {
        assert_eq!(at(100.0, 128.0, 0.0).max_height, 0.0);
    }
}
