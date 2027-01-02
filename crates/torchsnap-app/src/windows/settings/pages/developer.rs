// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Developer page: what a developer or a bug report needs. The log
//! file's level, its path and a button that shows it in Finder, and the
//! switches that open Torchsnap to tools: the Control API with its view
//! trace, and the developer console.

use std::path::PathBuf;
use std::rc::Rc;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Text, Window, div,
};
use torchsnap_base::settings::keys::{
    ControlChannelEnabled, ControlChannelViewTrace, DevConsoleEnabled, FileLevel, LogFileLevel,
};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::Button;
use torchsnap_ui::controls::select::{Select, SelectOption};
use torchsnap_ui::layout::SwitchRow;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::models::settings::SettingsModel;
use crate::services::opener_jobs::OpenerJobs;
use crate::windows::settings::components::page_frame::SettingsPage;

use super::super::Settings;

// =========================================================
// What other parts provide
// =========================================================

/// The page's one call into the rest of the app.
pub trait DeveloperHost {
    /// Where the log file is written. `None` in a build that writes none,
    /// which a debug build is: it logs to stderr.
    fn log_file(&self) -> Option<PathBuf>;
}

/// The host of the running app.
struct AppHost;

impl DeveloperHost for AppHost {
    fn log_file(&self) -> Option<PathBuf> {
        crate::logging::log::log_file_of_the_app()
    }
}

/// The host the next Developer page is built with. Without one, the page
/// uses [`AppHost`].
struct Wiring(Rc<dyn DeveloperHost>);

impl Global for Wiring {}

fn wiring(cx: &App) -> Rc<dyn DeveloperHost> {
    cx.try_global::<Wiring>().map_or_else(
        || Rc::new(AppHost) as Rc<dyn DeveloperHost>,
        |w| w.0.clone(),
    )
}

/// Connects the page to a host other than the app's, for tests and the
/// screenshots.
pub fn install_host(host: Rc<dyn DeveloperHost>, cx: &mut App) {
    cx.set_global(Wiring(host));
}

// =========================================================
// The page
// =========================================================

/// Everything the page reads or calls, so a test can replace each part.
pub struct Services {
    pub settings: Entity<SettingsModel>,
    pub opener: OpenerJobs,
    pub host: Rc<dyn DeveloperHost>,
}

impl Services {
    /// The services of the running app. Panics before the models exist,
    /// when no window can be open.
    fn from_app(cx: &mut App) -> Self {
        let platform = cx
            .global::<crate::app::app_state::AppState>()
            .platform
            .clone();
        Self {
            settings: crate::app::app_state::models(cx).settings,
            opener: OpenerJobs::new(platform.opener, cx),
            host: wiring(cx),
        }
    }
}

/// The Developer page.
pub fn render(window: &mut Window, cx: &mut Context<Settings>) -> AnyElement {
    window
        .use_keyed_state("developer-page", cx, |_, cx| {
            Developer::new(Services::from_app(cx), cx)
        })
        .into_any_element()
}

pub struct Developer {
    services: Services,
    _subscriptions: Vec<Subscription>,
}

impl Developer {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        let settings = cx.observe(&services.settings, |_, _, cx| cx.notify());
        Self {
            services,
            _subscriptions: vec![settings],
        }
    }
}

/// The line under the level select.
const LEVEL_DESCRIPTION: &str = "Records at this level and above are written to the log file. \
    Dependencies stay at warnings and errors at most. A more verbose level fills the files faster. \
    Off writes nothing, and an existing file stays.";

/// The line under the View trace switch.
const VIEW_TRACE_DESCRIPTION: &str =
    "Records the steps of each keystroke in a gadget view for view.trace.";

/// What the path line says in a build that writes no file.
const NO_FILE: &str = "Debug builds log to stderr and write no file.";

/// Shows `file` in Finder, if there is one. The job looks for the nearest
/// path that exists and so touches the disk, which is why it runs on the
/// opener's pool.
fn show_in_finder(file: Option<PathBuf>, opener: &OpenerJobs, cx: &mut App) {
    if let Some(file) = file {
        // A failure is logged by the job.
        opener.reveal_nearest(&file, cx).detach();
    }
}

/// The width of the level select.
const SELECT_WIDTH: f32 = 160.0;

impl Developer {
    /// The level the select shows.
    pub fn level(&self, cx: &App) -> FileLevel {
        self.services.settings.read(cx).get::<LogFileLevel>()
    }

