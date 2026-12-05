// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Developer page: what a developer or a bug report needs. The log
//! file's level, its path and a button that shows it in Finder, and the
//! two switches that open Torchsnap to tools, the Control API and the
//! developer console.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Text, Window, div, px,
};
use torchsnap_core::settings::keys::{
    ControlChannelEnabled, DevConsoleEnabled, FileLevel, LogFileLevel,
};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::select::{Select, SelectOption};
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::models::opener_jobs::OpenerJobs;
use crate::models::settings::SettingsModel;
use crate::windows::settings::routes::heading;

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
        crate::log::log_file_of_the_app()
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
        let platform = cx.global::<crate::app_state::AppState>().platform.clone();
        Self {
            settings: crate::app_state::models(cx).settings,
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
    Dependencies stay at warnings and errors at most. A more verbose level fills the files faster.";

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
    ) -> Row {
        let settings = self.services.settings.clone();
        let set = move |enabled: bool, cx: &mut App| {
            settings.update(cx, |settings, cx| write(settings, enabled, cx));
        };
        Row::new(SharedString::from(format!("{id}-row")), label)
            .control(selectable(
                id,
                Switch::new(SharedString::from(format!("{id}-switch")), on, label).on_change({
                    let set = set.clone();
                    move |enabled, _, cx| set(*enabled, cx)
                }),
            ))
            .on_label_click(move |_, cx| set(!on, cx))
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

        let options = FileLevel::ALL
            .iter()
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
                .variant(ButtonVariant::Outline)
                .small()
                .disabled(log_file.is_none())
                .on_click(move |_, cx| show_in_finder(file.clone(), &opener, cx)),
        ));
        let path_line = div()
            .id("developer-path")
            .debug_selector(|| "developer-log-path".to_owned())
            .px(px(16.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(palette.text_muted)
            .child(self.path_line());
        let log = Section::new("developer-log")
            .title("Log file")
            .child(level_row)
            .child(show_row)
            .child(path_line);

        // =====================================================
        // Tools
        // =====================================================

        let control_api = settings.read(cx).get::<ControlChannelEnabled>();
        let console = settings.read(cx).get::<DevConsoleEnabled>();
        let tools = Section::new("developer-tools")
            .title("Tools")
            .child(self.flag_row(
                "developer-control-api",
                "Control API",
                control_api,
                |settings, enabled, cx| settings.set::<ControlChannelEnabled>(enabled, cx),
            ))
            .child(self.flag_row(
                "developer-dev-console",
                "Developer console",
                console,
                |settings, enabled, cx| settings.set::<DevConsoleEnabled>(enabled, cx),
            ));

        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(heading("page-title-Developer", "Developer", cx))
            .child(log)
            .child(tools)
    }
}

