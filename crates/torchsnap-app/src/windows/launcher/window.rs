// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a window of the registry: a panel that becomes key
//! without activating the app (ADR 0072).

use std::time::Duration;

use gpui::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, px, size,
};
use torchsnap_platform::Rect;

use super::{
    CARD_TOP_OFFSET, Launcher, WINDOW_WIDTH, mascot_lifecycle, placement, session,
    unplaced_window_height,
};
use crate::shell::spec::{FadeSpec, OpenRequest, Presentation, WindowId, WindowSpec};

/// How long the launcher takes to fade in when it opens.
pub(super) const FADE_IN_DURATION: Duration = Duration::from_millis(80);
/// How long it takes to fade out before it closes.
pub(super) const FADE_OUT_DURATION: Duration = Duration::from_millis(100);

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
            // transparent; `prepare_panel` hides the buttons. The
            // registry shows the window once it is placed.
            titlebar: None,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            focus: false,
            show: false,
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
        crate::platform::sync_reduce_motion(cx);
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut launcher = Launcher::new(window, cx);
        // The mascot is drawn for the moment the window opens, at the scale
        // of the screen it opens on.
        launcher.mascot = mascot_lifecycle::pick(mascot_lifecycle::launch_scale(), cx);
        if let Some(query) = session::take_pending_query(cx) {
            launcher.set_query(&query, window, cx);
        }
        launcher.prepare_show(window, cx);
        launcher
    }

    /// An open launcher that is asked for again stays as it is.
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    /// A launcher that was fading out is shown again with what a freshly
    /// built one would show. A query kept for the next show stays on screen
    /// with its results; a dismissed launcher, whose query is gone, empties.
    /// The mascot stays unless the settings changed while the window faded.
    fn revive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The panel is placed on the screen under the cursor next, which
        // is not necessarily the one the window faded out on.
        self.apply_mascot_settings(mascot_lifecycle::launch_scale(), window, cx);
        let closed_view = self.forget_closed_view();
        match session::take_pending_query(cx) {
            Some(query) => {
                if query != self.query {
                    self.set_query(&query, window, cx);
                } else if closed_view {
                    // The field still holds the query, so routing it again
                    // opens the view the hide closed as typing it would.
                    self.query_changed(query, window, cx);
                }
                self.footer_line = None;
                cx.notify();
            }
            None => self.reset(window, cx),
        }
        self.prepare_show(window, cx);
    }

    /// The control channel's launcher snapshot as JSON. Without the
    /// window it cannot tell whether the input has focus, so it reports
    /// none.
    fn snapshot(&self, cx: &App) -> serde_json::Value {
        serde_json::to_value(self.snapshot_with(session::is_visible(cx), false, cx))
            .expect("a launcher snapshot serializes")
    }

    fn snapshot_in_window(&self, window: &Window, cx: &App) -> serde_json::Value {
        serde_json::to_value(self.snapshot(session::is_visible(cx), window, cx))
            .expect("a launcher snapshot serializes")
    }
}
