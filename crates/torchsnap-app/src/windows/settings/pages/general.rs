// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The General page: launch at login, Show in Dock, the launcher shortcut,
//! what Escape does in the launcher, updates, the About section with the acknowledgements, and below them
//! the emblem, which links to torchsnap.app, with the build line.
//!
//! Launch at login lives in the operating system, not in `settings.json`,
//! so the page reads it from the platform and shows what it read. A change
//! shows at once and is taken back if the system refuses it. Every other
//! switch writes its key through `SettingsModel`.
//!
//! The three things that belong to other windows (build info, Check for
//! Updates, Show Welcome) go through [`GeneralHost`], so those windows can
//! land without this page changing.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Stateful, Styled as _,
    Subscription, Text, Window, div, px,
};
use torchsnap_core::control::host::BuildInfo;
use torchsnap_core::settings::keys::{
    ConfirmDestructive, EscapeMode, GlobalShortcut, LauncherEscape, SettingKey as _, ShowInDock,
    UpdatesAutomaticChecks,
};
use torchsnap_platform::{MainThreadPlatform, ResourceName, Resources};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::segmented_control::{SegmentOption, SegmentedControl};
use torchsnap_ui::controls::shortcut_recorder::KeySource;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::app_state::{self, AppState};
use crate::models::login_item::LoginItemModel;
use crate::models::opener_jobs::OpenerJobs;
use crate::models::settings::SettingsModel;
use crate::models::shortcuts::ShortcutsModel;
use crate::shared::shortcut_section::{ShortcutSection, ShortcutSpec};
use crate::shell::key_source::PlatformKeySource;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::shortcuts;
use crate::windows::settings::routes::heading;

use super::super::Settings;
use super::emblem::EmblemLink;

/// The About section's description of the acknowledgements.
const ACKNOWLEDGEMENTS_DESCRIPTION: &str = "The licences of the software Torchsnap is built from.";

/// The name of the Open button for assistive technology: the row's label
/// and description are not part of the button.
const ACKNOWLEDGEMENTS_OPEN: &str = "Open acknowledgements";

/// Under the Show in Dock switch.
const DOCK_DESCRIPTION: &str = "Keeps the Torchsnap icon in the Dock and the app switcher, \
                                and shows a menu bar.";

/// Under the switch for destructive actions.
const CONFIRM_DESCRIPTION: &str =
    "Ask before running an action marked as destructive, such as Empty Trash or Shut Down.";

/// Under the automatic-checks switch.
const PRIVACY: &str = "Once a day, Torchsnap asks torchsnap.app for the newest version. \
                       The request carries your IP address and nothing else about you.";

// =========================================================
// What other windows provide
// =========================================================

/// The page's calls into parts of the app that other packages own.
pub trait GeneralHost {
    /// The version and git hash for the build line; `None` hides it.
    fn build_info(&self) -> Option<BuildInfo>;
    /// Starts a manual update check.
    fn check_for_updates(&self, cx: &mut App);
    /// Opens the welcome window.
    fn show_welcome(&self, cx: &mut App);
}

/// The host of the running app.
struct AppHost;

impl GeneralHost for AppHost {
    fn build_info(&self) -> Option<BuildInfo> {
        Some(BuildInfo {
            version: env!("CARGO_PKG_VERSION"),
            git_hash: env!("TORCHSNAP_GIT_HASH"),
        })
    }

    fn check_for_updates(&self, cx: &mut App) {
        crate::update::check_for_updates(cx);
    }

    fn show_welcome(&self, cx: &mut App) {
        if let Err(error) = registry::open(OpenRequest::Welcome, cx) {
            log::warn!("cannot open the welcome window: {error:?}");
        }
    }
}

/// The host the next General page is built with. Without one, the page
/// uses [`AppHost`].
struct Wiring(Rc<dyn GeneralHost>);

impl Global for Wiring {}

fn wiring(cx: &App) -> Rc<dyn GeneralHost> {
    cx.try_global::<Wiring>()
        .map_or_else(|| Rc::new(AppHost) as Rc<dyn GeneralHost>, |w| w.0.clone())
}

/// Connects the page to the update model, the welcome window and the
/// build info.
pub fn install_host(host: Rc<dyn GeneralHost>, cx: &mut App) {
    cx.set_global(Wiring(host));
}

// =========================================================
// The page
// =========================================================

/// Everything the page reads or calls, so a test can replace each part.
pub struct Services {
    pub login: Entity<LoginItemModel>,
    pub opener: OpenerJobs,
    pub resources: Arc<dyn Resources>,
    pub keys: Rc<dyn KeySource>,
    pub host: Rc<dyn GeneralHost>,
    pub settings: Entity<SettingsModel>,
    pub shortcuts: Entity<ShortcutsModel>,
}

impl Services {
    /// The services of the running app. Panics before the models exist,
    /// when no window can be open.
    fn from_app(cx: &mut App) -> Self {
        let platform = cx.global::<AppState>().platform.clone();
        let main_thread =
            MainThreadPlatform::current().unwrap_or_else(MainThreadPlatform::unsupported);
        let login_item = platform.login_item;
        let opener = OpenerJobs::new(platform.opener, cx);
        let shortcuts = shortcuts::model(cx);
        Self {
            login: cx.new(|cx| LoginItemModel::new(login_item, cx)),
            opener,
            resources: platform.resources,
            keys: Rc::new(PlatformKeySource::new(
                main_thread.key_capture,
                main_thread.hotkeys,
                shortcuts.read(cx).port(),
            )),
            host: wiring(cx),
            settings: app_state::models(cx).settings,
            shortcuts,
        }
    }
}

