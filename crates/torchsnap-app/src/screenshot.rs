// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshot tests: a window is drawn by GPUI's real Metal renderer into
//! an off-screen texture and compared with a reference PNG. No NSWindow
//! exists, so nothing appears on screen and neither `screencapture` nor an
//! unlocked screen is involved.
//!
//! The context is `HeadlessAppContext`: a `TestPlatform` (deterministic
//! scheduling, scripted input) with the macOS text system and
//! `MetalHeadlessRenderer` plugged in, so glyphs and pixels are the real
//! ones. `TestAppContext` cannot be used for this, since its text system
//! is a fake with made-up glyph metrics.
//!
//! References live in `tests/references/<name>.png` and are tracked. Each
//! run writes the actual image to the workspace's
//! `target/screenshots/<name>.png`. To
//! accept a changed rendering, run the tests with
//! `TORCHSNAP_UPDATE_REFERENCES=1` and commit the changed PNGs.

use std::path::{Path, PathBuf};

use gpui::{
    App, Entity, HeadlessAppContext, Pixels, Render, Size, Window, WindowAppearance, WindowHandle,
};
use image::RgbaImage;

use crate::theme;

/// How far a rendering may drift from its reference.
///
/// The renderer is deterministic on one machine, but glyph antialiasing
/// differs between macOS versions and GPUs, so a reference made on one
/// machine can need a little slack on another.
#[derive(Debug, Clone, Copy)]
pub struct Tolerance {
    /// The largest allowed difference in one colour channel (0 to 255) for
    /// a pixel to still count as equal.
    pub channel: u8,
    /// The share of pixels (0.0 to 1.0) that may differ by more than
    /// `channel` before the comparison fails.
    pub pixel_fraction: f32,
}

impl Tolerance {
    /// Pixel-exact.
    pub const EXACT: Self = Self {
        channel: 0,
        pixel_fraction: 0.0,
    };
}

/// A window to render: its size in points, the OS appearance it runs under
/// and the hooks that put it into the state to capture.
///
/// A window that resizes itself (the launcher does, to fit its rows) must
/// start at least as tall as it can become. The test platform changes the
/// window's bounds on `Window::resize` but never tells the window, so the
/// layout keeps the opening size as its viewport. The captured image has
/// the final bounds.
pub struct Scene<V, Setup, Build, Drive> {
    pub size: Size<Pixels>,
    pub appearance: WindowAppearance,
    /// Runs before the window exists: globals, key bindings.
    pub setup: Setup,
    /// Builds the root view.
    pub build: Build,
    /// Runs once the window is open: type a query, press keys.
    pub drive: Drive,
    pub view: std::marker::PhantomData<V>,
}

/// Registers the launcher's Inter faces, like `main` does.
fn load_inter(cx: &App) {
    crate::load_fonts(&crate::crate_dir().join("assets/fonts"), cx)
        .expect("the crate ships its Inter fonts");
}

/// Renders the window `scene` describes and returns its pixels. The image
/// is `scale_factor` (2.0 on the test platform) times the window's final
/// size, which a view may change while settling.
pub fn capture<V, Setup, Build, Drive>(scene: Scene<V, Setup, Build, Drive>) -> RgbaImage
where
    V: Render + 'static,
    Setup: FnOnce(&mut App),
    Build: FnOnce(&mut Window, &mut App) -> Entity<V>,
    Drive: FnOnce(&mut HeadlessAppContext, &WindowHandle<V>),
{
    // `MacPlatform::new` insists on the main thread, which `cargo test`
    // never runs tests on. The text system does not.
    let text_system = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        std::sync::Arc::new(crate::icons::HeroIconAssets::new(
            crate::crate_dir().join("assets"),
        )),
        gpui_platform::current_headless_renderer,
    );

    cx.update(|cx| {
        load_inter(cx);
        (scene.setup)(cx);
    });
    let handle = cx
        .open_window(scene.size, scene.build)
        .expect("the test window options are valid");
    // The test window reports a light appearance and the launcher copies
    // it into the palette when it opens, so the requested appearance is
    // installed afterwards. `Scene::appearance` is the palette's.
    cx.update(|cx| theme::set_appearance(scene.appearance, cx));
    // The first frame must exist before input arrives: views that react to
    // a notify (the launcher's resize and icon requests) only do so once
    // they have been drawn.
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window is open");
    (scene.drive)(&mut cx, &handle);

    // A frame can change what the next one shows: the launcher resizes its
    // window after a draw and lays out its rows only once the list has
    // been measured. Frames are drawn until neither the window size nor
    // the number of painted quads changes between two of them.
    let mut last = None;
    for _ in 0..8 {
        cx.run_until_parked();
        let state = cx
            .update_window(handle.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                (window.bounds().size, window.painted_quads().len())
            })
            .expect("the window is open");
        if last == Some(state) {
            break;
        }
        last = Some(state);
    }
    cx.capture_screenshot(handle.into())
        .expect("the headless Metal renderer can draw the scene")
}

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn reference_path(name: &str) -> PathBuf {
    manifest_dir()
        .join("tests/references")
        .join(format!("{name}.png"))
}

fn actual_path(name: &str) -> PathBuf {
    manifest_dir()
        .join("../../target/screenshots")
        .join(format!("{name}.png"))
}

