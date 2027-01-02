// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `WindowChrome` layout component: the frame and title bar of an
//! auxiliary window, one on every platform (ADR 155).
//!
//! GPUI tells per window whether the system or the app draws its frame
//! ([`Chrome::of`]). Where the system does, as on macOS, the chrome draws
//! the title strip and the native window buttons sit in it. Where the app
//! does, the chrome also draws the window buttons, the resize border, the
//! rounded corners and the shadow, and the bar moves the window.

mod client_frame;
mod title_bar;
mod window_buttons;

use std::rc::Rc;

use gpui::{
    AnyElement, App, Corners, Decorations, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, SharedString, Styled, Tiling, Window, WindowButton, WindowButtonLayout,
    WindowControls, div, px,
};

use crate::controls::interaction::Handler;
use crate::flex::v_flex;

#[derive(IntoElement)]
pub struct WindowChrome {
    title: Option<SharedString>,
    closable: bool,
    on_close: Option<Handler>,
    chrome: Option<Chrome>,
    content: Vec<AnyElement>,
}

/// Who draws a window's frame, and what the app needs to draw it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Chrome {
    /// The system draws the frame and the window buttons: on macOS, and on
    /// a Linux desktop that decorates the window itself.
    System,
    /// The app draws the frame and the window buttons.
    Client {
        /// The edges the window is tiled or maximized against, which get
        /// no resize border, corner or shadow.
        tiling: Tiling,
        /// Which buttons the desktop puts on which side of the bar.
        layout: WindowButtonLayout,
        /// The window operations the desktop offers.
        controls: WindowControls,
        /// Whether the maximize button restores the window.
        maximized: bool,
    },
}

/// The buttons of a desktop that names no layout: all three on the right.
const FALLBACK_LAYOUT: WindowButtonLayout = WindowButtonLayout {
    left: [None; 3],
    right: [
        Some(WindowButton::Minimize),
        Some(WindowButton::Maximize),
        Some(WindowButton::Close),
    ],
};

impl Chrome {
    /// The frame of `window` as GPUI negotiated it with the system. It can
    /// change while the window is open, when the compositor answers late
    /// or the window is tiled.
    pub fn of(window: &Window, cx: &App) -> Self {
        match window.window_decorations() {
            Decorations::Server => Self::System,
            Decorations::Client { tiling } => Self::Client {
                tiling,
                layout: cx.button_layout().unwrap_or(FALLBACK_LAYOUT),
                controls: window.window_controls(),
                maximized: window.is_maximized(),
            },
        }
    }

    /// The radius of each corner of the frame the app draws. A corner is
    /// round only when neither of its edges is tiled. GPUI clips nothing to
    /// a rounded shape, so content that paints its own background into a
    /// corner of the window takes these radii as well.
    pub fn corner_radii(&self) -> Corners<Pixels> {
        let Self::Client { tiling, .. } = self else {
            return Corners::default();
        };
        let round = |first: bool, second: bool| {
            if first || second {
                px(0.)
            } else {
                px(WindowChrome::CORNER_RADIUS)
            }
        };
        Corners {
            top_left: round(tiling.top, tiling.left),
            top_right: round(tiling.top, tiling.right),
            bottom_right: round(tiling.bottom, tiling.right),
            bottom_left: round(tiling.bottom, tiling.left),
        }
    }
}

impl WindowChrome {
    /// The height of the title bar, which is also where the macOS traffic
    /// lights sit. It is the height of a standard macOS title bar, measured
    /// from a real window: the bar runs from the window's top edge to the
    /// hairline below it.
    pub const TITLE_HEIGHT: f32 = 32.0;

    /// The corner radius of a macOS window in points, measured from a
    /// screenshot: the arc of the top corners fits a radius of 34 pixels at
    /// the test platform's scale of 2. The frame the app draws takes it too.
    pub const CORNER_RADIUS: f32 = 17.0;

    pub fn new() -> Self {
        Self {
            title: None,
            closable: true,
            on_close: None,
            chrome: None,
            content: Vec::new(),
        }
    }

    /// A centred title in a strip above the content. Without one the bar
    /// floats over the content, as in the settings window, whose page and
    /// sidebar keep its strip free.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Whether the drawn bar offers a close button. A window that may not
    /// close yet, such as an unfinished welcome, draws none.
    #[must_use]
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// What the drawn close button does. Without it the bar draws no close
    /// button.
    #[must_use]
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Draws the frame `chrome` describes instead of asking the window, for
    /// a picture of another platform's frame.
    #[must_use]
    pub fn chrome(mut self, chrome: Chrome) -> Self {
        self.chrome = Some(chrome);
        self
    }
}

impl Default for WindowChrome {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for WindowChrome {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for WindowChrome {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        redraw_on_frame_changes(window, cx);
        let chrome = self.chrome.unwrap_or_else(|| Chrome::of(window, cx));
        let titled = self.title.is_some();
        let on_close = self.on_close.filter(|_| self.closable);
        let bar = title_bar::title_bar(self.title, chrome, on_close, window, cx);
        let content = div()
            .debug_selector(|| "window-chrome-content".into())
            .relative()
            .flex_1()
            .min_h_0()
            .children(self.content);

        // A titled bar sits above the content; an untitled one floats over
        // it, so it comes after the content to paint on top.
        let column = if titled {
            v_flex().size_full().children(bar).child(content)
        } else {
            v_flex().relative().size_full().child(content).children(bar)
        };
        client_frame::client_frame(chrome, column, window, cx)
    }
}

/// GPUI tells a window that its decorations or the desktop's button layout
/// changed, but does not draw it again. The decorations arrive as an
/// appearance change.
fn redraw_on_frame_changes(window: &mut Window, cx: &mut App) {
    window.use_keyed_state("window-chrome-redraw", cx, |window, _| {
        [
            window.observe_window_appearance(|window, _| window.refresh()),
            window.observe_button_layout_changed(|window, _| window.refresh()),
        ]
    });
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