/// The General page. The window keeps its state while the page shows, so
/// a re-render does not read the login item again.
pub fn render(window: &mut Window, cx: &mut Context<Settings>) -> AnyElement {
    window
        .use_keyed_state("general-page", cx, |window, cx| {
            General::new(Services::from_app(cx), window, cx)
        })
        .into_any_element()
}

pub struct General {
    services: Services,
    shortcut: Entity<ShortcutSection>,
    emblem: Entity<EmblemLink>,
    /// The focus handle of the About section's Open button, which the
    /// page owns so a test finds it in the tab order.
    open_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl General {
    pub fn new(services: Services, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shortcut = cx.new(|cx| {
            ShortcutSection::new(
                ShortcutSpec {
                    id: "general-shortcut".into(),
                    label: "Global shortcut".into(),
                    show_label: true,
                    settings_key: GlobalShortcut::KEY.to_owned(),
                },
                services.keys.clone(),
                services.settings.clone(),
                services.shortcuts.clone(),
                window,
                cx,
            )
        });
        let emblem = {
            let opener = services.opener.clone();
            cx.new(|cx| EmblemLink::new(opener, cx))
        };
        let open_focus = cx.focus_handle();
        let settings = cx.observe(&services.settings, |_, _, cx| cx.notify());
        let login = cx.observe(&services.login, |_, _, cx| cx.notify());
        Self {
            services,
            shortcut,
            emblem,
            open_focus,
            _subscriptions: vec![settings, login],
        }
    }

    /// Whether the launch-at-login switch shows on.
    pub fn launch_at_login(&self, cx: &App) -> bool {
        self.services.login.read(cx).shown()
    }

    /// What Escape does in the launcher, as the control shows it.
    pub fn escape_mode(&self, cx: &App) -> EscapeMode {
        self.services.settings.read(cx).get::<LauncherEscape>()
    }

    /// The Escape row's description for the chosen mode.
    pub fn escape_description(&self, cx: &App) -> &'static str {
        escape_texts(self.escape_mode(cx)).description
    }

    /// Whether the switch takes input: not while the system answers.
    pub fn login_ready(&self, cx: &App) -> bool {
        self.services.login.read(cx).ready()
    }

    /// Why the last change of launch at login did not happen.
    pub fn login_error(&self, cx: &App) -> Option<String> {
        self.services
            .login
            .read(cx)
            .error()
            .map(|error| format!("Launch at login could not be changed: {error}"))
    }

    /// The line under the emblem, such as `Build: v0.16.0 (abc1234)`.
    pub fn build_line(&self) -> Option<String> {
        self.services
            .host
            .build_info()
            .map(|info| format!("Build: v{} ({})", info.version, info.git_hash))
    }

    /// The file the Acknowledgements link opens. A bundle ships it, and a
    /// debug build outside a bundle finds the checkout's notices. A
    /// release binary outside a bundle has none, and the page then shows
    /// no link.
    fn acknowledgements(&self) -> Option<PathBuf> {
        self.services
            .resources
            .resolve(ResourceName::Acknowledgements)
    }

    fn open_acknowledgements(&self, cx: &App) {
        let Some(path) = self.acknowledgements() else {
            return;
        };
        self.services.opener.open_path(&path, cx).detach();
    }
}

/// The footer's build line as a text node below the line's element.
fn build_line_text(line: String) -> Text {
    a11y_text::text(&ElementId::from("general-build-line"), "text", line)
}

/// Wraps `element` so a test finds it under the debug selector `id`.
fn selectable(id: &'static str, element: impl IntoElement) -> impl IntoElement {
    torchsnap_ui::layout::selectable(id, element)
}

/// What the Escape control says for one mode: the word on its segment,
/// the name assistive technology reads for that segment, and the row's
/// description while the mode is chosen.
struct EscapeTexts {
    segment: &'static str,
    spoken: &'static str,
    description: &'static str,
}

/// The Escape control's words, kept together so a change of wording
/// touches this one place.
fn escape_texts(mode: EscapeMode) -> EscapeTexts {
    match mode {
        EscapeMode::Clear => EscapeTexts {
            segment: "Clear",
            spoken: "Clear the search field, then close",
            description: "Escape empties the search field. With an empty field it closes the \
                          launcher, or goes back from a view that a result or another view \
                          opened. Example: =2+2 \u{2192} (empty) \u{2192} closed",
        },
        EscapeMode::Prefix => EscapeTexts {
            segment: "Step back",
            spoken: "Step back through the text after a prefix, then the prefix, then close",
            description: "Escape removes what you typed after a prefix, then the prefix, then \
                          closes, or goes back from a view that a result or another view \
                          opened. Example: =2+2 \u{2192} = \u{2192} (empty) \u{2192} closed",
        },
        EscapeMode::Close => EscapeTexts {
            segment: "Close",
            spoken: "Close the launcher right away",
            description: "Escape closes the launcher right away, whatever you typed.",
        },
    }
}

