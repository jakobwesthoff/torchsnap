// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings window as a window of the registry.

use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, point,
    px, size,
};

use super::{MINIMUM_SIZE, Settings, WINDOW_SIZE, gadgets_model};
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

/// Where the traffic lights sit: inside the sidebar's top inset.
pub(super) const TRAFFIC_LIGHTS: (f32, f32) = (14.0, 14.0);

impl WindowSpec for Settings {
    const ID: WindowId = WindowId::Settings;
    const PRESENTATION: Presentation = Presentation::Activate;
    /// The id of the page to show. `None` keeps the page of an open
    /// window and starts a new one on the start page.
    type Params = Option<String>;

    fn params(request: OpenRequest) -> Option<Self::Params> {
        match request {
            OpenRequest::Settings { section } => Some(section),
            _ => None,
        }
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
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
                traffic_light_position: Some(point(px(TRAFFIC_LIGHTS.0), px(TRAFFIC_LIGHTS.1))),
            }),
            kind: WindowKind::Normal,
            ..Default::default()
        }
    }

    fn build(section: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Settings::new(section, gadgets_model(cx), window, cx)
    }

    fn reopen(&mut self, section: Self::Params, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = section {
            let destination = super::Destination::resolve(&id, self.gadgets.read(cx).gadgets());
            self.select(destination, cx);
        }
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let gadgets = self.gadgets.read(cx).gadgets();
        serde_json::json!({
            "section": self.destination(cx).id(),
            "sections": super::navigation::order(gadgets)
                .iter()
                .map(super::Destination::id)
                .collect::<Vec<_>>(),
        })
    }
}
