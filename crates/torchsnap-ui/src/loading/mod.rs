// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one loading state of the launcher's views: a tinted box or a
//! centred message that shows only once the wait has lasted [`LOADING_AFTER`],
//! so an answer that comes quickly never flashes it.
//!
//! The component keeps its own wait: it starts when it is first drawn and
//! ends when its owner stops drawing it, because GPUI drops state that a
//! frame did not touch. A new wait of the same id starts a new count.

mod shimmer;

use std::time::Duration;

use gpui::{
    App, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render, RenderOnce,
    SharedString, Styled, Task, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::released::ignore_released;
use crate::theme::{self, Theme};

/// How long a wait must last before the loading state shows. The
/// launcher's busy indicator waits as long.
pub const LOADING_AFTER: Duration = Duration::from_millis(150);

/// How strongly a skeleton's shapes show against the surface.
pub const SKELETON_OPACITY: f32 = 0.15;

/// What the loading state looks like.
#[derive(Clone)]
enum Shape {
    /// A tinted box that fills its parent.
    Block,
    /// A line of text centred in its parent.
    Message(SharedString),
}

/// The loading state of something that has not arrived. Draw it in place of
/// what is awaited; it draws nothing until the wait is [`LOADING_AFTER`]
/// old, and keeps the room of its parent meanwhile.
#[derive(IntoElement)]
pub struct Loading {
    id: ElementId,
    shape: Shape,
    after: Duration,
    elapsed: Duration,
}

impl Loading {
    /// A tinted box with a shimmer, the place of an image on its way.
    pub fn block(id: impl Into<ElementId>) -> Self {
        Self::new(id, Shape::Block)
    }

    /// `text` centred in the parent, the place of a pane's content on its
    /// way.
    pub fn message(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Shape::Message(text.into()))
    }

    fn new(id: impl Into<ElementId>, shape: Shape) -> Self {
        Self {
            id: id.into(),
            shape,
            after: LOADING_AFTER,
            elapsed: Duration::ZERO,
        }
    }

    /// Waits `after` instead of [`LOADING_AFTER`].
    #[must_use]
    pub fn after(mut self, after: Duration) -> Self {
        self.after = after;
        self
    }

    /// Counts the wait as `elapsed` older than it is. A story or a
    /// reference image shows the state at a chosen point of its wait this
    /// way, since it cannot move the clock.
    #[must_use]
    pub fn elapsed(mut self, elapsed: Duration) -> Self {
        self.elapsed = elapsed;
        self
    }
}

impl RenderOnce for Loading {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let wait = window.use_keyed_state(self.id, cx, |_, _| Wait::new());
        wait.update(cx, |wait, _| {
            wait.shape = self.shape;
            wait.after = self.after;
            wait.elapsed = self.elapsed;
        });
        wait
    }
}

/// One wait. It is its own view so that the shimmer's frames redraw this
/// box alone, not the view that owns the pane.
struct Wait {
    shape: Shape,
    after: Duration,
    elapsed: Duration,
    /// When the wait began, set by the first frame that draws it.
    since: Option<std::time::Instant>,
    /// Redraws the view when the debounce ends. Dropped with the view.
    timer: Option<Task<()>>,
}