/// The value the Escape control reports for `mode`.
fn escape_value(mode: EscapeMode) -> &'static str {
    match mode {
        EscapeMode::Clear => "clear",
        EscapeMode::Prefix => "prefix",
        EscapeMode::Close => "close",
    }
}

/// The reason launch at login did not change, as an alert named by its
/// text.
fn login_error_line(error: &str) -> Stateful<Div> {
    a11y_text::alert("general-launch-error", error.to_owned())
}

impl Render for General {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let page = cx.entity();
        let settings = self.services.settings.clone();
        let host = self.services.host.clone();

        // =====================================================
        // Startup
        // =====================================================

        let launch = self.launch_at_login(cx);
        let ready = self.login_ready(cx);
        let toggle_login = {
            let login = self.services.login.clone();
            move |enabled: bool, cx: &mut App| {
                login.update(cx, |login, cx| login.set(enabled, cx));
            }
        };
        let login_row = Row::new("general-launch-row", "Launch at login")
            .control(selectable(
                "general-launch-at-login",
                Switch::new("general-launch-switch", launch, "Launch at login")
                    .disabled(!ready)
                    .on_change({
                        let toggle = toggle_login.clone();
                        move |enabled, _, cx| toggle(*enabled, cx)
                    }),
            ))
            .disabled(!ready)
            .on_label_click(move |_, cx| toggle_login(!launch, cx));
        // The Dock icon follows the key at once (`dock.rs` observes the
        // settings model), so the page only writes it.
        let in_dock = settings.read(cx).get::<ShowInDock>();
        let write_in_dock = {
            let settings = settings.clone();
            move |enabled: bool, cx: &mut App| {
                crate::dock::choose_show_in_dock(&settings, enabled, cx);
            }
        };
        let dock_row = Row::new("general-dock-row", "Show in Dock")
            .description(DOCK_DESCRIPTION)
            .control(selectable(
                "general-show-in-dock",
                Switch::new("general-dock-switch", in_dock, "Show in Dock").on_change({
                    let write = write_in_dock.clone();
                    move |enabled, _, cx| write(*enabled, cx)
                }),
            ))
            .on_label_click(move |_, cx| write_in_dock(!in_dock, cx));
        let startup = Section::new("general-startup")
            .title("Startup")
            .child(login_row)
            .child(dock_row)
            .children(self.login_error(cx).map(|error| {
                login_error_line(&error)
                    .debug_selector(|| "general-launch-error".to_owned())
                    .px(px(16.))
                    .pb(px(8.))
                    .text_size(px(12.))
                    .text_color(palette.error)
            }));

        // =====================================================
        // Shortcut
        // =====================================================

        let shortcut = Section::new("general-shortcut-section")
            .child(div().px(px(16.)).py(px(10.)).child(self.shortcut.clone()));

        // =====================================================
        // Launcher
        // =====================================================

        let escape_segments = EscapeMode::ALL
            .into_iter()
            .map(|mode| {
                let texts = escape_texts(mode);
                SegmentOption::new(escape_value(mode), texts.segment).aria_label(texts.spoken)
            })
            .collect();
        let escape_row = Row::new("general-escape-row", "Escape key")
            .description(self.escape_description(cx))
            .control(selectable(
                "general-escape-mode",
                SegmentedControl::new(
                    "general-escape-segments",
                    "Escape key",
                    escape_segments,
                    escape_value(self.escape_mode(cx)),
                )
                .on_change({
                    let settings = settings.clone();
                    move |chosen, _, cx| {
                        let Some(mode) = EscapeMode::ALL
                            .into_iter()
                            .find(|mode| escape_value(*mode) == chosen.as_ref())
                        else {
                            return;
                        };
                        settings.update(cx, |settings, cx| {
                            settings.set::<LauncherEscape>(mode, cx);
                        });
                    }
                }),
            ));
        let confirms = settings.read(cx).get::<ConfirmDestructive>();
        let write_confirms = {
            let settings = settings.clone();
            move |enabled: bool, cx: &mut App| {
                settings.update(cx, |settings, cx| {
                    settings.set::<ConfirmDestructive>(enabled, cx);
                });
            }
        };
        let confirm_row = Row::new("general-confirm-row", "Confirm destructive actions")
            .description(CONFIRM_DESCRIPTION)
            .control(selectable(
                "general-confirm-destructive",
                Switch::new(
                    "general-confirm-switch",
                    confirms,
                    "Confirm destructive actions",
                )
                .on_change({
                    let write = write_confirms.clone();
                    move |enabled, _, cx| write(*enabled, cx)
                }),
            ))
            .on_label_click(move |_, cx| write_confirms(!confirms, cx));
        let launcher = Section::new("general-launcher")
            .title("Launcher")
            .child(confirm_row)
            .child(escape_row);

        // =====================================================
        // Updates
        // =====================================================

