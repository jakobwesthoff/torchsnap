// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a window of the registry: a panel that becomes key
//! without activating the app (ADR 2).

use std::time::Duration;

use gpui::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowOptions, point, px, size,
};
use torchsnap_platform::Rect;

use super::mascot_lifecycle::PreparedMascot;
use super::snow::{Stand, StandingFigure};
use super::{
    CARD_TOP_OFFSET, CARD_WIDTH, Launcher, WINDOW_WIDTH, lifecycle, mascot_lifecycle, placement,
    snow, unplaced_window_height,
};
use crate::mascot::figure;
use crate::shell::spec::{FadeSpec, OpenRequest, Presentation, WindowId, WindowSpec};

/// How long the launcher takes to fade in when it opens.
pub(super) const FADE_IN_DURATION: Duration = Duration::from_millis(80);
/// How long it takes to fade out before it closes.
pub(super) const FADE_OUT_DURATION: Duration = Duration::from_millis(100);

/// The mascot as the snow needs it: its picture and where it stands.
pub(super) fn standing(mascot: &PreparedMascot) -> StandingFigure {
    let placement = figure::place(mascot.mode, mascot.info.as_ref(), CARD_WIDTH);
    StandingFigure {
        image: mascot.image.clone(),
        stand: Stand {
            left: placement.left,
            top: placement.top,
            size: placement.size,
            ground: mascot.mode.feet_y(),
        },
    }
}

impl WindowSpec for Launcher {
    const ID: WindowId = WindowId::Launcher;
    const PRESENTATION: Presentation = Presentation::Panel;
    const FADE: Option<FadeSpec> = Some(FadeSpec {
        fade_in: FADE_IN_DURATION,
        fade_out: FADE_OUT_DURATION,
    });
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Launcher).then_some(())
    }

    fn options((): &Self::Params, _: &App) -> WindowOptions {
        let bounds = Bounds::new(
            point(px(0.), px(0.)),
            size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        );
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // No titlebar: GPUI hides the title and makes the bar
            // transparent; on macOS the overlay's `prepare` hides the
            // buttons. The kind, focus and show come from the overlay
            // (`shell::overlay::window_options`).
            titlebar: None,
            // On X11 without a compositor the area around the card draws
            // black (ADR 158).
            window_background: WindowBackgroundAppearance::Transparent,
            // Without this GPUI asks the window manager for server-side
            // decorations, and xfwm4 and KWin draw a title bar and border
            // around the launcher. macOS has no such frame to ask for.
            window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            // The panel is key but not an active window of an active app,
            // and GPUI would draw such a window at about 30 frames per
            // second, too few for an 80 ms fade.
            inactive_frame_interval: None,
            ..Default::default()
        }
    }

    fn place(&mut self, work_area: Rect) -> Option<Rect> {
        self.fit_to_work_height(work_area.height);
        Some(placement::launcher_frame(
            work_area,
            f64::from(WINDOW_WIDTH),
            f64::from(self.window_height()),
            f64::from(CARD_TOP_OFFSET),
            f64::from(self.frame_card_height()),
        ))
    }

    /// The system's Reduce motion setting is read before the window is
    /// built, as the fade of this show depends on it.
    fn before_open(cx: &mut App) {
        crate::app::platform::sync_reduce_motion(cx);
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut launcher = Launcher::new(window, cx);
        // The mascot is drawn for the moment the window opens, at the scale
        // of the screen it opens on.
        let scale = mascot_lifecycle::launch_scale();
        launcher.mascot = mascot_lifecycle::pick(scale, cx);
        let figure = launcher.mascot.as_ref().map(standing);
        launcher.snow = snow::begin(figure, scale as f32, window, cx);
        if let Some(query) = lifecycle::take_pending_query(cx) {
            launcher.set_query(&query, window, cx);
        }
        launcher.prepare_show(window, cx);
        launcher
    }

    /// An open launcher that is asked for again stays as it is.
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    /// Full snow slides off first.
    fn before_fade_out(&mut self, cx: &mut Context<Self>) -> Duration {
        self.snow
            .as_mut()
            .map_or(Duration::ZERO, |snow| snow.leave(cx))
    }

    /// The view's session ends when the window goes, not when the launcher
    /// hides: the fading window keeps drawing the view it showed. A show
    /// inside the fade-out reaches this before the new window is built, so
    /// the host has closed the session when the new window opens its view.
    fn before_remove(&mut self, cx: &mut Context<Self>) {
        self.close_view(cx);
    }

    /// The control channel's launcher snapshot as JSON. Without the
    /// window it cannot tell whether the input has focus, so it reports
    /// none.
    fn snapshot(&self, cx: &App) -> serde_json::Value {
        serde_json::to_value(self.snapshot_with(lifecycle::is_visible(cx), false, cx))
            .expect("a launcher snapshot serializes")
    }

    fn snapshot_in_window(&self, window: &Window, cx: &App) -> serde_json::Value {
        serde_json::to_value(self.snapshot(lifecycle::is_visible(cx), window, cx))
            .expect("a launcher snapshot serializes")
    }
}
