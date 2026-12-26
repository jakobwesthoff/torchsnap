// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When a window with snow is drawn again. The only place that knows a
//! frame rate; it knows nothing of the snow.

use std::time::{Duration, Instant};

use gpui::{App, Window};

/// Thirty frames a second are enough for falling snow.
const INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// A frame this much early is on time. Waiting for the display's next one
/// would make the pace uneven.
const EARLY: Duration = Duration::from_millis(4);

/// Draws `window` again about every `INTERVAL`, on the display's own
/// frames, until it closes. `refresh` draws without a notify, so what
/// observes the window's view does not run along.
pub fn keep_drawing(window: &Window, cx: &App) {
    draw_at(cx.background_executor().now() + INTERVAL, window);
}

fn draw_at(due: Instant, window: &Window) {
    window.on_next_frame(move |window, cx| {
        let now = cx.background_executor().now();
        let next = if now + EARLY >= due {
            window.refresh();
            // After a pause the pace starts from here and catches up nothing.
            (due + INTERVAL).max(now)
        } else {
            due
        };
        draw_at(next, window);
    });
}

#[cfg(test)]
#[path = "pace_tests.rs"]
mod tests;