    /// The line that names the log file.
    /// The path text as a text node below the path line's element, so a
    /// reader says it.
    fn path_line(&self) -> Text {
        a11y_text::text(&ElementId::from("developer-path"), "text", self.path_text())
    }

    pub fn path_text(&self) -> String {
        self.services
            .host
            .log_file()
            .map_or_else(|| NO_FILE.to_owned(), |path| path.display().to_string())
    }

    /// A row with one switch that writes the boolean setting `write` sets.
    fn flag_row(
        &self,
        id: &'static str,
        label: &'static str,
        on: bool,
        write: fn(&mut SettingsModel, bool, &mut Context<SettingsModel>),
    ) -> SwitchRow {
        let settings = self.services.settings.clone();
        let set = move |enabled: bool, cx: &mut App| {
            settings.update(cx, |settings, cx| write(settings, enabled, cx));
        };
        SwitchRow::new(
            SharedString::from(format!("{id}-row")),
            SharedString::from(format!("{id}-switch")),
            label,
            on,
        )
        .selector(id)
        .on_change(move |enabled, _, cx| set(enabled, cx))
    }
}

impl Render for Developer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let settings = self.services.settings.clone();
        let log_file = self.services.host.log_file();

        // =====================================================
        // Log file
        // =====================================================

        // The page lists the least verbose level first.
        let options = FileLevel::ALL
            .iter()
            .rev()
            .map(|level| SelectOption::new(level.label(), level.label()))
            .collect();
        let level_row = Row::new("developer-level-row", "Log level")
            .description(LEVEL_DESCRIPTION)
            .control(selectable(
                "developer-log-level",
                Select::new(
                    "developer-level-select",
                    "Log level",
                    options,
                    Some(self.level(cx).label().into()),
                )
                .width(SELECT_WIDTH)
                .on_change({
                    let settings = settings.clone();
                    move |chosen, _, cx| {
                        let Some(level) = FileLevel::ALL
                            .iter()
                            .copied()
                            .find(|level| level.label() == chosen.as_ref())
                        else {
                            return;
                        };
                        settings.update(cx, |settings, cx| {
                            settings.set::<LogFileLevel>(level, cx);
                        });
                    }
                }),
            ));
        let opener = self.services.opener.clone();
        let file = log_file.clone();
        let show_row = Row::new("developer-file-row", "Log file").control(selectable(
            "developer-show-in-finder",
            Button::new("developer-show-button", "Show in Finder")
                .kind(ButtonKind::Outline)
                .small()
                .disabled(log_file.is_none())
                .on_click(move |_, cx| show_in_finder(file.clone(), &opener, cx)),
        ));
        let path_line = div()
            .id("developer-path")
            .debug_selector(|| "developer-log-path".to_owned())
            .text_scale_size(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
            .text_color(palette.text_muted)
            .child(self.path_line());
        let log = Section::new("developer-log")
            .title("Log file")
            .child(level_row)
            .child(show_row)
            .child(path_line);

        // =====================================================
        // Control API
        // =====================================================

        let control_api = settings.read(cx).get::<ControlChannelEnabled>();
        let view_trace = settings.read(cx).get::<ControlChannelViewTrace>();
        let control = Section::new("developer-control")
            .title("Control API")
            .child(self.flag_row(
                "developer-control-api",
                "Control API",
                control_api,
                |settings, enabled, cx| settings.set::<ControlChannelEnabled>(enabled, cx),
            ))
            // The trace records only through the Control API. While that is
            // off, the row is greyed out and its stored value stays.
            .child(
                self.flag_row(
                    "developer-view-trace",
                    "View trace",
                    view_trace,
                    |settings, enabled, cx| settings.set::<ControlChannelViewTrace>(enabled, cx),
                )
                .description(VIEW_TRACE_DESCRIPTION)
                .disabled(!control_api),
            );

        // =====================================================
        // Tools
        // =====================================================

        let console = settings.read(cx).get::<DevConsoleEnabled>();
        let tools = Section::new("developer-tools")
            .title("Tools")
            .child(self.flag_row(
                "developer-dev-console",
                "Developer console",
                console,
                |settings, enabled, cx| settings.set::<DevConsoleEnabled>(enabled, cx),
            ));

        SettingsPage::new("page-title-Developer", "Developer")
            .child(log)
            .child(control)
            .child(tools)
    }
}

/// Wraps `element` so a test finds it under the debug selector `id`.
fn selectable(id: &'static str, element: impl IntoElement) -> impl IntoElement {
    torchsnap_ui::layout::selectable(id, element)
}

#[cfg(test)]
#[path = "developer_tests.rs"]
mod tests;
