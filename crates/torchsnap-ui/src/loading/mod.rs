// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one loading state of a view: a tinted box or the outline of a
//! detail that shows only once the wait has lasted [`LOADING_AFTER`],
//! so an answer that comes quickly never flashes it.
//!
//! The component keeps its own wait: it starts when it is first drawn and
//! ends when its owner stops drawing it, because GPUI drops state that a
//! frame did not touch. A new wait of the same id starts a new count.

mod shimmer;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render, RenderOnce,
    Styled, Task, Window, canvas, div, px, relative,
};

use crate::a11y::{Accessible, Role};
use crate::released::ignore_released;
use crate::theme::{self, Theme};

/// How long a wait must last before the loading state shows.
pub const LOADING_AFTER: Duration = Duration::from_millis(150);

/// How strongly a skeleton's shapes show against the surface.
pub const SKELETON_OPACITY: f32 = 0.15;

/// The width of one fact of the ghost, and the space between two.
const CELL_WIDTH: f32 = 96.0;
const CELL_GAP: f32 = 24.0;
/// The widths of a fact's label bar and value bar.
const LABEL_WIDTH: f32 = 36.0;
const VALUE_WIDTH: f32 = 80.0;

/// What the loading state looks like.
#[derive(Clone)]
enum Shape {
    /// A tinted box that fills its parent.
    Block,
    /// The outline of a detail: text lines above, facts below.
    Ghost,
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

    /// The outline of a pane's content on its way, filling the parent:
    /// bars where its text and its facts will stand.
    pub fn ghost(id: impl Into<ElementId>) -> Self {
        Self::new(id, Shape::Ghost)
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
    /// The width the last frame laid the box out at, which the shimmer's
    /// band is placed by.
    width: Rc<Cell<f32>>,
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
            width: Rc::default(),
        }
    }
}

