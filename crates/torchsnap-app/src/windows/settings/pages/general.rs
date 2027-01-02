// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The General page: launch at login, Show in Dock, the launcher shortcut,
//! what Escape does in the launcher, updates, and the About section with
//! the acknowledgements and the Quit button. Below them is the emblem, which
//! links to torchsnap.app, with the build line.
//!
//! Launch at login lives in the operating system, not in `settings.json`,
//! so the page reads it from the platform and shows what it read. A change
//! shows at once and is taken back if the system refuses it. Every other
//! switch writes its key through `SettingsModel`.
//!
//! The Startup rows show only where the platform has the feature behind
//! them (`Features`), and the section goes when neither row is left.
//! Where the app registers no global shortcut, the shortcut section
//! explains the desktop's shortcut in place of the recorder.
//!
//! What belongs to other parts of the app (build info, Check for Updates,
//! Show Welcome, Quit) goes through [`GeneralHost`], which tests and
//! screenshots replace with a host of their own.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Stateful, Styled as _,
    Subscription, Text, Window, div, px,
};
use torchsnap_base::settings::keys::{
    ConfirmDestructive, EscapeMode, GlobalShortcut, LauncherEscape, SettingKey as _, ShowInDock,
    UpdatesAutomaticChecks,
};
use torchsnap_control::host::BuildInfo;
use torchsnap_platform::{Features, MainThreadPlatform, ResourceName, Resources};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::Button;
use torchsnap_ui::controls::segmented_control::{SegmentOption, SegmentedControl};
use torchsnap_ui::controls::shortcut_recorder::KeySource;
use torchsnap_ui::layout::SwitchRow;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::app::app_state::{self, AppState};
use crate::app::tray::QUIT_LABEL;
use crate::components::shortcut_section::{DESKTOP_SHORTCUT, ShortcutSection, ShortcutSpec};
use crate::models::login_item::LoginItemModel;
use crate::models::settings::SettingsModel;
use crate::models::shortcuts;
use crate::models::shortcuts::ShortcutsModel;
use crate::services::key_source::PlatformKeySource;
use crate::services::opener_jobs::OpenerJobs;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::windows::settings::components::page_frame::SettingsPage;

use super::super::Settings;
use crate::windows::settings::components::emblem::EmblemLink;

/// The About section's description of the acknowledgements.
const ACKNOWLEDGEMENTS_DESCRIPTION: &str = "The licences of the software Torchsnap is built from.";

/// The name of the Open button for assistive technology: the row's label
/// and description are not part of the button.
const ACKNOWLEDGEMENTS_OPEN: &str = "Open acknowledgements";

/// Under the row that quits Torchsnap.
const QUIT_DESCRIPTION: &str = "Ends Torchsnap until you start it again.";

/// The name of the shortcut row, the recorder's or the explanation's.
const SHORTCUT_LABEL: &str = "Global shortcut";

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