#[cfg(test)]
thread_local! {
    /// How many waits of this test's thread exist, for the test that a
    /// finished wait is released along with its timer.
    static LIVE_WAITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl Drop for Wait {
    fn drop(&mut self) {
        LIVE_WAITS.with(|live| live.set(live.get() - 1));
    }
}

impl Wait {
    fn new() -> Self {
        #[cfg(test)]
        LIVE_WAITS.with(|live| live.set(live.get() + 1));
        Self {
            shape: Shape::Block,
            after: LOADING_AFTER,
            elapsed: Duration::ZERO,
            since: None,
            timer: None,
        }
    }
}

impl Render for Wait {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let since = *self.since.get_or_insert(now);
        let waited = now.saturating_duration_since(since) + self.elapsed;
        let root = div().id("loading").size_full().relative().overflow_hidden();

        // The box keeps its room while nothing shows, so the layout does
        // not move when the state appears.
        if waited < self.after {
            if self.timer.is_none() {
                let wait = self.after - waited;
                self.timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    ignore_released(this.update(cx, |_, cx| cx.notify()));
                }));
            }
            return Accessible::new(Role::Group).hidden().apply(root);
        }
        self.timer = None;

        let palette = theme::palette(cx);
        let tint = palette.text_muted.opacity(SKELETON_OPACITY);
        // The debounce is not motion, so it applies under reduced motion
        // too; only the shimmer is left out.
        let shimmer = (!Theme::of(cx).reduce_motion).then(|| {
            window.request_animation_frame();
            shimmer::band(shimmer::phase(waited), palette.text_primary.opacity(0.06))
        });
        match &self.shape {
            Shape::Block => Accessible::new(Role::Group).hidden().apply(
                root.debug_selector(|| "loading-block".into())
                    .rounded(px(6.))
                    .bg(tint)
                    .children(shimmer),
            ),
            Shape::Message(text) => Accessible::announcement(text.clone()).apply(
                root.flex().items_center().justify_center().child(
                    div()
                        .debug_selector(|| "loading-message".into())
                        .relative()
                        .overflow_hidden()
                        .px(px(12.))
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(tint)
                        .text_size(px(12.))
                        .text_color(palette.text_secondary)
                        .child(text.clone())
                        .children(shimmer),
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, WindowAppearance, px};
    use std::{cell::Cell, rc::Rc};

    use super::*;

    const SLICE: Duration = Duration::from_millis(1);

    /// Draws a [`Loading`] until `arrived`, counting its own renders.
    struct Host {
        arrived: bool,
        message: bool,
        elapsed: Duration,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let wait = if self.message {
                Loading::message("wait", "Loading")
            } else {
                Loading::block("wait")
            };
            theme::window_root(cx).child(
                div()
                    .debug_selector(|| "parent".into())
                    .w(px(200.))
                    .h(px(100.))
                    .when_some((!self.arrived).then_some(wait), |parent, wait| {
                        parent.child(wait.elapsed(self.elapsed))
                    }),
            )
        }
    }

    use gpui::prelude::FluentBuilder as _;

    fn open(
        cx: &mut TestAppContext,
        message: bool,
        elapsed: Duration,
    ) -> (Entity<Host>, Rc<Cell<usize>>, &mut VisualTestContext) {
        cx.update(|cx| theme::Theme::force(WindowAppearance::Light, cx));
        let renders = Rc::new(Cell::new(0));
        let counter = renders.clone();
        let (host, cx) = cx.add_window_view(move |_, _| Host {
            arrived: false,
            message,
            elapsed,
            renders: counter,
        });
        draw(cx);
        (host, renders, cx)
    }

    /// Lets the timers that are due run, then draws the window.
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
    }

    fn pass(cx: &mut VisualTestContext, by: Duration) {
        cx.executor().advance_clock(by);
        draw(cx);
    }

    fn arrive(host: &Entity<Host>, arrived: bool, cx: &mut VisualTestContext) {
        host.update(cx, |host, cx| {
            host.arrived = arrived;
            cx.notify();
        });
        draw(cx);
    }

    /// How many quads of the last frame have the skeleton's tint.
    fn tinted(cx: &mut VisualTestContext) -> usize {
        cx.update(|window, cx| {
            let tint = theme::palette(cx).text_muted.opacity(SKELETON_OPACITY);
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background.as_solid() == Some(tint))
                .count()
        })
    }

    /// The left edges of the shimmer's quads in the last frame.
    fn band_edges(cx: &mut VisualTestContext) -> Vec<f32> {
        cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background.as_solid().is_none())
                .map(|quad| quad.bounds.origin.x.0)
                .collect()
        })
    }

    #[gpui::test]
    fn nothing_is_drawn_before_the_debounce(cx: &mut TestAppContext) {
        for message in [false, true] {
            let (_, _, cx) = open(cx, message, Duration::ZERO);
            assert_eq!(tinted(cx), 0, "drawn at once");
            pass(cx, LOADING_AFTER - SLICE);
            assert_eq!(tinted(cx), 0, "drawn 1 ms before the debounce ended");
        }
    }

    #[gpui::test]
    fn the_state_is_drawn_once_the_debounce_has_passed(cx: &mut TestAppContext) {
        for message in [false, true] {
            let (_, _, cx) = open(cx, message, Duration::ZERO);
            pass(cx, LOADING_AFTER);
            assert!(tinted(cx) > 0, "nothing drawn after the debounce");
            pass(cx, LOADING_AFTER * 4);
            assert!(tinted(cx) > 0, "the state went away again");
        }
    }

    #[gpui::test]
    fn content_that_arrives_in_time_never_shows_the_state(cx: &mut TestAppContext) {
        let (host, renders, cx) = open(cx, false, Duration::ZERO);
        assert_eq!(LIVE_WAITS.with(Cell::get), 1);
        pass(cx, LOADING_AFTER - Duration::from_millis(50));
        arrive(&host, true, cx);
        assert_eq!(
            LIVE_WAITS.with(Cell::get),
            0,
            "the finished wait, and with it its timer, is still alive"
        );
        // The clock passes without a draw of the test's own: a timer that
        // fires would dirty the window and the platform would draw it.
        let drawn = renders.get();
        cx.executor().advance_clock(LOADING_AFTER * 4);
        cx.run_until_parked();
        assert_eq!(
            renders.get(),
            drawn,
            "the timer of a finished wait still redrew the window"
        );
        draw(cx);
        assert_eq!(tinted(cx), 0, "the state showed after the content came");
    }

    #[gpui::test]
    fn a_new_wait_counts_from_its_own_start(cx: &mut TestAppContext) {
        let (host, _, cx) = open(cx, false, Duration::ZERO);
        pass(cx, LOADING_AFTER);
        assert!(tinted(cx) > 0);
        arrive(&host, true, cx);
        assert_eq!(tinted(cx), 0);
        pass(cx, LOADING_AFTER * 4);

        arrive(&host, false, cx);
        assert_eq!(tinted(cx), 0, "the new wait inherited the old one's age");
        pass(cx, LOADING_AFTER - SLICE);
        assert_eq!(tinted(cx), 0);
        pass(cx, SLICE);
        assert!(tinted(cx) > 0);
    }

    #[gpui::test]
    fn an_elapsed_offset_shows_the_state_at_once(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, false, LOADING_AFTER);
        assert!(tinted(cx) > 0);
        let (_, _, cx) = open(cx, false, LOADING_AFTER - SLICE);
        assert_eq!(tinted(cx), 0);
    }

    #[gpui::test]
    fn the_shimmer_moves_with_the_clock_and_asks_for_frames(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, false, Duration::ZERO);
        pass(cx, LOADING_AFTER);
        let first = band_edges(cx);
        assert!(!first.is_empty(), "no shimmer drawn");
        assert!(
            cx.update(|window, cx| window.simulate_next_frame(cx)) > 0,
            "the shimmer asked for no frame"
        );
        pass(cx, Duration::from_millis(300));
        assert_ne!(band_edges(cx), first, "the band stood still");
    }

    #[gpui::test]
    fn under_reduced_motion_the_state_is_still_and_asks_for_no_frames(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, false, Duration::ZERO);
        cx.update(|_, cx| theme::Theme::set_reduce_motion(true, cx));
        pass(cx, LOADING_AFTER);
        assert!(tinted(cx) > 0, "the state must still show");
        assert!(band_edges(cx).is_empty(), "a band is drawn");
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(
            cx.update(|window, cx| window.simulate_next_frame(cx)),
            0,
            "a still state asked for frames"
        );
    }

    #[gpui::test]
    fn a_block_fills_its_parent_and_a_message_is_centred_in_it(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, false, LOADING_AFTER);
        let parent = cx.debug_bounds("parent").expect("the parent is laid out");
        let block = cx
            .debug_bounds("loading-block")
            .expect("the block is laid out");
        assert_eq!(block, parent);

        let (_, _, cx) = open(cx, true, LOADING_AFTER);
        let parent = cx.debug_bounds("parent").expect("the parent is laid out");
        let message = cx
            .debug_bounds("loading-message")
            .expect("the message is laid out");
        let (parent_centre, message_centre) = (parent.center(), message.center());
        assert!((f32::from(parent_centre.x) - f32::from(message_centre.x)).abs() < 1.0);
        assert!((f32::from(parent_centre.y) - f32::from(message_centre.y)).abs() < 1.0);
    }
}
