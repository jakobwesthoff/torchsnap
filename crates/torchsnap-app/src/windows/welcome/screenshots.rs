// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of every page of the welcome window in both appearances,
//! compared with the references in `tests/references/`. The launcher
//! shortcut is stored, so the shortcut and last pages show key caps, and the
//! fake platform has no mascot export unless a scene asks for one, so the
//! last page shows none.

use std::sync::Arc;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use serde_json::json;
use torchsnap_base::error::SharedError;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;

use super::{WINDOW_SIZE, Welcome, keys};
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::screenshots::check_both;
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;

/// What differs between the scenes of one page.
#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Plain,
    /// macOS refuses the change of launch at login the scene makes.
    LoginRefused,
    /// The system refused to register the launcher shortcut.
    ShortcutRejected,
    /// The app bundle ships the mascot pack, so the last page shows
    /// Snappy.
    WithMascot,
}

/// The directory the fake platform serves the app's bundled resources
/// from: it holds the mascot pack when `variant` has the bundle ship one.
fn resource_dir(variant: Variant) -> tempfile::TempDir {
    let resources = tempfile::tempdir().expect("tempdir");
    if variant == Variant::WithMascot {
        std::fs::copy(
            crate::test_support::mascot_set::pack_path(),
            resources.path().join("mascots.pack"),
        )
        .expect("copy the mascot pack");
    }
    resources
}

fn install_fixture(variant: Variant, resources: std::path::PathBuf, cx: &mut App) {
    let settings = settings_model(
        FakeSettings::new([("global_shortcut", json!("Super+Shift+Space"))]),
        cx,
    );
    let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let platform = Fake::new();
    if variant == Variant::WithMascot {
        platform.state().resource_dir = Some(resources);
    }
    if variant == Variant::LoginRefused {
        platform.fail("LoginItem::set_enabled");
    }
    let mut state = AppState::new(platform.platform());
    state.models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
    cx.set_global(state);
    let problems = match variant {
        Variant::ShortcutRejected => vec![(
            "global_shortcut",
            ShortcutProblem::Rejected {
                error: SharedError::msg("HotKey already registered"),
            },
        )],
        Variant::Plain | Variant::LoginRefused | Variant::WithMascot => Vec::new(),
    };
    crate::shortcuts::init(FakeShortcuts::new(problems), cx);
    crate::welcome::init(Arc::default(), cx);
    crate::test_support::app::on_test_executor(cx);
}

/// The window after `forward` presses of the forward button.
fn welcome_image(appearance: WindowAppearance, forward: usize, variant: Variant) -> RgbaImage {
    let resources = resource_dir(variant);
    let resources_path = resources.path().to_owned();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            install_fixture(variant, resources_path, cx);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Welcome::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Welcome>| {
            cx.run_until_parked();
            handle
                .update(cx, |welcome, _, cx| {
                    welcome.model.update(cx, |model, cx| {
                        for _ in 0..forward {
                            model.forward(cx);
                        }
                        if variant == Variant::LoginRefused {
                            model.set_launch_at_login(true, cx);
                        }
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
        },
    ))
}

fn check(page: &str, forward: usize, variant: Variant) {
    check_both(&format!("welcome-{page}"), |appearance| {
        welcome_image(appearance, forward, variant)
    });
}

#[test]
fn welcome_first_page() {
    check("welcome", 0, Variant::Plain);
}

#[test]
fn welcome_shortcut_page() {
    check("shortcut", 1, Variant::Plain);
}

#[test]
fn welcome_choices_page() {
    check("choices", 2, Variant::Plain);
}

#[test]
fn welcome_done_page() {
    check("done", 3, Variant::Plain);
}

#[test]
fn welcome_choices_page_with_a_refused_login_change() {
    check("choices-login-error", 2, Variant::LoginRefused);
}

#[test]
fn welcome_done_page_with_a_launcher_shortcut_that_does_not_work() {
    check("done-problem", 3, Variant::ShortcutRejected);
}

/// Writes the first page's window samples for the docs: the window as
/// rendered and the window in a macOS frame, in both appearances. The
/// window's close button is disabled, as the window closes only through
/// its finish.
#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_window_welcome() {
    crate::test_support::docs_window::write_window_samples(
        &crate::test_support::screenshots::docs_gallery_dir(),
        "window-welcome",
        crate::test_support::docs_window::TrafficLights::standard().with_close_disabled(),
        |appearance| welcome_image(appearance, 0, Variant::Plain),
    );
}

#[cfg(test)]
mod docs_gallery;
