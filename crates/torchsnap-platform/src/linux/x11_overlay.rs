// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a dialog on X11, which the app places itself: unlike
//! Mutter, xfwm4 and KWin on X11 leave a dialog where the client puts it,
//! and an X client may move its window. The frame the app computes (the
//! rule of ADR 0011) is applied through `ConfigureWindow`; GPUI sizes the
//! window, as it does for [`super::overlay::DialogOverlay`].
//!
//! GPUI names the whole X screen, which spans every monitor, as the
//! window's display. The work area is therefore the monitor under the
//! pointer, cut down by `_NET_WORKAREA` (the panels' struts).
//!
//! The overlay works in logical pixels like the app, with the y axis
//! mirrored at 0 so that `y` grows upwards as it does for the frames of
//! macOS: [`to_overlay_coordinates`] and [`window_origin`] convert.

use std::cell::Cell;
use std::time::{Duration, Instant};

use raw_window_handle::RawWindowHandle as RawHandle;
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

use super::session::{DisplayServer, LinuxSession};
use crate::{
    OverlayCreation, OverlayWindow, Placed, PlatformError, PlatformResult, RawWindowHandle, Rect,
};

pub struct X11Overlay {
    /// Device pixels per logical pixel, as measured by the last
    /// [`OverlayWindow::work_area`]. The app asks for the work area before
    /// it places the window.
    scale: Cell<f64>,
}

/// How long after a focus loss hid the launcher a toggle still counts as the
/// key press of the desktop shortcut. On XFCE the shortcut's key press takes
/// the focus from the open launcher before the toggle arrives: 7 to 52 ms,
/// median 30 ms, over 20 presses in the test VM (2026-12-12); 300 ms leaves
/// room for slower machines. Its cost: the shortcut pressed within it after
/// the user clicked elsewhere leaves the launcher hidden. Other X11 desktops
/// are untested. On GNOME and KDE Plasma on Wayland the shortcut took no
/// focus, so [`super::overlay::DialogOverlay`] has no grace.
const FOCUS_LOSS_TOGGLE_GRACE: Duration = Duration::from_millis(300);

/// What [`read_screen_geometry`] reads from the X server, in device pixels
/// with y growing downwards.
struct ScreenGeometry {
    width_in_pixels: u16,
    /// The monitors, the primary one first.
    monitors: Vec<Rect>,
    pointer: (f64, f64),
    /// `_NET_WORKAREA` of the current desktop.
    desktop: Option<Rect>,
}

impl X11Overlay {
    /// The overlay of an X11 session.
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        (session.display == DisplayServer::X11).then(|| Self {
            scale: Cell::new(1.0),
        })
    }
}

impl OverlayWindow for X11Overlay {
    fn creation(&self) -> OverlayCreation {
        OverlayCreation::Dialog
    }

    /// The monitor under the pointer without the panels' strips. `display`
    /// only gives the scale; the monitors come from the X server.
    fn work_area(&self, display: Option<Rect>) -> Option<Rect> {
        let screen = read_screen_geometry()
            .inspect_err(
                |error| log::warn!(reason:% = error; "Could not read the X11 monitors: {error}"),
            )
            .ok()?;
        let area = work_area_under_pointer(&screen.monitors, screen.pointer, screen.desktop)?;
        let scale = scale_of(screen.width_in_pixels, display);
        self.scale.set(scale);
        Some(to_overlay_coordinates(area, scale))
    }

    /// GPUI has already made the window borderless and transparent.
    fn prepare(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Ok(())
    }

    /// Moves the window to the frame's top left corner and leaves the size
    /// to the app. Returns once the window manager has applied the move,
    /// since the app resizes the window right after. In the test VM,
    /// returning at once left the window at its old position in about
    /// half of the runs on xfwm4 without a compositor.
    fn place(&self, window: RawWindowHandle, frame: Rect) -> PlatformResult<Placed> {
        let RawHandle::Xcb(handle) = window else {
            return Err(PlatformError::failed(
                "OverlayWindow::place",
                "the window is not an X11 window",
            ));
        };
        let (x, y) = window_origin(frame, self.scale.get());
        let (connection, screen_index) = x11rb::connect(None)
            .map_err(|error| PlatformError::failed("OverlayWindow::place", error))?;
        connection
            .configure_window(
                handle.window.get(),
                &xproto::ConfigureWindowAux::new().x(x).y(y),
            )
            .map_err(|error| PlatformError::failed("OverlayWindow::place", error))?;
        connection
            .flush()
            .map_err(|error| PlatformError::failed("OverlayWindow::place", error))?;
        wait_until_at(
            &connection,
            connection.setup().roots[screen_index].root,
            handle.window.get(),
            (x, y),
        )
        .map_err(|error| PlatformError::failed("OverlayWindow::place", error))?;
        Ok(Placed::ResizeTo {
            width: frame.width,
            height: frame.height,
        })
    }

    /// GPUI opened the window shown and focused.
    fn show(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Ok(())
    }

    fn focus_loss_toggle_grace(&self) -> Duration {
        FOCUS_LOSS_TOGGLE_GRACE
    }
}

/// How long [`wait_until_at`] waits for the window manager. A window
/// manager that clamps the position never reaches it, so the wait ends.
const MOVE_TIMEOUT: Duration = Duration::from_millis(100);