impl Render for Wait {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let since = *self.since.get_or_insert(now);
        let waited = now.saturating_duration_since(since) + self.elapsed;
        let measured = Rc::clone(&self.width);
        let root = div()
            .id("loading")
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| measured.set(f32::from(bounds.size.width)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            );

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
        let phase = (!Theme::of(cx).reduce_motion).then(|| {
            window.request_animation_frame();
            shimmer::phase(waited)
        });
        let highlight = palette.text_primary.opacity(shimmer::HIGHLIGHT_OPACITY);
        // The band is one for the whole box: its place comes from the box's
        // width and phase alone, and each shape only clips it, at its own
        // offset from the box's left, so the shimmer never crosses the plain
        // space between the shapes.
        let total = self.width.get();
        let band = move |offset: f32| {
            phase.filter(|_| total > 0.0).map(|phase| {
                let (left, width) = shimmer::sweep(phase, total);
                shimmer::band(left - offset, width, highlight)
            })
        };
        let shape = |width: gpui::Length, height: f32, offset: f32| {
            div()
                .relative()
                .overflow_hidden()
                .w(width)
                .h(px(height))
                .rounded(px(3.))
                .bg(tint)
                .children(band(offset))
        };
        match &self.shape {
            Shape::Block => Accessible::new(Role::Group).hidden().apply(
                root.debug_selector(|| "loading-block".into())
                    .rounded(px(6.))
                    .bg(tint)
                    .children(band(0.0)),
            ),
            Shape::Ghost => {
                // The outline of a detail: lines of text, and the facts at
                // the bottom as cells of a label over a value.
                let lines = [1.0, 0.92, 0.78, 0.86, 0.4];
                Accessible::announcement("Loading").apply(
                    root.debug_selector(|| "loading-ghost".into())
                        .flex()
                        .flex_col()
                        .child(
                            div().flex_1().flex().flex_col().gap(px(10.)).children(
                                lines.map(|share| shape(relative(share).into(), 12., 0.)),
                            ),
                        )
                        .child(div().flex().gap(px(CELL_GAP)).children((0..3).map(|cell| {
                            let offset = cell as f32 * (CELL_WIDTH + CELL_GAP);
                            div()
                                .flex_none()
                                .w(px(CELL_WIDTH))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(shape(px(LABEL_WIDTH).into(), 10., offset))
                                .child(shape(px(VALUE_WIDTH).into(), 12., offset))
                        }))),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, WindowAppearance, px};

    use super::*;

    const SLICE: Duration = Duration::from_millis(1);

    /// Draws a [`Loading`] until `arrived`, counting its own renders.
    struct Host {
        arrived: bool,
        ghost: bool,
        elapsed: Duration,
        after: Duration,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let wait = if self.ghost {
                Loading::ghost("wait")
            } else {
                Loading::block("wait")
            };
            theme::window_root(cx).child(
                div()
                    .debug_selector(|| "parent".into())
                    .w(px(360.))
                    .h(px(220.))
                    .when_some((!self.arrived).then_some(wait), |parent, wait| {
                        parent.child(wait.after(self.after).elapsed(self.elapsed))
                    }),
            )
        }
    }

    use gpui::prelude::FluentBuilder as _;

    fn open(
        cx: &mut TestAppContext,
        ghost: bool,
        elapsed: Duration,
    ) -> (Entity<Host>, Rc<Cell<usize>>, &mut VisualTestContext) {
        open_after(cx, ghost, elapsed, LOADING_AFTER)
    }

    fn open_after(
        cx: &mut TestAppContext,
        ghost: bool,
        elapsed: Duration,
        after: Duration,
    ) -> (Entity<Host>, Rc<Cell<usize>>, &mut VisualTestContext) {
        cx.update(|cx| theme::Theme::force(WindowAppearance::Light, cx));
        let renders = Rc::new(Cell::new(0));
        let counter = renders.clone();
        let (host, cx) = cx.add_window_view(move |_, _| Host {
            arrived: false,
            ghost,
            elapsed,
            after,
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
        for ghost in [false, true] {
            let (_, _, cx) = open(cx, ghost, Duration::ZERO);
            assert_eq!(tinted(cx), 0, "drawn at once");
            pass(cx, LOADING_AFTER - SLICE);
            assert_eq!(tinted(cx), 0, "drawn 1 ms before the debounce ended");
        }
    }

    #[gpui::test]
    fn the_state_is_drawn_once_the_debounce_has_passed(cx: &mut TestAppContext) {
        for ghost in [false, true] {
            let (_, _, cx) = open(cx, ghost, Duration::ZERO);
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
    fn a_custom_debounce_replaces_the_default_one(cx: &mut TestAppContext) {
        let longer = LOADING_AFTER * 4;
        let (_, _, cx) = open_after(cx, false, Duration::ZERO, longer);
        pass(cx, LOADING_AFTER);
        assert_eq!(tinted(cx), 0, "the default debounce applied");
        pass(cx, longer - LOADING_AFTER - SLICE);
        assert_eq!(tinted(cx), 0, "drawn 1 ms before the custom debounce ended");
        pass(cx, SLICE);
        assert!(tinted(cx) > 0, "nothing drawn after the custom debounce");

        let shorter = LOADING_AFTER / 3;
        let (_, _, cx) = open_after(cx, false, Duration::ZERO, shorter);
        pass(cx, shorter);
        assert!(tinted(cx) > 0, "the default debounce applied");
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

    /// A quad of the last frame in points: where it is laid out, the part
    /// of it the clip leaves visible, and whether it is a shimmer's (a
    /// gradient) or a shape's (a solid tint).
    struct Quad {
        bounds: gpui::Bounds<gpui::Pixels>,
        visible: gpui::Bounds<gpui::Pixels>,
        gradient: bool,
    }

    fn quads(cx: &mut VisualTestContext) -> Vec<Quad> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let points = |b: gpui::Bounds<gpui::ScaledPixels>| {
                gpui::Bounds::new(
                    gpui::point(px(b.origin.x.0 / scale), px(b.origin.y.0 / scale)),
                    gpui::size(px(b.size.width.0 / scale), px(b.size.height.0 / scale)),
                )
            };
            window
                .painted_quads()
                .iter()
                .map(|quad| {
                    let bounds = points(quad.bounds);
                    Quad {
                        bounds,
                        visible: bounds.intersect(&points(quad.content_mask.bounds)),
                        gradient: quad.background.as_solid().is_none(),
                    }
                })
                .collect()
        })
    }

    #[gpui::test]
    fn a_block_fills_its_parent(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, false, LOADING_AFTER);
        let parent = cx.debug_bounds("parent").expect("the parent is laid out");
        let block = cx
            .debug_bounds("loading-block")
            .expect("the block is laid out");
        assert_eq!(block, parent);
    }

    #[gpui::test]
    fn a_ghost_fills_its_parent_with_several_bars_and_no_tint_between_them(
        cx: &mut TestAppContext,
    ) {
        let (_, _, cx) = open(cx, true, LOADING_AFTER);
        let parent = cx.debug_bounds("parent").expect("the parent is laid out");
        let ghost = cx
            .debug_bounds("loading-ghost")
            .expect("the ghost is laid out");
        assert_eq!(ghost, parent);
        let bars: Vec<_> = quads(cx)
            .into_iter()
            .filter(|quad| !quad.gradient)
            .map(|quad| quad.bounds)
            .collect();
        assert!(bars.len() >= 6, "{} bars", bars.len());
        assert!(
            bars.iter()
                .all(|bar| bar.size.height < parent.size.height / 2.0),
            "a shape is as big as the ghost: {bars:?}"
        );
    }

    #[gpui::test]
    fn the_ghosts_facts_are_cells_of_a_label_bar_over_a_value_bar(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, true, LOADING_AFTER);
        let parent = cx.debug_bounds("parent").expect("the parent is laid out");
        let lower: Vec<_> = quads(cx)
            .into_iter()
            .filter(|quad| !quad.gradient && quad.bounds.origin.y > parent.center().y)
            .map(|quad| quad.bounds)
            .collect();
        let mut columns: Vec<i32> = lower
            .iter()
            .map(|bar| f32::from(bar.origin.x).round() as i32)
            .collect();
        columns.sort_unstable();
        columns.dedup();
        assert_eq!(columns.len(), 3, "three cells side by side: {lower:?}");
        for column in columns {
            let mut cell: Vec<_> = lower
                .iter()
                .filter(|bar| f32::from(bar.origin.x).round() as i32 == column)
                .collect();
            cell.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).expect("finite"));
            assert_eq!(cell.len(), 2, "a label bar over a value bar: {cell:?}");
            assert!(
                cell[0].size.width < cell[1].size.width,
                "the label bar is shorter than the value bar: {cell:?}"
            );
        }
    }

    #[gpui::test]
    fn the_ghosts_shimmer_stays_inside_its_bars(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, true, MID_SWEEP);
        let all = quads(cx);
        let bars: Vec<_> = all
            .iter()
            .filter(|q| !q.gradient)
            .map(|q| q.bounds)
            .collect();
        let bands: Vec<_> = all
            .iter()
            .filter(|q| q.gradient)
            .map(|q| q.visible)
            .filter(|visible| visible.size.width > px(0.))
            .collect();
        assert!(!bands.is_empty(), "no shimmer at mid sweep");
        for band in bands {
            assert!(
                bars.iter().any(|bar| {
                    let slack = px(0.01);
                    bar.origin.x <= band.origin.x + slack
                        && bar.origin.y <= band.origin.y + slack
                        && band.bottom_right().x <= bar.bottom_right().x + slack
                        && band.bottom_right().y <= bar.bottom_right().y + slack
                }),
                "{band:?} lies outside every bar of {bars:?}"
            );
        }
    }

    #[gpui::test]
    fn the_ghost_has_one_band_whose_position_is_the_same_in_every_bar(cx: &mut TestAppContext) {
        let (_, _, cx) = open(cx, true, MID_SWEEP);
        let mut edges: Vec<i32> = quads(cx)
            .into_iter()
            .filter(|quad| quad.gradient)
            .map(|quad| (f32::from(quad.bounds.origin.x) * 100.0).round() as i32)
            .collect();
        edges.sort_unstable();
        edges.dedup();
        // The band is two quads, one fading in and one fading out, whatever
        // the width of the bar that clips them.
        assert_eq!(edges.len(), 2, "the bands stand at {edges:?}");
    }

    /// 600 ms into the shimmer.
    const MID_SWEEP: Duration = Duration::from_millis(750);
}
