// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the launcher in both appearances, compared with the
//! references in `tests/references/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_platform::macos::resources::MacResources;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};

use super::session::LauncherWindow;
use super::{Launcher, WINDOW_WIDTH, bindings};
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, LauncherPort, SearchHandle, SearchMessage,
    SearchSink, SourcedEntry,
};
use crate::shared::launcher_parts::mascot::MascotDirs;
use crate::shared::launcher_parts::slots::ALL_SLOTS;

/// Answers every query with the same fixed entries.
struct FixtureBackend(Vec<SourcedEntry>);

impl LauncherPort for FixtureBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Results {
            source: "fixture".into(),
            entries: self.0.clone(),
        });
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        _: &str,
        _: ActionSlot,
    ) -> Result<crate::ports::launcher::PostAction, String> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    fn setting(&self, _: &str) -> Option<serde_json::Value> {
        None
    }
}

fn fixture_entries() -> Vec<SourcedEntry> {
    [
        ("Safari", "Web browser", "globe-alt"),
        ("Calculator", "Do the math", "calculator"),
        ("Calendar", "Plan the week", "calendar"),
        ("Activity Monitor", "Processes and memory", "cpu-chip"),
    ]
    .iter()
    .enumerate()
    .map(|(index, (title, subtitle, icon))| SourcedEntry {
        source: "fixture".into(),
        id: (*title).into(),
        title: (*title).into(),
        subtitle: Some((*subtitle).into()),
        icon: Some(EntryIcon::HeroIcon((*icon).into())),
        score: 1000 - index as u32,
        title_positions: vec![0, 1],
        subtitle_positions: Vec::new(),
        actions: ALL_SLOTS.iter().map(|s| Action::unlabeled(*s)).collect(),
    })
    .collect()
}

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

fn launcher_image(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(900.)),
        appearance,
        setup: |cx: &mut App| {
            cx.bind_keys(bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            cx.set_global(LauncherWindow::new(
                Arc::new(FixtureBackend(fixture_entries())),
                Arc::new(HeroIconAssets::new()),
                MascotDirs::from_resources(&MacResources::new()),
                launcher_session,
                settings,
            ));
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

#[test]
#[should_panic(expected = "of the pixels differ")]
fn a_changed_rendering_fails_against_its_reference() {
    let mut image = launcher_image(WindowAppearance::Light);
    image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
    assert_matches_reference(&references(), "launcher-light", &image, Tolerance::EXACT);
}

#[test]
fn the_tolerance_admits_a_changed_pixel() {
    let mut image = launcher_image(WindowAppearance::Light);
    image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
    let tolerance = Tolerance {
        channel: 0,
        pixel_fraction: 0.001,
    };
    assert_matches_reference(&references(), "launcher-light", &image, tolerance);
}

#[test]
fn launcher_light() {
    assert_matches_reference(
        &references(),
        "launcher-light",
        &launcher_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_dark() {
    assert_matches_reference(
        &references(),
        "launcher-dark",
        &launcher_image(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}