/// Waits until the window's top left corner is at `origin` on the screen,
/// or until [`MOVE_TIMEOUT`] passed. The wait asks the server in a loop
/// without sleeping, as `place` runs on the main thread.
fn wait_until_at(
    connection: &RustConnection,
    root: xproto::Window,
    window: xproto::Window,
    origin: (i32, i32),
) -> Result<(), x11rb::errors::ReplyError> {
    let deadline = Instant::now() + MOVE_TIMEOUT;
    loop {
        let corner = connection
            .translate_coordinates(window, root, 0, 0)?
            .reply()?;
        if (i32::from(corner.dst_x), i32::from(corner.dst_y)) == origin
            || Instant::now() >= deadline
        {
            return Ok(());
        }
    }
}

// =========================================================
// Reading the screen
// =========================================================

fn read_screen_geometry() -> Result<ScreenGeometry, Box<dyn std::error::Error>> {
    let (connection, screen_index) = x11rb::connect(None)?;
    let screen = &connection.setup().roots[screen_index];
    let root = screen.root;

    let pointer = connection.query_pointer(root)?.reply()?;
    let monitors = connection
        .randr_get_monitors(root, true)?
        .reply()?
        .monitors
        .iter()
        // The primary monitor first, so it is the one taken when the
        // pointer is on none.
        .map(|monitor| (monitor.primary, rect_of(monitor)))
        .fold(Vec::new(), |mut monitors, (primary, rect)| {
            if primary {
                monitors.insert(0, rect);
            } else {
                monitors.push(rect);
            }
            monitors
        });

    Ok(ScreenGeometry {
        width_in_pixels: screen.width_in_pixels,
        monitors,
        pointer: (f64::from(pointer.root_x), f64::from(pointer.root_y)),
        desktop: read_desktop_work_area(&connection, root)?,
    })
}

fn rect_of(monitor: &x11rb::protocol::randr::MonitorInfo) -> Rect {
    Rect::new(
        f64::from(monitor.x),
        f64::from(monitor.y),
        f64::from(monitor.width),
        f64::from(monitor.height),
    )
}

/// `_NET_WORKAREA` holds one rectangle per desktop; the current desktop's
/// is the one that counts. Window managers without the property give
/// `None`.
fn read_desktop_work_area(
    connection: &RustConnection,
    root: xproto::Window,
) -> Result<Option<Rect>, Box<dyn std::error::Error>> {
    let cardinals = |name: &[u8]| -> Result<Vec<u32>, Box<dyn std::error::Error>> {
        let atom = connection.intern_atom(true, name)?.reply()?.atom;
        if atom == x11rb::NONE {
            return Ok(Vec::new());
        }
        let reply = connection
            .get_property(false, root, atom, xproto::AtomEnum::CARDINAL, 0, 4096)?
            .reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    };
    let current_desktop = cardinals(b"_NET_CURRENT_DESKTOP")?
        .first()
        .copied()
        .unwrap_or(0) as usize;
    let work_areas = cardinals(b"_NET_WORKAREA")?;
    let (areas, _) = work_areas.as_chunks::<4>();
    Ok(areas
        .get(current_desktop)
        .or_else(|| areas.first())
        .map(|&[x, y, width, height]| {
            Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(width),
                f64::from(height),
            )
        }))
}

// =========================================================
// Geometry
// =========================================================

/// The monitor that holds the pointer, or the first one, cut down to the
/// desktop's work area where the two overlap. All values are device
/// pixels with y growing downwards.
fn work_area_under_pointer(
    monitors: &[Rect],
    pointer: (f64, f64),
    desktop: Option<Rect>,
) -> Option<Rect> {
    let monitor = monitors
        .iter()
        .find(|monitor| monitor.contains(pointer.0, pointer.1))
        .or_else(|| monitors.first())
        .copied()?;
    Some(
        desktop
            .and_then(|desktop| intersection(monitor, desktop))
            .unwrap_or(monitor),
    )
}

fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > left && bottom > top).then(|| Rect::new(left, top, right - left, bottom - top))
}

/// Device pixels per logical pixel: GPUI's display is the X screen in
/// logical pixels, so the ratio of the screen's pixels to it is the scale.
fn scale_of(screen_width_in_pixels: u16, display: Option<Rect>) -> f64 {
    match display {
        Some(display) if display.width > 0.0 => f64::from(screen_width_in_pixels) / display.width,
        _ => 1.0,
    }
}

/// A rectangle of device pixels with y growing downwards as the logical
/// rectangle the app works with, with y growing upwards from the mirror
/// at 0.
fn to_overlay_coordinates(area: Rect, scale: f64) -> Rect {
    Rect::new(
        area.x / scale,
        -(area.y + area.height) / scale,
        area.width / scale,
        area.height / scale,
    )
}

/// The position of the frame's top left corner in device pixels, the
/// inverse of [`to_overlay_coordinates`].
fn window_origin(frame: Rect, scale: f64) -> (i32, i32) {
    (
        (frame.x * scale).round() as i32,
        (-(frame.y + frame.height) * scale).round() as i32,
    )
}

#[cfg(test)]
#[path = "x11_overlay_tests.rs"]
mod tests;
