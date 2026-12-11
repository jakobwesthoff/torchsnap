// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a dialog without a parent, which the compositor places
//! itself: GNOME's Mutter centres such a dialog on the monitor and gives
//! a newly mapped window the keyboard focus (tried with one monitor). A
//! Wayland window cannot place itself, and the core protocol tells it no
//! work area, so the app only sizes the window, through GPUI.
//!
//! The way of this service is a split (`docs/development.md`, "Linux
//! desktops"): each mechanism of showing the launcher is its own
//! implementation, chosen by [`super::build`].

use super::session::{DisplayServer, LinuxSession};
use crate::{OverlayCreation, OverlayWindow, Placed, PlatformResult, RawWindowHandle, Rect};

/// The height GNOME's top bar takes from the top of a display, in
/// logical pixels. The launcher fits its card below it. Measured with
/// GNOME Shell 51 on Fedora 45 at scale 1, 1.5 and 2 (2026-12-11).
const TOP_BAR_HEIGHT: f64 = 32.0;

pub struct DialogOverlay;

impl DialogOverlay {
    /// A dialog for a session with a display server. The kind is tried on
    /// GNOME on Wayland; on X11 it is untried.
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        match session.display {
            DisplayServer::Wayland | DisplayServer::X11 => Some(Self),
            DisplayServer::None => None,
        }
    }
}

impl OverlayWindow for DialogOverlay {
    fn creation(&self) -> OverlayCreation {
        OverlayCreation::Dialog
    }

    /// The display without the strip of the top bar. Unknown without a
    /// display.
    fn work_area(&self, display: Option<Rect>) -> Option<Rect> {
        let display = display?;
        Some(Rect::new(
            display.x,
            display.y + TOP_BAR_HEIGHT,
            display.width,
            (display.height - TOP_BAR_HEIGHT).max(0.0),
        ))
    }

    /// GPUI has already made the window borderless and transparent.
    fn prepare(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Ok(())
    }

    /// The compositor keeps the position, so only the size is taken.
    fn place(&self, _window: RawWindowHandle, frame: Rect) -> PlatformResult<Placed> {
        Ok(Placed::ResizeTo {
            width: frame.width,
            height: frame.height,
        })
    }

    /// GPUI opened the window shown and focused.
    fn show(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
