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

use crate::flex::h_flex;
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

// =========================================================
// The wait
// =========================================================

/// The loading wait of one element: when it began, and the timer that
/// redraws the element once it is over. Every loading state of the host
/// counts its wait through this, so all of them show after the same
/// [`LOADING_AFTER`]. It reads the executor's clock, which a test advances.
#[derive(Default)]
pub(crate) struct Debounce {
    /// When the wait began, set by the first frame that draws it.
    since: Option<std::time::Instant>,
    /// Redraws the element when the wait ends. Dropped with the state.
    timer: Option<Task<()>>,
}

impl Debounce {
    /// How long the wait has lasted, `elapsed` counted in, once it reached
    /// `after`. Before that it is `None`, and `redraw_in` is asked once for
    /// a task that redraws the element when the rest of the wait is over.
    pub(crate) fn waited(
        &mut self,
        now: std::time::Instant,
        after: Duration,
        elapsed: Duration,
        redraw_in: impl FnOnce(Duration) -> Task<()>,
    ) -> Option<Duration> {
        let since = *self.since.get_or_insert(now);
        let waited = now.saturating_duration_since(since) + elapsed;
        if waited < after {
            if self.timer.is_none() {
                self.timer = Some(redraw_in(after - waited));
            }
            return None;
        }
        self.timer = None;
        Some(waited)
    }

    /// Whether the loading wait of the element whose state this is has
    /// passed, for a renderer that holds the state in keyed state.
    pub(crate) fn passed(state: &gpui::Entity<Debounce>, cx: &mut App) -> bool {
        let now = cx.background_executor().now();
        state.update(cx, |debounce, cx| {
            debounce
                .waited(now, LOADING_AFTER, Duration::ZERO, |rest| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(rest).await;
                        ignore_released(this.update(cx, |_, cx| cx.notify()));
                    })
                })
                .is_some()
        })
    }
}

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
    debounce: Debounce,
    /// The width the last frame laid the box out at, which the shimmer's
    /// band is placed by.
    width: Rc<Cell<f32>>,
}

impl Wait {
    fn new() -> Self {
        Self {
            shape: Shape::Block,
            after: LOADING_AFTER,
            elapsed: Duration::ZERO,
            debounce: Debounce::default(),
            width: Rc::default(),
        }
    }
}

impl Render for Wait {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let waited = self.debounce.waited(now, self.after, self.elapsed, |rest| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(rest).await;
                ignore_released(this.update(cx, |_, cx| cx.notify()));
            })
        });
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
        let Some(waited) = waited else {
            return Accessible::new(Role::Group).hidden().apply(root);
        };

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
                        .child(h_flex().gap(px(CELL_GAP)).children((0..3).map(|cell| {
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
mod tests;