/// The page's calls into other parts of the app.
pub trait GeneralHost {
    /// The version and git hash for the build line; `None` hides it.
    fn build_info(&self) -> Option<BuildInfo>;
    /// Starts a manual update check.
    fn check_for_updates(&self, cx: &mut App);
    /// Opens the welcome window.
    fn show_welcome(&self, cx: &mut App);
    /// Quits Torchsnap.
    fn quit(&self, cx: &mut App);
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
        crate::app::update::check_for_updates(cx);
    }

    fn show_welcome(&self, cx: &mut App) {
        if let Err(error) = registry::open(OpenRequest::Welcome, cx) {
            log::warn!(reason:? = error; "Could not open the welcome window: {error:?}");
        }
    }

    fn quit(&self, cx: &mut App) {
        app_state::quit(cx);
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
    pub features: Features,
    /// `None` where the platform has no login item, which then is never
    /// read: the read would fail and log an error each time the page
    /// opens.
    pub login: Option<Entity<LoginItemModel>>,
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
        let features = platform.features;
        let login_item = platform.login_item;
        let opener = OpenerJobs::new(platform.opener, cx);
        let shortcuts = shortcuts::model(cx);
        Self {
            features,
            login: features
                .login_item
                .then(|| cx.new(|cx| LoginItemModel::new(login_item, cx))),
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
    /// The recorder, `None` where the app registers no global shortcut.
    shortcut: Option<Entity<ShortcutSection>>,
    emblem: Entity<EmblemLink>,
    /// The focus handle of the About section's Open button, which the
    /// page owns so a test finds it in the tab order.
    open_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl General {
    pub fn new(services: Services, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shortcut = services.features.global_shortcut.then(|| {
            cx.new(|cx| {
                ShortcutSection::new(
                    ShortcutSpec {
                        id: "general-shortcut".into(),
                        label: SHORTCUT_LABEL.into(),
                        show_label: true,
                        settings_key: GlobalShortcut::KEY.to_owned(),
                    },
                    services.keys.clone(),
                    services.settings.clone(),
                    services.shortcuts.clone(),
                    window,
                    cx,
                )
            })
        });
        let emblem = {
            let opener = services.opener.clone();
            cx.new(|cx| EmblemLink::new(opener, cx))
        };
        let open_focus = cx.focus_handle();
        let mut subscriptions = vec![cx.observe(&services.settings, |_, _, cx| cx.notify())];
        if let Some(login) = &services.login {
            subscriptions.push(cx.observe(login, |_, _, cx| cx.notify()));
        }
        Self {
            services,
            shortcut,
            emblem,
            open_focus,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the launch-at-login switch shows on.
    pub fn launch_at_login(&self, cx: &App) -> bool {
        self.services
            .login
            .as_ref()
            .is_some_and(|login| login.read(cx).shown())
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
        self.services
            .login
            .as_ref()
            .is_some_and(|login| login.read(cx).ready())
    }

    /// Why the last change of launch at login did not happen.
    pub fn login_error(&self, cx: &App) -> Option<String> {
        self.services
            .login
            .as_ref()?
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

        let login_row = self.services.login.clone().map(|login| {
            let launch = self.launch_at_login(cx);
            let ready = self.login_ready(cx);
            SwitchRow::new(
                "general-launch-row",
                "general-launch-switch",
                "Launch at login",
                launch,
            )
            .selector("general-launch-at-login")
            .disabled(!ready)
            .on_change(move |enabled, _, cx| {
                login.update(cx, |login, cx| login.set(enabled, cx));
            })
        });
        // The Dock icon follows the key at once (`dock.rs` observes the
        // settings model), so the page only writes it.
        let dock_row = self.services.features.dock.then(|| {
            let in_dock = settings.read(cx).get::<ShowInDock>();
            let settings = settings.clone();
            SwitchRow::new(
                "general-dock-row",
                "general-dock-switch",
                "Show in Dock",
                in_dock,
            )
            .description(DOCK_DESCRIPTION)
            .selector("general-show-in-dock")
            .on_change(move |enabled, _, cx| {
                crate::app::dock::choose_show_in_dock(&settings, enabled, cx);
            })
        });
        let has_startup_row = login_row.is_some() || dock_row.is_some();
        let login_error = self.login_error(cx).map(|error| {
            login_error_line(&error)
                .debug_selector(|| "general-launch-error".to_owned())
                .text_scale_size(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.danger_text)
        });
        let startup = has_startup_row.then(|| {
            let section = Section::new("general-startup")
                .title("Startup")
                .children(login_row)
                .children(dock_row)
                .children(login_error);
            selectable("general-startup", section)
        });

        // =====================================================
        // Shortcut
        // =====================================================

        let shortcut = Section::new("general-shortcut-section").child(match &self.shortcut {
            Some(recorder) => recorder.clone().into_any_element(),
            None => selectable(
                "general-desktop-shortcut",
                Row::new("general-desktop-shortcut-row", SHORTCUT_LABEL)
                    .description(DESKTOP_SHORTCUT),
            )
            .into_any_element(),
        });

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
        let confirm_row = SwitchRow::new(
            "general-confirm-row",
            "general-confirm-switch",
            "Confirm destructive actions",
            confirms,
        )
        .description(CONFIRM_DESCRIPTION)
        .selector("general-confirm-destructive")
        .on_change(move |enabled, _, cx| write_confirms(enabled, cx));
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
        let automatic_row = SwitchRow::new(
            "general-automatic-row",
            "general-automatic-switch",
            "Check for updates automatically",
            automatic,
        )
        .description(PRIVACY)
        .selector("general-automatic-checks")
        .on_change(move |enabled, _, cx| write_automatic(enabled, cx));
        let buttons = h_flex()
            .justify_end()
            .gap(px(8.))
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
        let acknowledgements = self.acknowledgements().map(|_| {
            let open_acknowledgements = {
                let page = page.clone();
                move |_: &mut Window, cx: &mut App| {
                    page.update(cx, |page, cx| page.open_acknowledgements(cx));
                }
            };
            Row::new("general-acknowledgements-row", "Acknowledgements")
                .description(ACKNOWLEDGEMENTS_DESCRIPTION)
                .control(selectable(
                    "general-acknowledgements",
                    Button::new("general-acknowledgements-open", "Open")
                        .aria_label(ACKNOWLEDGEMENTS_OPEN)
                        .kind(ButtonKind::Outline)
                        .small()
                        .track_focus(&self.open_focus)
                        .on_click(open_acknowledgements),
                ))
        });

        // On Linux there is no tray icon to quit from, and the launcher
        // entry goes with the gadget that brings it.
        let host = self.services.host.clone();
        let quit = Row::new("general-quit-row", QUIT_LABEL)
            .description(QUIT_DESCRIPTION)
            .control(selectable(
                "general-quit",
                Button::new("general-quit-button", "Quit")
                    .aria_label(QUIT_LABEL)
                    .kind(ButtonKind::Outline)
                    .small()
                    .on_click(move |_, cx| host.quit(cx)),
            ));
        let about = Section::new("general-about")
            .title("About")
            .children(acknowledgements)
            .child(quit);

        // =====================================================
        // Footer
        // =====================================================

        let footer = v_flex()
            .items_end()
            .gap(px(4.))
            .pt(px(8.))
            .child(self.emblem.clone())
            .children(self.build_line().map(|line| {
                div()
                    .id("general-build-line")
                    .debug_selector(|| "general-build-line".into())
                    .text_scale_size(TextSize::Xs, &torchsnap_ui::theme::metrics(cx))
                    .text_color(palette.text_muted)
                    .child(build_line_text(line))
            }));

        SettingsPage::new("page-title-General", "General")
            .children(startup)
            .child(shortcut)
            .child(launcher)
            .child(updates)
            .child(selectable("general-about", about))
            .child(footer)
    }
}

#[cfg(test)]
#[path = "general_tests.rs"]
mod tests;