/// Wraps `element` so a test finds it under the debug selector `id`.
fn selectable(id: &'static str, element: impl IntoElement) -> impl IntoElement {
    torchsnap_ui::layout::selectable(id, element)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use gpui::{ElementId, Modifiers, TestAppContext, VisualTestContext};
    use serde_json::json;
    use torchsnap_platform::fake::Fake;
    use torchsnap_ui::a11y::Role;

    use super::*;
    use crate::models::settings::QUIET_PERIOD;
    use crate::shell::testing::tab_order;
    use crate::test_support::settings::{FakeSettings, settings_model};

    struct FakeHost(RefCell<Option<PathBuf>>);

    impl DeveloperHost for FakeHost {
        fn log_file(&self) -> Option<PathBuf> {
            self.0.borrow().clone()
        }
    }

    struct Rig {
        fake: Fake,
        settings: Arc<FakeSettings>,
        page: Entity<Developer>,
    }

    use std::sync::Arc;

    /// The page over fakes, with `log_file` as the file the host names.
    fn rig<'a>(
        log_file: Option<&Path>,
        stored: &[(&'static str, serde_json::Value)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        let fake = Fake::new();
        let platform = fake.platform();
        let settings = FakeSettings::new(stored.iter().cloned());
        let settings_entity = cx.update(|cx| settings_model(settings.clone(), cx));
        let services = Services {
            settings: settings_entity,
            opener: OpenerJobs::on_test_executor(platform.opener),
            host: Rc::new(FakeHost(RefCell::new(log_file.map(Path::to_owned)))),
        };
        let (page, window) = cx.add_window_view(|_, cx| Developer::new(services, cx));
        (
            Rig {
                fake,
                settings,
                page,
            },
            window,
        )
    }

    impl Rig {
        fn reveals(&self) -> Vec<String> {
            self.fake
                .calls()
                .into_iter()
                .filter(|call| call.starts_with("Opener::reveal_path"))
                .collect()
        }
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(QUIET_PERIOD);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_page_has_the_level_the_path_the_button_and_the_two_switches(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Some(Path::new("/l/torchsnap.log")), &[], cx);
        cx.run_until_parked();

        for selector in [
            "developer-log-level",
            "developer-log-path",
            "developer-show-in-finder",
            "developer-control-api",
            "developer-dev-console",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
    }

    #[gpui::test]
    fn the_level_defaults_to_warn_and_shows_a_stored_one(cx: &mut TestAppContext) {
        let (rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).level(cx)),
            torchsnap_core::settings::keys::FileLevel::Warn
        );

        let (rig, cx) = self::rig(None, &[("logFile.level", json!("trace"))], cx);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).level(cx)),
            torchsnap_core::settings::keys::FileLevel::Trace
        );
    }

    #[gpui::test]
    fn choosing_a_level_writes_the_key(cx: &mut TestAppContext) {
        let (rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();

        click(cx, "select-trigger");
        cx.run_until_parked();
        // error, warn, info, debug, trace: the fourth.
        click(cx, "select-option-3");
        settle(cx);

        assert_eq!(rig.settings.stored("logFile.level"), Some(json!("debug")));
    }

    #[gpui::test]
    fn the_control_api_switch_writes_its_key(cx: &mut TestAppContext) {
        let (rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();

        click(cx, "developer-control-api");
        settle(cx);

        assert_eq!(
            rig.settings.stored("controlChannel.enabled"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn the_console_switch_writes_its_key_and_off_writes_false(cx: &mut TestAppContext) {
        let (rig, cx) = rig(None, &[("devConsole.enabled", json!(true))], cx);
        cx.run_until_parked();

        click(cx, "developer-dev-console");
        settle(cx);

        assert_eq!(
            rig.settings.stored("devConsole.enabled"),
            Some(json!(false))
        );
    }

    #[gpui::test]
    fn a_change_from_elsewhere_reaches_the_switch(cx: &mut TestAppContext) {
        let (rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();
        rig.settings
            .foreign_change("controlChannel.enabled", json!(true));
        cx.run_until_parked();

        click(cx, "developer-control-api");
        settle(cx);

        assert_eq!(
            rig.settings.stored("controlChannel.enabled"),
            Some(json!(false)),
            "the click turned the shown on state off"
        );
    }

    #[gpui::test]
    fn the_button_shows_the_file_in_finder_when_it_exists(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("torchsnap.log");
        std::fs::write(&file, "x\n").expect("a log file");
        let (rig, cx) = rig(Some(&file), &[], cx);
        cx.run_until_parked();

        click(cx, "developer-show-in-finder");
        cx.run_until_parked();

        assert_eq!(
            rig.reveals(),
            [format!("Opener::reveal_path {}", file.display())]
        );
    }

    #[gpui::test]
    fn the_button_shows_the_folder_when_only_it_exists(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logs = dir.path().join("Logs/Torchsnap");
        std::fs::create_dir_all(&logs).expect("the folder");
        let (rig, cx) = rig(Some(&logs.join("torchsnap.log")), &[], cx);
        cx.run_until_parked();

        click(cx, "developer-show-in-finder");
        cx.run_until_parked();

        assert_eq!(
            rig.reveals(),
            [format!("Opener::reveal_path {}", logs.display())]
        );
    }

    #[gpui::test]
    fn the_button_shows_the_nearest_folder_that_exists_on_a_fresh_install(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (rig, cx) = rig(
            Some(&dir.path().join("Logs/Torchsnap/torchsnap.log")),
            &[],
            cx,
        );
        cx.run_until_parked();

        click(cx, "developer-show-in-finder");
        cx.run_until_parked();

        assert_eq!(
            rig.reveals(),
            [format!("Opener::reveal_path {}", dir.path().display())],
            "the file and its folders are created with the first warning"
        );
    }

    #[gpui::test]
    fn a_build_without_a_log_file_names_no_path_and_the_button_does_nothing(
        cx: &mut TestAppContext,
    ) {
        let (rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();

        click(cx, "developer-show-in-finder");
        cx.run_until_parked();

        assert!(rig.reveals().is_empty());
        assert!(cx.debug_bounds("developer-log-path").is_some());
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).path_text()),
            "Debug builds log to stderr and write no file."
        );
    }

    #[gpui::test]
    fn the_path_line_is_a_label_node_that_carries_the_path(cx: &mut TestAppContext) {
        use gpui::{Element, accesskit::Node};

        let path = Path::new("/Users/x/Library/Logs/Torchsnap/torchsnap.log");
        let (rig, cx) = rig(Some(path), &[], cx);
        cx.update(|_, cx| {
            let line = rig.page.read(cx).path_line();
            assert_eq!(Element::a11y_role(&line), Some(Role::Label));
            let mut node = Node::new(Role::Label);
            Element::write_a11y_info(&line, &mut node);
            assert_eq!(node.value(), Some(path.to_str().expect("a UTF-8 path")));
            assert_eq!(
                line.id(),
                Some(&ElementId::from((
                    ElementId::from("developer-path"),
                    "text"
                )))
            );
        });
    }

    #[gpui::test]
    fn the_path_line_without_a_log_file_is_a_label_node_with_the_note(cx: &mut TestAppContext) {
        use gpui::{Element, accesskit::Node};

        let (rig, cx) = rig(None, &[], cx);
        cx.update(|_, cx| {
            let line = rig.page.read(cx).path_line();
            assert_eq!(Element::a11y_role(&line), Some(Role::Label));
            let mut node = Node::new(Role::Label);
            Element::write_a11y_info(&line, &mut node);
            assert_eq!(
                node.value(),
                Some("Debug builds log to stderr and write no file.")
            );
        });
    }

    #[gpui::test]
    fn the_path_text_is_the_path_of_the_file(cx: &mut TestAppContext) {
        let (rig, cx) = rig(
            Some(Path::new("/Users/x/Library/Logs/Torchsnap/torchsnap.log")),
            &[],
            cx,
        );
        cx.run_until_parked();

        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).path_text()),
            "/Users/x/Library/Logs/Torchsnap/torchsnap.log"
        );
    }

    #[gpui::test]
    fn tab_visits_the_level_the_button_and_the_two_switches(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Some(Path::new("/l/torchsnap.log")), &[], cx);
        cx.run_until_parked();

        assert_eq!(tab_order(cx, true).len(), 4);
    }

    #[gpui::test]
    fn without_a_log_file_the_button_leaves_the_tab_order(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(None, &[], cx);
        cx.run_until_parked();

        assert_eq!(tab_order(cx, true).len(), 3);
    }
}
