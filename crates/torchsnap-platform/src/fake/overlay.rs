// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use crate::{
    OverlayCreation, OverlayWindow, Placed, PlatformResult, RawWindowHandle, Rect, Screens,
};

use super::Fake;

// The fake is the overlay `FakeState::overlay_creation` names: a pop-up
// that the platform places on the cursor's screen, as on macOS, or a
// dialog whose size the app sets, as on GNOME. The handle only identifies
// the window to the system; the fake leaves it out of the log.
impl OverlayWindow for Fake {
    fn creation(&self) -> OverlayCreation {
        self.state().overlay_creation.clone()
    }
    fn work_area(&self, display: Option<Rect>) -> Option<Rect> {
        let (creation, dialog_work_area) = {
            let state = self.state();
            (state.overlay_creation.clone(), state.dialog_work_area)
        };
        match creation {
            OverlayCreation::Popup => self
                .cursor_display_or_primary()
                .map(|screen| screen.work_area),
            OverlayCreation::Dialog => dialog_work_area.or(display),
        }
    }
    fn prepare(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("OverlayWindow::prepare", "")
    }
    fn place(&self, _window: RawWindowHandle, frame: Rect) -> PlatformResult<Placed> {
        self.record("OverlayWindow::place", format!("{frame:?}"))?;
        Ok(match OverlayWindow::creation(self) {
            OverlayCreation::Popup => Placed::Done,
            OverlayCreation::Dialog => Placed::ResizeTo {
                width: frame.width,
                height: frame.height,
            },
        })
    }
    fn show(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("OverlayWindow::show", "")
    }
    fn focus_loss_toggle_grace(&self) -> Duration {
        self.state().focus_loss_toggle_grace
    }
    fn handle_of(
        &self,
        window: &dyn raw_window_handle::HasWindowHandle,
    ) -> Option<RawWindowHandle> {
        super::window::stand_in_handle(window)
    }
}
