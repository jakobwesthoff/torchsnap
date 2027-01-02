// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one translation between the platform's launcher window
//! (`OverlayWindow`) and GPUI. The platform chooses how the window opens
//! and what it does after; this module only carries those values into
//! GPUI's types and back.

use gpui::{App, Window, WindowDecorations, WindowKind, WindowOptions, px, size};
use torchsnap_platform::{OverlayCreation, Placed, Rect};

/// The launcher's own options with what the overlay's opening needs.
pub fn window_options(mut options: WindowOptions, creation: &OverlayCreation) -> WindowOptions {
    match creation {
        OverlayCreation::Popup => {
            options.kind = WindowKind::PopUp;
            options.focus = false;
            options.show = false;
        }
        OverlayCreation::Dialog => {
            options.kind = WindowKind::Dialog;
            // Without this GPUI asks the window manager for server-side
            // decorations, and xfwm4 and KWin draw a title bar and border
            // around the launcher.
            options.window_decorations = Some(WindowDecorations::Client);
            options.focus = true;
            options.show = true;
        }
    }
    options
}

/// Applies what the overlay left to GPUI.
pub fn apply(placed: Placed, window: &mut Window) {
    if let Placed::ResizeTo { width, height } = placed {
        window.resize(size(px(width as f32), px(height as f32)));
    }
}

/// The bounds of the display the window is on, in GPUI's coordinates.
/// Before the compositor names the window's display, the tallest display
/// GPUI knows: the launcher only shrinks to fit once the real one is known.
pub fn display_bounds(window: &Window, cx: &App) -> Option<Rect> {
    let display = window.display(cx).or_else(|| {
        cx.displays().into_iter().max_by(|a, b| {
            f32::from(a.bounds().size.height).total_cmp(&f32::from(b.bounds().size.height))
        })
    })?;
    let bounds = display.bounds();
    Some(Rect::new(
        f64::from(bounds.origin.x),
        f64::from(bounds.origin.y),
        f64::from(bounds.size.width),
        f64::from(bounds.size.height),
    ))
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