        // Unset counts as off: the user has not answered yet.
        let automatic = settings.read(cx).get::<UpdatesAutomaticChecks>() == Some(true);
        let write_automatic = {
            let settings = settings.clone();
            move |enabled: bool, cx: &mut App| {
                settings.update(cx, |settings, cx| {
                    settings.set::<UpdatesAutomaticChecks>(Some(enabled), cx);
                });
            }
        };
        let automatic_row = Row::new("general-automatic-row", "Check for updates automatically")
            .description(PRIVACY)
            .control(selectable(
                "general-automatic-checks",
                Switch::new(
                    "general-automatic-switch",
                    automatic,
                    "Check for updates automatically",
                )
                .on_change({
                    let write = write_automatic.clone();
                    move |enabled, _, cx| write(*enabled, cx)
                }),
            ))
            .on_label_click(move |_, cx| write_automatic(!automatic, cx));
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .px(px(16.))
            .py(px(8.))
            .child(selectable(
                "general-show-welcome",
                Button::new("general-show-welcome-button", "Show Welcome")
                    .small()
                    .on_click({
                        let host = host.clone();
                        move |_, cx| host.show_welcome(cx)
                    }),
            ))
            .child(selectable(
                "general-check-updates",
                Button::new("general-check-updates-button", "Check for Updates")
                    .small()
                    .on_click(move |_, cx| host.check_for_updates(cx)),
            ));
        let updates = Section::new("general-updates")
            .title("Updates")
            .child(automatic_row)
            .child(buttons);

        // =====================================================
        // About
        // =====================================================

        // The row is left out without a file to open, as a button that does
        // nothing is worse than none.
        let about = self.acknowledgements().map(|_| {
            let open_acknowledgements = {
                let page = page.clone();
                move |_: &mut Window, cx: &mut App| {
                    page.update(cx, |page, cx| page.open_acknowledgements(cx));
                }
            };
            let section = Section::new("general-about").title("About").child(
                Row::new("general-acknowledgements-row", "Acknowledgements")
                    .description(ACKNOWLEDGEMENTS_DESCRIPTION)
                    .control(selectable(
                        "general-acknowledgements",
                        Button::new("general-acknowledgements-open", "Open")
                            .aria_label(ACKNOWLEDGEMENTS_OPEN)
                            .variant(ButtonVariant::Outline)
                            .small()
                            .track_focus(&self.open_focus)
                            .on_click(open_acknowledgements),
                    )),
            );
            selectable("general-about", section)
        });

        // =====================================================
        // Footer
        // =====================================================

