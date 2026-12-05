// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a window of the registry: a panel that becomes key
//! without activating the app (ADR 0072).

use gpui::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, px, size,
};
use torchsnap_platform::Rect;
use torchsnap_ui::theme;

use super::{CARD_TOP_OFFSET, Launcher, WINDOW_WIDTH, placement, session};
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

impl WindowSpec for Launcher {
    const ID: WindowId = WindowId::Launcher;
    const PRESENTATION: Presentation = Presentation::Panel;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Launcher).then_some(())
    }

    fn options((): &Self::Params, _: &App) -> WindowOptions {
        let bounds = Bounds::new(
            point(px(0.), px(0.)),
            size(px(WINDOW_WIDTH), px(CARD_TOP_OFFSET + 60.)),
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
            ..Default::default()
        }
    }

    fn place(&self, work_area: Rect) -> Option<Rect> {
        Some(placement::launcher_frame(
            work_area,
            f64::from(WINDOW_WIDTH),
            f64::from(self.window_height()),
            f64::from(CARD_TOP_OFFSET),
        ))
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::set_appearance(window.appearance(), cx);
        let mut launcher = Launcher::new(window, cx);
        if let Some(query) = session::take_pending_query(cx) {
            launcher.set_query(&query, window, cx);
        }
        launcher.prepare_show(window, cx);
        launcher
    }

    /// An open launcher that is asked for again stays as it is.
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        serde_json::json!({
            "query": self.input.read(cx).text().to_string(),
            "searching": self.searching,
            "results": self.results.entries().iter().map(|entry| &entry.title).collect::<Vec<_>>(),
            "selectedIndex": self.list.selected(),
        })
    }
}
