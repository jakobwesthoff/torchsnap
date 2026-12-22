// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Settings pictures of the docs site: the whole Settings window in a
//! macOS frame, showing one page, light and dark.
//!
//! The gadgets are the ones of the repository. Their names, versions,
//! permissions and settings pages come from the manifests under
//! `gadgets/` and from the native gadgets' own metadata, through the same
//! `describe` the app lists its gadgets with, so a picture follows the
//! gadgets when they change. What a machine would add (the usage
//! statistics, the cache of website metadata, the numbers a gadget counts)
//! is invented here and carries no data of one.
//!
//! The window is as tall as its page needs: a picture that cut the page
//! off at the bottom would show a window that scrolls.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle};
use gpui::{px, size};
use image::RgbaImage;
use serde_json::{Value, json};
use torchsnap_control::host::BuildInfo;
use torchsnap_gadget_runtime::manifest::GadgetId;
use torchsnap_gadget_services::host_api::clipboard::ClipFormat;
use torchsnap_install::InstallRequestView;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;

use super::super::pages::developer;
use super::super::pages::gadgets::StartOpenPermissions;
use super::super::pages::general::{self, GeneralHost};
use super::super::{Settings, WINDOW_SIZE, keys};
use super::{FixedLogFile, page_overflow};
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::test_support::docs_window::{TrafficLights, write_framed_samples};
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::ids::gid;
use crate::test_support::install::{FakeInstall, install_model};
use crate::test_support::maintenance::{MaintenanceStores, install_seeded};
use crate::test_support::repository_gadgets::{
    described_gadgets, first_start_settings, installs_on_restart,
};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;
use crate::windows::settings::page_view::{StatLine, stats_tree};

// =========================================================
// Which gadgets the pictures show
// =========================================================

/// The gadgets a user installed in the pictures that show a finished
/// install.
const INSTALLED_BY_THE_USER: [&str; 1] = ["app-torchsnap-zerotier"];

// =========================================================
// What the pages count
// =========================================================