        let footer = div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(4.))
            .pt(px(8.))
            .child(self.emblem.clone())
            .children(self.build_line().map(|line| {
                div()
                    .id("general-build-line")
                    .debug_selector(|| "general-build-line".into())
                    .text_size(px(11.))
                    .text_color(palette.text_muted)
                    .child(build_line_text(line))
            }));

        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(heading("page-title-General", "General", cx))
            .child(startup)
            .child(shortcut)
            .child(launcher)
            .child(updates)
            .children(about)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{Element, ElementId, Modifiers, TestAppContext, VisualTestContext, accesskit::Node};
    use serde_json::json;
    use torchsnap_platform::fake::Fake;

    use torchsnap_ui::a11y::Role;

    use super::*;
    use crate::models::settings::QUIET_PERIOD;
    use crate::shell::spec::WindowId;
    use crate::shell::testing::tab_order;
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::shortcuts::{FakeShortcuts, shortcuts_model};
    use crate::test_support::update::{FakeUpdate, install_model};
    use torchsnap_core::updates::state::Phase;

    struct NoKeys;

    impl KeySource for NoKeys {
        fn physical_code(&self) -> Option<u16> {
            None
        }
        fn physical_name(&self) -> Option<&'static str> {
            None
        }
        fn pause_hotkeys(&self) {}
        fn resume_hotkeys(&self) {}
    }

    struct FakeHost {
        calls: RefCell<Vec<&'static str>>,
        info: Cell<Option<BuildInfo>>,
    }

    impl GeneralHost for FakeHost {
        fn build_info(&self) -> Option<BuildInfo> {
            self.info.get()
        }
        fn check_for_updates(&self, _: &mut App) {
            self.calls.borrow_mut().push("check");
        }
        fn show_welcome(&self, _: &mut App) {
            self.calls.borrow_mut().push("welcome");
        }
    }

    struct Rig {
        /// Whether the switch took input when the page was built.
        ready_at_start: bool,
        page: Entity<General>,
        fake: Fake,
        settings: Arc<FakeSettings>,
        host: Rc<FakeHost>,
    }

    /// The page in a window over fakes. The window has run no task yet,
    /// so the system has not answered the login read.
    fn rig<'a>(
        fake: Fake,
        stored: &[(&'static str, serde_json::Value)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        let platform = fake.platform();
        rig_over(fake, platform, false, stored, cx)
    }

    /// `rig` over `platform`, which a test can give another opener, with
    /// the opener's calls on core's pool when `core_pool` and on GPUI's test
    /// executor otherwise.
    fn rig_over<'a>(
        fake: Fake,
        platform: torchsnap_platform::Platform,
        core_pool: bool,
        stored: &[(&'static str, serde_json::Value)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        let settings = FakeSettings::new(stored.iter().cloned());
        let shortcuts = FakeShortcuts::new([]);
        let host = Rc::new(FakeHost {
            calls: RefCell::default(),
            info: Cell::new(Some(BuildInfo {
                version: "0.16.0",
                git_hash: "abc1234",
            })),
        });
        let (settings_entity, shortcuts_entity) = cx.update(|cx| {
            (
                settings_model(settings.clone(), cx),
                shortcuts_model(shortcuts, cx),
            )
        });
        let login_item = platform.login_item;
        let login = cx.update(|cx| cx.new(|cx| LoginItemModel::on_test_executor(login_item, cx)));
        let services = Services {
            login,
            opener: if core_pool {
                cx.update(|cx| OpenerJobs::new(platform.opener, cx))
            } else {
                OpenerJobs::on_test_executor(platform.opener)
            },
            resources: platform.resources,
            keys: Rc::new(NoKeys),
            host: host.clone(),
            settings: settings_entity,
            shortcuts: shortcuts_entity,
        };
        let ready_at_start = Rc::new(Cell::new(true));
        let seen = ready_at_start.clone();
        let (page, window) = cx.add_window_view(|window, cx| {
            let page = General::new(services, window, cx);
            seen.set(page.login_ready(cx));
            page
        });
        (
            Rig {
                ready_at_start: ready_at_start.get(),
                page,
                fake,
                settings,
                host,
            },
            window,
        )
    }

    impl Rig {
        fn on(&self, cx: &mut VisualTestContext) -> bool {
            cx.update(|_, cx| self.page.read(cx).launch_at_login(cx))
        }

        fn ready(&self, cx: &mut VisualTestContext) -> bool {
            cx.update(|_, cx| self.page.read(cx).login_ready(cx))
        }

        fn error(&self, cx: &mut VisualTestContext) -> Option<String> {
            cx.update(|_, cx| self.page.read(cx).login_error(cx))
        }

        /// Asks the page for `enabled` and reports what it shows before any
        /// task ran: whether the switch is on and whether it takes input.
        fn change(&self, enabled: bool, cx: &mut VisualTestContext) -> (bool, bool) {
            cx.update(|_, cx| {
                let login = self.page.read(cx).services.login.clone();
                login.update(cx, |login, cx| {
                    login.set(enabled, cx);
                    (login.shown(), login.ready())
                })
            })
        }

        fn set_logins(&self) -> usize {
            self.fake
                .calls()
                .iter()
                .filter(|call| call.starts_with("LoginItem::set_enabled"))
                .count()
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

    // =========================================================
    // Launch at login
    // =========================================================

    #[test]
    fn the_login_error_is_an_alert_named_by_its_text() {
        let line = login_error_line("Could not register the login item");
        assert_eq!(Element::a11y_role(&line), Some(Role::Alert));
        let mut node = Node::new(Role::Alert);
        Element::write_a11y_info(&line, &mut node);
        assert_eq!(node.label(), Some("Could not register the login item"));
    }

    #[gpui::test]
    fn the_switch_waits_for_the_system_and_then_shows_its_state(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.state().login_enabled = true;
        let (rig, cx) = rig(fake, &[], cx);
        assert!(!rig.ready_at_start, "no input before the system answered");

        cx.run_until_parked();

        assert!(rig.ready(cx));
        assert!(rig.on(cx), "the system has launch at login on");
    }

    #[gpui::test]
    fn an_unreadable_state_shows_off_and_stays_usable(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("LoginItem::is_enabled");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();
        assert!(rig.ready(cx));
        assert!(!rig.on(cx));

        click(cx, "general-launch-at-login");
        cx.run_until_parked();

        assert!(rig.on(cx));
        assert!(rig.fake.state().login_enabled);
    }

    #[gpui::test]
    fn turning_it_on_shows_at_once_and_reaches_the_system(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        assert_eq!(
            rig.change(true, cx),
            (true, false),
            "shown at once, and no input until the system answers"
        );
        cx.run_until_parked();

        assert!(rig.on(cx));
        assert!(rig.ready(cx));
        assert!(rig.fake.state().login_enabled);
        assert_eq!(rig.error(cx), None);
    }

    #[gpui::test]
    fn turning_it_off_reaches_the_system(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.state().login_enabled = true;
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();

        click(cx, "general-launch-at-login");
        cx.run_until_parked();

        assert!(!rig.on(cx));
        assert!(!rig.fake.state().login_enabled);
    }

    #[gpui::test]
    fn a_refused_turn_on_goes_back_and_says_why(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("LoginItem::set_enabled");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();

        assert_eq!(rig.change(true, cx), (true, false));
        cx.run_until_parked();

        assert!(!rig.on(cx), "back to what the system has");
        assert!(rig.ready(cx));
        let error = rig.error(cx).expect("the refusal is shown");
        assert!(
            error.starts_with("Launch at login could not be changed"),
            "{error}"
        );
        assert!(cx.debug_bounds("general-launch-error").is_some());
    }

    #[gpui::test]
    fn a_refused_turn_off_goes_back_to_on(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.state().login_enabled = true;
        fake.fail("LoginItem::set_enabled");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();

        assert_eq!(rig.change(false, cx), (false, false));
        cx.run_until_parked();

        assert!(rig.on(cx));
        assert!(rig.fake.state().login_enabled);
    }

    #[gpui::test]
    fn the_next_change_clears_the_refusal(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("LoginItem::set_enabled");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();
        click(cx, "general-launch-at-login");
        cx.run_until_parked();
        assert!(rig.error(cx).is_some());

        rig.fake.state().failing.clear();
        click(cx, "general-launch-at-login");
        cx.run_until_parked();

        assert_eq!(rig.error(cx), None);
        assert!(rig.on(cx));
    }

    #[gpui::test]
    fn a_second_click_while_the_system_answers_changes_nothing(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        rig.change(true, cx);
        rig.change(false, cx);
        cx.run_until_parked();

        assert_eq!(rig.set_logins(), 1);
        assert!(rig.on(cx));
    }

    // =========================================================
    // Settings switches
    // =========================================================

    #[gpui::test]
    fn automatic_checks_are_off_until_the_user_answers(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        click(cx, "general-automatic-checks");
        settle(cx);

        assert_eq!(
            rig.settings.stored("updates.automaticChecks"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn automatic_checks_turn_off_by_a_stored_false(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[("updates.automaticChecks", json!(true))], cx);
        cx.run_until_parked();

        click(cx, "general-automatic-checks");
        settle(cx);

        assert_eq!(
            rig.settings.stored("updates.automaticChecks"),
            Some(json!(false))
        );
    }

    #[gpui::test]
    fn show_in_dock_is_off_until_the_user_asks(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        click(cx, "general-show-in-dock");
        settle(cx);

        assert_eq!(rig.settings.stored("showInDock"), Some(json!(true)));
    }

    #[gpui::test]
    fn show_in_dock_turns_off_by_a_stored_true(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[("showInDock", json!(true))], cx);
        cx.run_until_parked();

        click(cx, "general-show-in-dock");
        settle(cx);

        assert_eq!(rig.settings.stored("showInDock"), Some(json!(false)));
    }

    #[gpui::test]
    fn the_pages_dock_switch_activates_the_app_when_it_turns_on(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        let settings = cx.update(|_, cx| rig.page.read(cx).services.settings.clone());
        cx.update(|_, cx| crate::dock::start(rig.fake.main_thread().window, settings, cx));
        let before = crate::shell::present::activations();

        click(cx, "general-show-in-dock");
        settle(cx);

        assert_eq!(
            crate::shell::present::activations(),
            before + 1,
            "the user turned the switch on in the window"
        );
    }

    #[gpui::test]
    fn escape_clears_the_search_until_a_stored_mode_says_otherwise(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).escape_mode(cx)),
            EscapeMode::Clear
        );

        let (rig, cx) = self::rig(Fake::new(), &[("launcher.escape", json!("close"))], cx);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).escape_mode(cx)),
            EscapeMode::Close
        );
    }

    #[gpui::test]
    fn destructive_actions_run_without_asking_until_the_switch_turns_it_on(
        cx: &mut TestAppContext,
    ) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        click(cx, "general-confirm-destructive");
        settle(cx);

        assert_eq!(
            rig.settings.stored("launcher.confirmDestructive"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn the_confirm_switch_turns_off_by_a_stored_true(cx: &mut TestAppContext) {
        let (rig, cx) = rig(
            Fake::new(),
            &[("launcher.confirmDestructive", json!(true))],
            cx,
        );
        cx.run_until_parked();

        click(cx, "general-confirm-destructive");
        settle(cx);

        assert_eq!(
            rig.settings.stored("launcher.confirmDestructive"),
            Some(json!(false))
        );
    }

    #[gpui::test]
    fn choosing_an_escape_mode_writes_the_key(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        // Clear, Step back, Close: the second.
        click(cx, "segment-1");
        settle(cx);

        assert_eq!(
            rig.settings.stored("launcher.escape"),
            Some(json!("prefix"))
        );
    }

    #[gpui::test]
    fn the_escape_description_follows_the_choice(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        let description = |rig: &Rig, cx: &mut VisualTestContext| {
            cx.update(|_, cx| rig.page.read(cx).escape_description(cx))
        };
        assert_eq!(
            description(&rig, cx),
            escape_texts(EscapeMode::Clear).description
        );

        click(cx, "segment-2");
        settle(cx);

        assert_eq!(
            description(&rig, cx),
            escape_texts(EscapeMode::Close).description
        );
    }

    #[test]
    fn the_escape_texts_read_as_the_page_offers_them() {
        let texts: Vec<(&str, &str, &str)> = EscapeMode::ALL
            .into_iter()
            .map(escape_texts)
            .map(|texts| (texts.segment, texts.spoken, texts.description))
            .collect();
        assert_eq!(
            texts,
            [
                (
                    "Clear",
                    "Clear the search field, then close",
                    "Escape empties the search field. With an empty field it closes the \
                     launcher, or goes back from a view that a result or another view \
                     opened. Example: =2+2 \u{2192} (empty) \u{2192} closed",
                ),
                (
                    "Step back",
                    "Step back through the text after a prefix, then the prefix, then close",
                    "Escape removes what you typed after a prefix, then the prefix, then \
                     closes, or goes back from a view that a result or another view \
                     opened. Example: =2+2 \u{2192} = \u{2192} (empty) \u{2192} closed",
                ),
                (
                    "Close",
                    "Close the launcher right away",
                    "Escape closes the launcher right away, whatever you typed.",
                ),
            ]
        );
    }

    #[test]
    fn each_spoken_escape_name_begins_with_the_word_on_its_segment() {
        for mode in EscapeMode::ALL {
            let texts = escape_texts(mode);
            assert!(texts.spoken.starts_with(texts.segment), "{mode:?}");
        }
    }

    #[gpui::test]
    fn the_launcher_section_sits_between_the_shortcut_and_the_updates(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        let dock = cx
            .debug_bounds("general-show-in-dock")
            .expect("the dock switch");
        let escape = cx
            .debug_bounds("general-escape-mode")
            .expect("the escape select");
        let updates = cx
            .debug_bounds("general-automatic-checks")
            .expect("the updates switch");
        assert!(dock.bottom() <= escape.top());
        assert!(escape.bottom() <= updates.top());
    }

    #[gpui::test]
    fn the_dock_switch_sits_under_launch_at_login(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        let login = cx
            .debug_bounds("general-launch-at-login")
            .expect("the login switch");
        let dock = cx
            .debug_bounds("general-show-in-dock")
            .expect("the dock switch");
        assert!(login.bottom() <= dock.top());
    }

    // =========================================================
    // Actions and footer
    // =========================================================

    #[gpui::test]
    fn the_buttons_call_the_host(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        click(cx, "general-show-welcome");
        click(cx, "general-check-updates");

        assert_eq!(*rig.host.calls.borrow(), ["welcome", "check"]);
    }

    #[gpui::test]
    fn the_emblem_link_opens_the_website(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        click(cx, "general-emblem");

        assert!(
            rig.fake
                .calls()
                .contains(&"Opener::open_url https://torchsnap.app/".to_owned())
        );
    }

    /// A fake whose resource directory holds `ACKNOWLEDGEMENTS.txt`.
    fn fake_with_acknowledgements(dir: &std::path::Path) -> Fake {
        std::fs::write(dir.join("ACKNOWLEDGEMENTS.txt"), "notices").expect("create the file");
        let fake = Fake::new();
        fake.state().resource_dir = Some(dir.to_owned());
        fake
    }

    #[gpui::test]
    fn the_acknowledgements_link_opens_the_shipped_file(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
        cx.run_until_parked();

        click(cx, "general-acknowledgements");

        let opened = format!(
            "Opener::open_path {}",
            dir.path().join("ACKNOWLEDGEMENTS.txt").display()
        );
        assert!(rig.fake.calls().contains(&opened), "{:?}", rig.fake.calls());
    }

    /// The page with `ACKNOWLEDGEMENTS.txt` present and `opener` in place
    /// of the platform fake's.
    fn acknowledgements_over<'a>(
        dir: &std::path::Path,
        opener: Arc<dyn torchsnap_platform::Opener>,
        cx: &'a mut TestAppContext,
    ) -> &'a mut VisualTestContext {
        let fake = fake_with_acknowledgements(dir);
        let mut platform = fake.platform();
        platform.opener = opener;
        let (_rig, cx) = rig_over(fake, platform, true, &[], cx);
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    async fn the_acknowledgements_reach_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
        use crate::test_support::probe_opener::ProbeOpener;
        use futures::StreamExt as _;
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().expect("tempdir");
        let (probe, mut seen) = ProbeOpener::new(false);
        let cx = acknowledgements_over(dir.path(), probe, cx);

        click(cx, "general-acknowledgements");
        let thread = seen.next().await.expect("the opener ran");
        cx.run_until_parked();

        assert_ne!(thread, std::thread::current().id());
    }

    #[gpui::test]
    async fn a_panicking_opener_leaves_the_page_usable(cx: &mut TestAppContext) {
        use crate::test_support::probe_opener::ProbeOpener;
        use futures::StreamExt as _;
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().expect("tempdir");
        let (probe, mut seen) = ProbeOpener::new(true);
        let cx = acknowledgements_over(dir.path(), probe, cx);

        click(cx, "general-acknowledgements");
        seen.next().await.expect("the opener ran");
        cx.run_until_parked();

        assert!(cx.debug_bounds("general-acknowledgements").is_some());
    }

    #[gpui::test]
    fn without_a_file_to_open_the_about_section_is_left_out(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        assert!(cx.debug_bounds("general-about").is_none());
        assert!(cx.debug_bounds("general-acknowledgements").is_none());
        assert!(
            cx.debug_bounds("general-emblem").is_some(),
            "the website link stays"
        );
        assert!(
            !rig.fake
                .calls()
                .iter()
                .any(|call| call.starts_with("Opener::open_path"))
        );
    }

    #[gpui::test]
    fn a_failing_opener_for_the_acknowledgements_is_logged_and_the_page_stays(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let fake = fake_with_acknowledgements(dir.path());
        fake.fail("Opener::open_path");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();

        click(cx, "general-acknowledgements");

        assert!(cx.debug_bounds("general-acknowledgements").is_some());
        assert!(
            rig.fake
                .calls()
                .iter()
                .any(|call| call.starts_with("Opener::open_path"))
        );
    }

    #[gpui::test]
    fn a_failing_opener_is_logged_and_the_page_stays(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("Opener::open_url");
        let (rig, cx) = rig(fake, &[], cx);
        cx.run_until_parked();

        click(cx, "general-emblem");

        assert!(cx.debug_bounds("general-emblem").is_some());
        assert!(
            rig.fake
                .calls()
                .iter()
                .any(|call| call.starts_with("Opener::open_url"))
        );
    }

    #[gpui::test]
    fn the_build_line_names_version_and_hash(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| rig.page.read(cx).build_line()),
            Some("Build: v0.16.0 (abc1234)".to_owned())
        );
    }

    #[gpui::test]
    fn the_build_line_is_a_label_node_below_its_element(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("general-build-line").is_some());
        let line = cx
            .update(|_, cx| rig.page.read(cx).build_line())
            .expect("the host reports a build");
        let node = build_line_text(line);
        assert_eq!(Element::a11y_role(&node), Some(Role::Label));
        let mut accessible = Node::new(Role::Label);
        Element::write_a11y_info(&node, &mut accessible);
        assert_eq!(accessible.value(), Some("Build: v0.16.0 (abc1234)"));
        assert_eq!(
            node.id(),
            Some(&ElementId::from((
                ElementId::from("general-build-line"),
                "text"
            )))
        );
    }

    #[test]
    fn the_app_host_reports_the_hash_of_the_build() {
        let info = AppHost.build_info().expect("the app knows its build");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.git_hash, env!("TORCHSNAP_GIT_HASH"));
        assert_ne!(info.git_hash, "gpui", "the placeholder is gone");
    }

    #[gpui::test]
    fn the_app_host_starts_a_manual_update_check(cx: &mut TestAppContext) {
        let update = FakeUpdate::new(Phase::Idle);
        cx.update(|cx| {
            install_model(&update, cx);
            AppHost.check_for_updates(cx);
        });
        cx.run_until_parked();
        assert_eq!(update.calls(), ["check Manual"]);
    }

    #[gpui::test]
    fn the_app_host_opens_the_welcome_window_through_the_registry(cx: &mut TestAppContext) {
        let requests = Rc::new(RefCell::new(Vec::new()));
        let seen = requests.clone();
        cx.update(|cx| {
            registry::register_opener(
                WindowId::Welcome,
                move |request, _| {
                    seen.borrow_mut().push(request);
                    Ok(())
                },
                cx,
            );
            AppHost.show_welcome(cx);
        });
        assert_eq!(*requests.borrow(), [OpenRequest::Welcome]);
    }

    #[gpui::test]
    fn the_app_host_survives_a_welcome_window_that_is_not_registered(cx: &mut TestAppContext) {
        cx.update(|cx| AppHost.show_welcome(cx));
    }

    #[gpui::test]
    fn the_app_host_survives_a_check_without_an_update_model(cx: &mut TestAppContext) {
        cx.update(|cx| AppHost.check_for_updates(cx));
    }

    #[gpui::test]
    fn without_build_info_no_line_shows(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        rig.host.info.set(None);
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| rig.page.read(cx).build_line()), None);
    }

    // =========================================================
    // Tab order
    // =========================================================

    #[gpui::test]
    fn tab_visits_every_control_in_page_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        let forward = tab_order(cx, true);
        let mut backward = tab_order(cx, false);
        backward.reverse();

        // Launch at login, Show in Dock, the shortcut recorder, the confirm
        // switch, the Escape control, automatic checks, Show Welcome, Check
        // for Updates, the emblem link.
        assert_eq!(forward.len(), 9);
        assert_eq!(forward, backward);
    }

    #[gpui::test]
    fn the_open_button_and_then_the_emblem_close_the_tab_order(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
        cx.run_until_parked();

        let order = tab_order(cx, true);
        let (open, emblem) = cx.update(|_, cx| {
            let page = rig.page.read(cx);
            (
                page.open_focus.clone(),
                page.emblem.read(cx).focus_handle().clone(),
            )
        });
        assert_eq!(order.len(), 10);
        assert_eq!(order[8], open, "Open follows Check for Updates");
        assert_eq!(order[9], emblem, "the emblem comes last");
    }

    #[gpui::test]
    fn the_about_section_sits_between_the_updates_and_the_footer(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (_rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
        cx.run_until_parked();

        let updates = cx
            .debug_bounds("general-check-updates")
            .expect("the updates buttons");
        let about = cx.debug_bounds("general-about").expect("about section");
        let emblem = cx.debug_bounds("general-emblem").expect("emblem");
        assert!(updates.bottom() <= about.top());
        assert!(about.bottom() <= emblem.top());
    }

    #[test]
    fn the_open_button_is_named_for_what_it_opens() {
        assert_eq!(ACKNOWLEDGEMENTS_OPEN, "Open acknowledgements");
    }

    #[gpui::test]
    fn the_launch_switch_leaves_the_tab_order_while_the_system_answers(cx: &mut TestAppContext) {
        let (rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();
        rig.change(true, cx);
        assert_eq!(tab_order(cx, true).len(), 8);
    }

    #[gpui::test]
    fn the_page_no_longer_has_the_developer_switches(cx: &mut TestAppContext) {
        let (_rig, cx) = rig(Fake::new(), &[], cx);
        cx.run_until_parked();

        assert!(cx.debug_bounds("general-control-api").is_none());
        assert!(cx.debug_bounds("general-dev-console").is_none());
    }
}
