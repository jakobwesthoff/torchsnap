// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the update window in each phase of an update, in both
//! appearances, compared with the references in `tests/references/`.
//! "Ready" is the installing phase: the update is downloaded and checked,
//! and the app restarts into it. The phases after an offer are reached
//! from it, as in the app, so they show the offer's release notes.

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_base::error::SharedError;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;
use torchsnap_updates::location::LocationProblem;
use torchsnap_updates::release_notes::ReleaseNotes;
use torchsnap_updates::state::{Available, FailedStep, Phase};

use super::{UpdateWindow, WINDOW_SIZE, init_with, keys};
use crate::app::app_state::AppState;
use crate::test_support::screenshots::check_both;
use crate::test_support::update::{FakeUpdate, install_model};

fn release(version: &str, date: Option<&str>, notes: &str) -> ReleaseNotes {
    ReleaseNotes {
        version: version.into(),
        date: date.map(Into::into),
        notes: notes.into(),
    }
}

fn available() -> Phase {
    Phase::Available(Available {
        installed: "0.16.0".into(),
        version: "0.18.0".into(),
        releases: vec![
            release(
                "0.18.0",
                Some("2026-12-01"),
                "### Added\n\n- Gadgets can declare a settings page.\n- The launcher shows a \
                 mascot of the season.\n\n### Fixed\n\n- A long gadget name no longer runs out \
                 of its entry in the sidebar.",
            ),
            release(
                "0.17.0",
                Some("2026-11-20"),
                "### Changed\n\n- Torchsnap checks for updates once a day.",
            ),
        ],
        pending_gadget_changes: 2,
        location_problem: None,
        download_url: "https://example.invalid/Torchsnap.dmg".into(),
    })
}

fn failed() -> Phase {
    Phase::Failed {
        step: FailedStep::Download,
        error: SharedError::from(anyhow::anyhow!("connection reset by peer")),
        download_url: Some("https://example.invalid/Torchsnap.dmg".into()),
    }
}

/// The window as it looks in `phase`, reached from `before`, the phase it
/// opened on.
fn update_image(appearance: WindowAppearance, before: Phase, phase: Phase) -> RgbaImage {
    let fake = FakeUpdate::new(before);
    let announcer = fake.clone();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            let platform = Fake::new();
            let opener = platform.platform().opener;
            cx.set_global(AppState::new(platform.platform()));
            crate::test_support::app::on_core(cx);
            install_model(&fake, cx);
            init_with(opener, cx);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| UpdateWindow::new(window, cx)),
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<UpdateWindow>| {
            cx.run_until_parked();
            announcer.announce_phase(phase);
            cx.run_until_parked();
        },
    ))
}

/// A window that opens on the offer and moves on to `phase`.
fn check(name: &str, phase: fn() -> Phase) {
    check_both(&format!("update-{name}"), |appearance| {
        update_image(appearance, available(), phase())
    });
}

#[test]
fn update_available() {
    check("available", available);
}

#[test]
fn update_downloading() {
    check("downloading", || Phase::Downloading {
        version: "0.18.0".into(),
        downloaded: 38_000_000,
        total: Some(95_000_000),
    });
}

#[test]
fn update_ready() {
    check("ready", || Phase::Installing {
        version: "0.18.0".into(),
    });
}

#[test]
fn update_cannot_install() {
    check("cannot-install", || match available() {
        Phase::Available(offer) => Phase::Available(Available {
            location_problem: Some(LocationProblem::NoInstaller),
            ..offer
        }),
        other => other,
    });
}

#[test]
fn update_failed() {
    check("failed", failed);
}

#[cfg(test)]
mod docs_gallery;