fn fact(label: &str, value: &str) -> StatLine {
    StatLine {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

/// The rows the calculator's `stats` item answers with.
pub(super) fn calculator_stats(gadgets: &FakeGadgets) {
    gadgets.script_stats(
        "app-torchsnap-calculator",
        "stats",
        Ok(stats_tree(&[fact("History entries", "128")])),
    );
}

/// The rows the bangs gadget's `stats` item answers with after its list
/// was downloaded.
pub(super) fn bangs_stats(gadgets: &FakeGadgets) {
    gadgets.script_stats(
        "app-torchsnap-bangs",
        "stats",
        Ok(stats_tree(&[
            fact("Total bangs", "14,215"),
            fact("Unique services", "12,873"),
            fact("Source", "Downloaded from DuckDuckGo"),
            fact("Imported", "2026-11-30 09:14"),
        ])),
    );
}

/// The statistics block the clipboard gadget answers with for a history
/// of mostly text.
pub(super) fn clipboard_stats(fake: &FakeGadgets) {
    fake.script_stats(
        torchsnap_builtin_gadgets::clipboard::metadata().id,
        "stats",
        Ok(torchsnap_builtin_gadgets::clipboard::statistics_block(
            312,
            &[
                (ClipFormat::Text, 241),
                (ClipFormat::Image, 43),
                (ClipFormat::Files, 21),
                (ClipFormat::Html, 7),
            ],
            58 * 1024 * 1024 + 614 * 1024,
        )),
    );
}

/// The dictionary's status view with a word list installed.
pub(super) fn dictionary_installed(gadgets: &FakeGadgets) {
    super::dictionary::show_status(gadgets, super::dictionary::State::Installed);
}

/// The moment the maintenance model takes for now, in milliseconds.
const NOW_MS: i64 = 1_796_000_000_000;

fn now() -> i64 {
    NOW_MS
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The gadgets of the launcher's history in the Frecency picture, with the
/// events each one has and the distinct items those events chose.
const USAGE: [(&str, u32, u32); 7] = [
    ("app-torchsnap-launcher", 38, 11),
    ("app-torchsnap-calculator", 17, 8),
    ("app-torchsnap-emoji-picker", 14, 6),
    ("app-torchsnap-system-commands", 9, 4),
    ("app-torchsnap-bangs", 6, 3),
    ("app-torchsnap-system-preferences", 5, 3),
    ("app-torchsnap-open-url", 3, 2),
];

/// The oldest event of the history, in days before [`NOW_MS`].
const OLDEST_EVENT_DAYS: i64 = 11;

/// Fills the stores the Frecency and Website Metadata pages read: the
/// events of [`USAGE`], spread over the days up to [`OLDEST_EVENT_DAYS`],
/// and a cache of 46 domains whose favicons take about 190 KB.
pub(super) fn usage_history(stores: &MaintenanceStores) {
    for (gadget, events, items) in USAGE {
        for event in 0..events {
            let age_days = i64::from(event) % (OLDEST_EVENT_DAYS + 1);
            // The store keeps one event per gadget, item and millisecond.
            let timestamp = NOW_MS - age_days * DAY_MS - i64::from(event);
            stores.add_event(gadget, &format!("{gadget}:{}", event % items), timestamp);
        }
    }
    stores.add_domains(46);
    stores.add_favicon(190 * 1024);
}

// =========================================================
// The window
// =========================================================

/// The build line of the picture's About section.
struct DocsBuild;

impl GeneralHost for DocsBuild {
    fn build_info(&self) -> Option<BuildInfo> {
        Some(BuildInfo {
            version: "0.17.0",
            git_hash: "abc1234",
        })
    }

    fn check_for_updates(&self, _: &mut App) {}

    fn show_welcome(&self, _: &mut App) {}
}

/// One picture of the docs site: the Settings window on `section`.
#[derive(Clone, Copy)]
pub(super) struct DocsWindow {
    pub section: &'static str,
    /// The window's width in points.
    pub width: f32,
    /// The gadgets a user installed that have started.
    pub user_gadgets: &'static [&'static str],
    /// The gadgets that install when the app restarts.
    pub on_restart: &'static [&'static str],
    /// The gadgets whose permission list shows open.
    pub open_permissions: &'static [&'static str],
    /// The settings the user changed from their defaults.
    pub stored: fn() -> Vec<(&'static str, Value)>,
    /// What the gadgets' statistics items answer.
    pub gadget_stats: fn(&FakeGadgets),
    /// What the open settings page's gadget view draws, once the page opened.
    pub settings_view: fn(&FakeGadgets),
    /// What the host's own history and cache hold.
    pub history: fn(&MaintenanceStores),
    /// The gadget file whose review lies over the page, if one is open.
    pub review: Option<fn() -> InstallRequestView>,
}

fn nothing_stored() -> Vec<(&'static str, Value)> {
    Vec::new()
}

fn no_gadget_stats(_: &FakeGadgets) {}

fn no_settings_view(_: &FakeGadgets) {}

fn no_history(_: &MaintenanceStores) {}

impl DocsWindow {
    /// The window on `section` with the gadgets of a finished install and
    /// no other change.
    pub(super) const fn page(section: &'static str) -> Self {
        Self {
            section,
            width: WINDOW_SIZE.0,
            user_gadgets: &INSTALLED_BY_THE_USER,
            on_restart: &[],
            open_permissions: &[],
            stored: nothing_stored,
            gadget_stats: no_gadget_stats,
            settings_view: no_settings_view,
            history: no_history,
            review: None,
        }
    }
}

/// The width of the pictures of the Gadgets page: wide enough that no
/// description is cut off with an ellipsis.
pub(super) const GADGET_LIST_WIDTH: f32 = 1000.0;

/// The settings of a user who has set the app up: the default shortcut,
/// the daily update check and the confirmation of destructive commands.
pub(super) fn set_up_by_the_user() -> Vec<(&'static str, Value)> {
    vec![
        ("global_shortcut", json!("Super+Shift+Space")),
        ("updates.automatic_checks", json!(true)),
        ("launcher.confirm_destructive", json!(true)),
    ]
}

/// The smallest height a picture has: the sidebar lists the nine gadgets
/// with room to spare, so it shows no scroll bar.
const MINIMUM_HEIGHT: f32 = 700.0;

/// Draws `window` once at `height` points. Returns the picture and how
/// many points the page is taller than the window.
fn render(appearance: WindowAppearance, window: DocsWindow, height: f32) -> (RgbaImage, f32) {
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    let overflow = Rc::new(Cell::new(f32::NAN));
    let measured = Rc::clone(&overflow);
    let fake_gadgets = FakeGadgets::new(described_gadgets(window.user_gadgets));
    let script = fake_gadgets.clone();

    let image = capture(Scene::new(
        size(px(window.width), px(height)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            install_world(window, fake_gadgets, resources_path, cx);
        },
        move |win: &mut Window, cx: &mut App| {
            let gadgets = super::super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(window.section.to_owned()), gadgets, win, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Settings>| {
            cx.run_until_parked();
            (window.settings_view)(&script);
            cx.run_until_parked();
            measured.set(page_overflow(cx, handle));
        },
    ));
    (image, overflow.get())
}

/// The app state over fakes holding what `window` describes.
fn install_world(
    window: DocsWindow,
    fake_gadgets: Arc<FakeGadgets>,
    resources: std::path::PathBuf,
    cx: &mut App,
) {
    let stored = first_start_settings(window.user_gadgets)
        .into_iter()
        .chain((window.stored)());
    let settings = settings_model(FakeSettings::new(stored), cx);
    (window.gadget_stats)(&fake_gadgets);
    let brand_icon = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../gadgets/app-torchsnap-zerotier/assets/icon.svg");
    fake_gadgets.script_icon(
        "app-torchsnap-zerotier",
        std::fs::read(brand_icon).expect("the ZeroTier icon reads"),
    );
    let gadgets = gadgets_model(fake_gadgets, settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let fake = Fake::new();
    fake.state().resource_dir = Some(resources);
    fake.state().login_enabled = true;
    let mut state = AppState::new(fake.platform());
    state.models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
    cx.set_global(state);
    general::install_host(Rc::new(DocsBuild), cx);
    developer::install_host(Rc::new(FixedLogFile), cx);
    crate::shortcuts::init(FakeShortcuts::new([]), cx);
    let stores = MaintenanceStores::new();
    (window.history)(&stores);
    install_seeded(stores, now, cx);
    crate::test_support::app::on_test_executor(cx);
    cx.set_global(StartOpenPermissions(
        window
            .open_permissions
            .iter()
            .map(|id| gid(id))
            .collect::<HashSet<GadgetId>>(),
    ));
    let pending = window
        .on_restart
        .iter()
        .map(|id| (*id, installs_on_restart(id)));
    let requests = window.review.map(|review| review()).into_iter().collect();
    let install = FakeInstall::new(requests, pending);
    crate::install::provide(install_model(install, cx), cx);
}

/// Calls `render` with growing heights until the page fits the window, and
/// returns what it drew at the first height that does. Each draw reports
/// how many points the page overflowed by, and the next height adds them.
fn fit<T>(start: f32, mut render: impl FnMut(f32) -> (T, f32)) -> T {
    const MOST_DRAWS: usize = 4;
    let mut height = start;
    let mut last_drawn = start;
    for _ in 0..MOST_DRAWS {
        let (drawn, overflow) = render(height);
        if overflow <= 0.0 {
            return drawn;
        }
        last_drawn = height;
        height += overflow.ceil();
    }
    panic!("the page still scrolls at {last_drawn} points after {MOST_DRAWS} draws");
}

/// The window of `window` in `appearance`, tall enough for its page.
pub(super) fn docs_window(appearance: WindowAppearance, window: DocsWindow) -> RgbaImage {
    fit(MINIMUM_HEIGHT, |height| render(appearance, window, height))
}

/// Writes the pictures of the docs site's `name` into the gallery's `site`
/// folder: the window of `window` in a macOS frame, light and dark.
pub(super) fn write_site(name: &str, window: DocsWindow) {
    let (x, y) = super::super::window::TRAFFIC_LIGHTS;
    write_framed_samples(
        &crate::test_support::screenshots::site_dir(
            &crate::test_support::screenshots::docs_gallery_dir(),
        ),
        name,
        TrafficLights::placed_at(x, y),
        |appearance| docs_window(appearance, window),
    );
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;