fn save(image: &RgbaImage, path: &Path) {
    std::fs::create_dir_all(path.parent().expect("the paths have a parent"))
        .expect("the screenshot directory can be created");
    image.save(path).expect("the PNG can be written");
}

/// How the actual image differs from the reference. `None` when the sizes
/// differ, which no tolerance forgives.
fn differing_fraction(actual: &RgbaImage, reference: &RgbaImage, channel: u8) -> Option<f32> {
    if actual.dimensions() != reference.dimensions() {
        return None;
    }
    let differing = actual
        .pixels()
        .zip(reference.pixels())
        .filter(|(a, r)| {
            a.0.iter()
                .zip(r.0.iter())
                .any(|(a, r)| a.abs_diff(*r) > channel)
        })
        .count();
    Some(differing as f32 / (actual.width() * actual.height()) as f32)
}

/// Writes `actual` to `target/screenshots/<name>.png` and compares it with
/// `tests/references/<name>.png`. With `TORCHSNAP_UPDATE_REFERENCES` set
/// the reference is overwritten instead.
pub fn assert_matches_reference(name: &str, actual: &RgbaImage, tolerance: Tolerance) {
    save(actual, &actual_path(name));
    let reference_path = reference_path(name);

    if std::env::var_os("TORCHSNAP_UPDATE_REFERENCES").is_some() {
        save(actual, &reference_path);
        return;
    }

    let reference = image::open(&reference_path)
        .unwrap_or_else(|error| {
            panic!(
                "no reference {}: {error}. Run with TORCHSNAP_UPDATE_REFERENCES=1 to create it.",
                reference_path.display()
            )
        })
        .into_rgba8();
    match differing_fraction(actual, &reference, tolerance.channel) {
        None => panic!(
            "{name}: image is {:?}, reference is {:?}",
            actual.dimensions(),
            reference.dimensions()
        ),
        Some(fraction) => assert!(
            fraction <= tolerance.pixel_fraction,
            "{name}: {:.4} % of the pixels differ by more than {} per channel, \
             {:.4} % are allowed. Actual image: {}",
            fraction * 100.0,
            tolerance.channel,
            tolerance.pixel_fraction * 100.0,
            actual_path(name).display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use gpui::{AppContext as _, WindowAppearance, px, size};

    use super::*;
    use crate::backend::{
        Action, ActionSlot, Backend, EntryIcon, IconBytes, SearchHandle, SearchMessage, SearchSink,
        SourcedEntry,
    };
    use crate::icons::HeroIconAssets;
    use crate::launcher::{Launcher, WINDOW_WIDTH, bind_keys};
    use crate::shell::{HideMode, Shell};
    use crate::slots::ALL_SLOTS;

    /// Answers every query with the same fixed entries.
    struct FixtureBackend(Vec<SourcedEntry>);

    impl Backend for FixtureBackend {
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
        ) -> Result<crate::backend::PostAction, String> {
            Ok(crate::backend::PostAction::KeepOpen)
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

    fn launcher_image(appearance: WindowAppearance) -> RgbaImage {
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        capture(Scene {
            size: size(px(WINDOW_WIDTH), px(900.)),
            appearance,
            setup: |cx: &mut App| {
                bind_keys(cx);
                cx.set_global(Shell::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new(crate_dir.join("assets"))),
                    crate_dir.join("../.."),
                    HideMode::Close,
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

    fn flat(width: u32, height: u32, value: u8) -> RgbaImage {
        RgbaImage::from_pixel(width, height, image::Rgba([value; 4]))
    }

    #[test]
    fn identical_images_do_not_differ() {
        assert_eq!(
            differing_fraction(&flat(4, 4, 9), &flat(4, 4, 9), 0),
            Some(0.0)
        );
    }

    #[test]
    fn a_channel_tolerance_forgives_small_steps_only() {
        let mut other = flat(4, 4, 9);
        other.put_pixel(0, 0, image::Rgba([12, 9, 9, 9]));
        assert_eq!(differing_fraction(&flat(4, 4, 9), &other, 3), Some(0.0));
        assert_eq!(
            differing_fraction(&flat(4, 4, 9), &other, 2),
            Some(1.0 / 16.0)
        );
    }

    #[test]
    fn differing_sizes_have_no_fraction() {
        assert_eq!(
            differing_fraction(&flat(4, 4, 0), &flat(4, 5, 0), 255),
            None
        );
    }

    #[test]
    #[should_panic(expected = "of the pixels differ")]
    fn a_changed_rendering_fails_against_its_reference() {
        let mut image = launcher_image(WindowAppearance::Light);
        image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
        assert_matches_reference("launcher-light", &image, Tolerance::EXACT);
    }

    #[test]
    fn the_tolerance_admits_a_changed_pixel() {
        let mut image = launcher_image(WindowAppearance::Light);
        image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
        let tolerance = Tolerance {
            channel: 0,
            pixel_fraction: 0.001,
        };
        assert_matches_reference("launcher-light", &image, tolerance);
    }

    #[test]
    fn launcher_light() {
        assert_matches_reference(
            "launcher-light",
            &launcher_image(WindowAppearance::Light),
            Tolerance::EXACT,
        );
    }

    #[test]
    fn launcher_dark() {
        assert_matches_reference(
            "launcher-dark",
            &launcher_image(WindowAppearance::Dark),
            Tolerance::EXACT,
        );
    }
}
