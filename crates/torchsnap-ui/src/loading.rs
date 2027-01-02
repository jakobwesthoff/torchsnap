// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The loading wait every placeholder of the host keeps: a placeholder
//! shows only once the wait has lasted [`LOADING_DELAY`], so an answer that
//! comes quickly never flashes it.
//!
//! The wait starts when its element is first drawn and ends when its owner
//! stops drawing it, because GPUI drops state that a frame did not touch.
//! A new wait of the same id starts a new count.

use std::time::Duration;

use gpui::{App, Task};

use crate::released::ignore_released;

/// How long a wait must last before the loading state shows.
pub const LOADING_DELAY: Duration = Duration::from_millis(150);

/// How strongly a skeleton's shapes show against the surface.
pub const SKELETON_OPACITY: f32 = 0.15;

// =========================================================
// The wait
// =========================================================

/// The loading wait of one element: when it began, and the timer that
/// redraws the element once it is over. Every loading state of the host
/// counts its wait through this, so all of them show after the same
/// [`LOADING_DELAY`]. It reads the executor's clock, which a test advances.
#[derive(Default)]
pub(crate) struct Debounce {
    /// When the wait began, set by the first frame that draws it.
    since: Option<std::time::Instant>,
    /// Redraws the element when the wait ends. Dropped with the state.
    timer: Option<Task<()>>,
}

impl Debounce {
    /// Whether the wait has lasted [`LOADING_DELAY`] at `now`. Until then
    /// `redraw_in` is asked once for a task that redraws the element when
    /// the rest of the wait is over.
    fn waited(
        &mut self,
        now: std::time::Instant,
        redraw_in: impl FnOnce(Duration) -> Task<()>,
    ) -> bool {
        let since = *self.since.get_or_insert(now);
        let waited = now.saturating_duration_since(since);
        if waited < LOADING_DELAY {
            if self.timer.is_none() {
                self.timer = Some(redraw_in(LOADING_DELAY - waited));
            }
            return false;
        }
        self.timer = None;
        true
    }

    /// Whether the loading wait of the element whose state this is has
    /// passed, for a renderer that holds the state in keyed state.
    pub(crate) fn passed(state: &gpui::Entity<Debounce>, cx: &mut App) -> bool {
        let now = cx.background_executor().now();
        state.update(cx, |debounce, cx| {
            debounce.waited(now, |rest| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(rest).await;
                    ignore_released(this.update(cx, |_, cx| cx.notify()));
                })
            })
        })
    }
}

#[cfg(test)]
#[path = "loading_tests.rs"]
mod tests;
