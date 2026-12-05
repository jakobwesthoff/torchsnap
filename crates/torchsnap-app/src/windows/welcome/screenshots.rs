// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of every page of the welcome window in both appearances,
//! compared with the references in `tests/references/`. The launcher
//! shortcut is stored, so the shortcut and last pages show key caps, and
//! the fake platform has no mascot export, so the last page shows none.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use serde_json::json;
use torchsnap_core::error::SharedError;
use torchsnap_core::shortcuts::ShortcutProblem;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::{WINDOW_SIZE, Welcome, bindings};
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;
use crate::test_support::welcome::FakeWelcome;

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

/// What differs between the scenes of one page.
#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Plain,
    /// macOS refuses the change of launch at login the scene makes.
    LoginRefused,
    /// The system refused to register the launcher shortcut.
    ShortcutRejected,
}

fn install_fixture(variant: Variant, cx: &mut App) {
    let settings = settings_model(
        FakeSettings::new([("globalShortcut", json!("Super+Shift+Space"))]),
        cx,
    );
    let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let platform = Fake::new();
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
            "globalShortcut",
            ShortcutProblem::Rejected {
                error: SharedError::msg("HotKey already registered"),
            },
        )],
        Variant::Plain | Variant::LoginRefused => Vec::new(),
    };
    crate::shortcuts::init(FakeShortcuts::new(problems), cx);
    crate::welcome::init(FakeWelcome::new() as Arc<_>, cx);
    cx.set_global(crate::models::login_item::PoolOverride::test_executor());
}

/// The window after `forward` presses of the forward button.
fn welcome_image(appearance: WindowAppearance, forward: usize, variant: Variant) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            install_fixture(variant, cx);
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Welcome::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Welcome>| {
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
        view: std::marker::PhantomData,
    })
}

fn check(page: &str, forward: usize, variant: Variant) {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("welcome-{page}-{suffix}"),
            &welcome_image(appearance, forward, variant),
            Tolerance::EXACT,
        );
    }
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
