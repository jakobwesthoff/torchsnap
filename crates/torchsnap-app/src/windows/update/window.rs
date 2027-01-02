// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window as a window of the registry.

use std::sync::Arc;

use gpui::{App, Context, Window, WindowOptions};
use serde_json::json;
use torchsnap_platform::Opener;
use torchsnap_updates::state::Phase;

use super::words::{Choice, choices, download_progress, primary, state_name, subtitle, title};
use super::{MINIMUM_SIZE, Services, UpdateWindow, WINDOW_SIZE};
use crate::services::opener_jobs::OpenerJobs;
use crate::shell::chrome::auxiliary_options;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

/// Registers the window. The model is the process-wide one of
/// `update::init`.
pub fn init(cx: &mut App) {
    let opener = cx
        .global::<crate::app::app_state::AppState>()
        .platform
        .opener
        .clone();
    init_with(opener, cx);
}

/// `init` with the opener the links and the download button use.
pub fn init_with(opener: Arc<dyn Opener>, cx: &mut App) {
    let opener = OpenerJobs::new(opener, cx);
    cx.set_global(Services { opener });
    registry::register::<UpdateWindow>(cx);
}

impl WindowSpec for UpdateWindow {
    const ID: WindowId = WindowId::Update;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Update).then_some(())
    }

    fn options((): &Self::Params, cx: &App) -> WindowOptions {
        auxiliary_options(Self::ID, WINDOW_SIZE, MINIMUM_SIZE, None, cx)
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(window, cx)
    }

    fn reopen(&mut self, (): Self::Params, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let phase = self.model.read(cx).phase();
        json!({
            "state": state_name(phase),
            "step": match phase {
                Phase::Failed { step, .. } => Some(step.name()),
                _ => None,
            },
            "title": title(phase),
            "subtitle": subtitle(phase),
            "choices": choices(phase).into_iter().map(Choice::label).collect::<Vec<_>>(),
            "primary": primary(phase).map(Choice::label),
            "releases": self.model.read(cx).notes().len(),
            "progress": match phase {
                Phase::Downloading { downloaded, total, .. } => {
                    Some(download_progress(*downloaded, *total))
                }
                _ => None,
            },
        })
    }
}
