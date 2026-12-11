// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome as a window of the registry.

use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, point,
    px, size,
};

use super::{MINIMUM_SIZE, WINDOW_SIZE, Welcome};
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

impl WindowSpec for Welcome {
    const ID: WindowId = WindowId::Welcome;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Welcome).then_some(())
    }

    fn options((): &Self::Params, _: &App) -> WindowOptions {
        let (width, height) = WINDOW_SIZE;
        let (min_width, min_height) = MINIMUM_SIZE;
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(width), px(height)),
            ))),
            window_min_size: Some(size(px(min_width), px(min_height))),
            titlebar: Some(TitlebarOptions {
                title: Some(Self::ID.title().into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            kind: WindowKind::Normal,
            ..Default::default()
        }
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Welcome::new(window, cx)
    }

    /// Show Welcome on an open window only brings it forward.
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    /// The window closes only through the finish: the close button is
    /// disabled, Cmd+W goes through here as well, and quitting forces it.
    fn may_close(&self, cx: &App) -> bool {
        crate::welcome::state(cx).may_close()
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let model = self.model.read(cx);
        let page = model.page();
        serde_json::json!({
            "page": page.number(),
            "pages": super::model::Page::COUNT,
            "heading": self.heading_text(page, cx),
            "forward_label": page.forward_label(self.features),
            "can_go_back": page.previous().is_some(),
            "automatic_checks": model.automatic_checks(),
            "launch_at_login": model.launch_at_login(cx),
        })
    }
}
