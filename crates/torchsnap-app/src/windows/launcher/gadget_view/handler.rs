// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher does with what the user did to an open view's tree:
//! each call goes to the launcher entity, which drops it when the entity
//! is gone.

use gpui::{App, Pixels, Point, WeakEntity, Window};
use torchsnap_ui_kit::Slot;

use crate::components::gadget_view::owner::ViewHandler;
use crate::ports::launcher::SessionId;
use crate::windows::launcher::Launcher;

pub(in crate::windows::launcher) struct LauncherHandler(
    pub(in crate::windows::launcher) WeakEntity<Launcher>,
);

impl ViewHandler for LauncherHandler {
    fn activate(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        window: &mut Window,
        cx: &mut App,
    ) {
        torchsnap_ui::released::ignore_released(self.0.update(cx, |this, cx| {
            this.click_view_actionable(session, version, path, slot, window, cx);
        }));
    }

    fn dismiss_overlay(&self, session: SessionId, version: u64, path: &str, cx: &mut App) {
        torchsnap_ui::released::ignore_released(self.0.update(cx, |this, cx| {
            this.dismiss_view_overlay(session, version, path, cx);
        }));
    }

    fn open_link(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        index: usize,
        window: &mut Window,
        cx: &mut App,
    ) {
        torchsnap_ui::released::ignore_released(self.0.update(cx, |this, cx| {
            this.open_view_link(session, version, path, index, Some(window), cx);
        }));
    }

    fn point(
        &self,
        session: SessionId,
        path: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        torchsnap_ui::released::ignore_released(self.0.update(cx, |this, cx| {
            this.point_view(session, path, position, Some(window), cx);
        }));
    }
}
