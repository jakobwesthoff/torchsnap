// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame of the auxiliary windows (ADR 155): the options that give a
//! window the transparent title bar on macOS and ask a Linux desktop to
//! let the app draw the frame, and the window chrome that draws it.

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point, px, size,
};
use torchsnap_ui::layout::window_chrome::WindowChrome;

use crate::shell::registry;
use crate::shell::spec::WindowId;

/// The options of an auxiliary window: titled as `id` titles it, opened
/// centred at `window_size` (width, height in points) and no smaller than
/// `minimum_size`. On macOS the content runs under a transparent title
/// bar with the traffic lights at `traffic_lights`, or where AppKit puts
/// them; a Linux desktop is asked to leave the frame to the app.
pub fn auxiliary_options(
    id: WindowId,
    window_size: (f32, f32),
    minimum_size: (f32, f32),
    traffic_lights: Option<(f32, f32)>,
    cx: &App,
) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(id.title().into()),
            appears_transparent: true,
            traffic_light_position: traffic_lights.map(|(x, y)| point(px(x), px(y))),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(window_size.0), px(window_size.1)),
            cx,
        ))),
        window_min_size: Some(size(px(minimum_size.0), px(minimum_size.1))),
        window_decorations: Some(WindowDecorations::Client),
        ..WindowOptions::default()
    }
}

/// The chrome of the window `id`, whose drawn close button closes it as
/// Escape or the system's close do, through the registry. The close runs
/// after the click: the registry removes the window, which it cannot do
/// while the window handles the click.
pub fn window_chrome(id: WindowId) -> WindowChrome {
    WindowChrome::new().on_close(move |_, cx| {
        cx.defer(move |cx| {
            registry::close(id, cx);
        });
    })
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod tests;
