// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the update window in each phase of an update, in both
//! appearances, compared with the references in `tests/references/`.
//! "Ready" is the installing phase: the update is downloaded and checked,
//! and the app restarts into it.

use std::path::{Path, PathBuf};

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_core::error::SharedError;
use torchsnap_core::updates::release_notes::ReleaseNotes;
use torchsnap_core::updates::state::{Available, FailedStep, Phase};
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::{UpdateWindow, WINDOW_SIZE, bindings, init_with};
use crate::app_state::AppState;
use crate::test_support::update::{FakeUpdate, install_model};

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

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
    }
}

fn update_image(appearance: WindowAppearance, phase: Phase) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            let platform = Fake::new();
            let opener = platform.platform().opener;
            cx.set_global(AppState::new(platform.platform()));
            install_model(&FakeUpdate::new(phase), cx);
            init_with(opener, cx);
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| UpdateWindow::new(window, cx)),
        drive: |cx: &mut HeadlessAppContext, _: &WindowHandle<UpdateWindow>| {
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

fn check(name: &str, phase: fn() -> Phase) {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("update-{name}-{suffix}"),
            &update_image(appearance, phase()),
            Tolerance::EXACT,
        );
    }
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
fn update_failed() {
    check("failed", failed);
}
