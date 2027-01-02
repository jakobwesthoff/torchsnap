// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The console as a window of the registry.

use std::sync::Arc;

use gpui::{App, Context, Global, Window, WindowOptions};

use super::{ConsoleWindow, MINIMUM_SIZE, WINDOW_SIZE};
use crate::app::app_state;
use crate::ports::console::ConsolePort;
use crate::shell::chrome::auxiliary_options;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

/// The console's port, set by [`init`] for the windows [`build`] makes.
///
/// [`build`]: WindowSpec::build
#[derive(Clone)]
struct ConsolePortGlobal(Arc<dyn ConsolePort>);

impl Global for ConsolePortGlobal {}

/// Registers the window. The window opens only while the port collects.
/// Its keys come with the app's key table.
pub fn init(port: Arc<dyn ConsolePort>, cx: &mut App) {
    cx.set_global(ConsolePortGlobal(port));
    registry::register::<ConsoleWindow>(cx);
}

impl WindowSpec for ConsoleWindow {
    const ID: WindowId = WindowId::Console;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Console).then_some(())
    }

    fn unavailable(cx: &App) -> Option<String> {
        let port = cx.try_global::<ConsolePortGlobal>()?;
        (!port.0.enabled()).then(|| "the developer console is off".to_owned())
    }

    fn options((): &Self::Params, cx: &App) -> WindowOptions {
        auxiliary_options(Self::ID, WINDOW_SIZE, MINIMUM_SIZE, None, cx)
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ConsolePortGlobal(port) = cx.global::<ConsolePortGlobal>().clone();
        // The models exist from the `models` step on, before any window can
        // open.
        let gadgets = app_state::models(cx).gadgets;
        Self::with_port(port, gadgets, window, cx)
    }

    fn reopen(&mut self, (): Self::Params, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let model = self.model.read(cx);
        let view = model.view();
        serde_json::json!({
            "shown": view.shown_count(),
            "total": view.total_count(),
            "missed": view.missed(),
            "open": model.is_open(),
            "text": view.text(),
        })
    }
}
