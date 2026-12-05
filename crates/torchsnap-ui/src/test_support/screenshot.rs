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
//! References live in a directory the calling crate names, usually its
//! `tests/references/<name>.png`, and are tracked. Each run writes the
//! actual image to the workspace's `target/screenshots/<name>.png`. To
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

/// Registers the embedded fonts, like `main` does.
fn load_embedded_fonts(cx: &App) {
    crate::assets::load_fonts(cx).expect("the crate ships its fonts");
}

/// Held while a scene is rendered. CoreGraphics rasterises the first glyph
/// a process draws with different antialiasing when two threads draw at
/// once: in about one run of fifty with the harness's parallel threads the
/// "P" of `theme-palette-light` came out differently. One scene at a time
/// costs a few seconds per run and makes every rendering the same.
static CAPTURE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    // A scene that panics (a planted failure, a failed expectation) poisons
    // the lock, but it leaves nothing behind that a later scene could trip on.
    let _one_scene_at_a_time = CAPTURE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    // `MacPlatform::new` insists on the main thread, which `cargo test`
    // never runs tests on. The text system does not.
    let text_system = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        std::sync::Arc::new(crate::assets::HeroIconAssets::new()),
        gpui_platform::current_headless_renderer,
    );

    cx.update(|cx| {
        load_embedded_fonts(cx);
        (scene.setup)(cx);
    });
    let handle = cx
        .open_window(scene.size, scene.build)
        .expect("the test window options are valid");
    // The test window reports a light appearance, which a window that
    // follows its appearance copies into the palette when it opens, so
    // the requested appearance is installed afterwards.
    // `Scene::appearance` is the palette's.
    cx.update(|cx| theme::set_appearance(scene.appearance, cx));
    // The first frame must exist before input arrives: views that react to
    // a notify (the launcher's icon requests) only do so once they have
    // been drawn.
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window is open");
    (scene.drive)(&mut cx, &handle);

    // A frame can change what the next one shows: the launcher lays out
    // its rows only once the list has been measured, and a view may resize
    // its window after a draw. Frames are drawn until neither the window size nor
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

fn reference_path(references: &Path, name: &str) -> PathBuf {
    references.join(format!("{name}.png"))
}

/// The stems of the PNG files in `references`, sorted. A directory that
/// does not exist yet has none.
pub fn reference_names(references: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(references) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()? != "png" {
                return None;
            }
            Some(path.file_stem()?.to_str()?.to_owned())
        })
        .collect();
    names.sort();
    names
}

/// Where a run leaves the images it rendered, next to the build output so
/// that `cargo clean` removes them and git never sees them.
pub fn screenshots_dir() -> PathBuf {
    manifest_dir().join("../../target/screenshots")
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
        .filter(|(a, r)| pixels_differ(a, r, channel))
        .count();
    Some(differing as f32 / (actual.width() * actual.height()) as f32)
}

fn pixels_differ(a: &image::Rgba<u8>, r: &image::Rgba<u8>, channel: u8) -> bool {
    a.0.iter()
        .zip(r.0.iter())
        .any(|(a, r)| a.abs_diff(*r) > channel)
}

/// The reference with every pixel that differs painted opaque red, so a
/// failed run shows where the rendering changed without an image diff
/// tool. Equal pixels keep the reference's colour at a third of its
/// opacity, which leaves the surrounding shapes recognisable.
fn difference_image(actual: &RgbaImage, reference: &RgbaImage, channel: u8) -> RgbaImage {
    let mut out = reference.clone();
    for (x, y, out_pixel) in out.enumerate_pixels_mut() {
        if pixels_differ(actual.get_pixel(x, y), reference.get_pixel(x, y), channel) {
            *out_pixel = image::Rgba([255, 0, 0, 255]);
        } else {
            out_pixel.0[3] /= 3;
        }
    }
    out
}

/// Compares `actual` with `<references>/<name>.png`. Whatever the result,
/// `actual` is saved as `<actual_dir>/<name>.png`, and a failed pixel
/// comparison also leaves `<name>.diff.png` there. With `update` the
/// reference is overwritten instead of compared.
///
/// Returns the failure as text, so a caller that checks many images can
/// report all of them in one run.
pub fn compare_to_reference(
    references: &Path,
    actual_dir: &Path,
    name: &str,
    actual: &RgbaImage,
    tolerance: Tolerance,
    update: bool,
) -> Result<(), String> {
    let actual_path = actual_dir.join(format!("{name}.png"));
    save(actual, &actual_path);
    let reference_path = reference_path(references, name);

    if update {
        save(actual, &reference_path);
        return Ok(());
    }

    let reference = image::open(&reference_path)
        .map_err(|error| {
            format!(
                "{name}: no reference {}: {error}. Run with TORCHSNAP_UPDATE_REFERENCES=1 \
                 to create it. Actual image: {}",
                reference_path.display(),
                actual_path.display()
            )
        })?
        .into_rgba8();
    let fraction = differing_fraction(actual, &reference, tolerance.channel).ok_or_else(|| {
        format!(
            "{name}: image is {:?}, reference is {:?}. Actual image: {}",
            actual.dimensions(),
            reference.dimensions(),
            actual_path.display()
        )
    })?;
    if fraction <= tolerance.pixel_fraction {
        return Ok(());
    }
    let diff_path = actual_dir.join(format!("{name}.diff.png"));
    save(
        &difference_image(actual, &reference, tolerance.channel),
        &diff_path,
    );
    Err(format!(
        "{name}: {:.4} % of the pixels differ by more than {} per channel, {:.4} % are \
         allowed. Actual image: {}, differences in red: {}",
        fraction * 100.0,
        tolerance.channel,
        tolerance.pixel_fraction * 100.0,
        actual_path.display(),
        diff_path.display()
    ))
}

/// Compares `actual` with `<references>/<name>.png`, leaving the actual
/// image in `target/screenshots/`. With `TORCHSNAP_UPDATE_REFERENCES` set
/// the reference is overwritten instead.
pub fn assert_matches_reference(
    references: &Path,
    name: &str,
    actual: &RgbaImage,
    tolerance: Tolerance,
) {
    let update = std::env::var_os("TORCHSNAP_UPDATE_REFERENCES").is_some();
    if let Err(message) = compare_to_reference(
        references,
        &screenshots_dir(),
        name,
        actual,
        tolerance,
        update,
    ) {
        panic!("{message}");
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Context};

    use super::*;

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

    /// A reference and an actual directory of one test, removed when the test ends. Each test
    /// owns its own temporary directory, so parallel tests never share a reference or an actual
    /// image.
    struct Scratch(tempfile::TempDir);

    impl Scratch {
        fn new() -> Self {
            Self(tempfile::tempdir().expect("the scratch directory can be created"))
        }

        fn references(&self) -> PathBuf {
            self.0.path().join("references")
        }

        fn actual(&self) -> PathBuf {
            self.0.path().join("actual")
        }
    }

    fn compare(
        scratch: &Scratch,
        actual: &RgbaImage,
        tolerance: Tolerance,
        update: bool,
    ) -> Result<(), String> {
        compare_to_reference(
            &scratch.references(),
            &scratch.actual(),
            "shot",
            actual,
            tolerance,
            update,
        )
    }

    /// Stores `reference` as the reference in `scratch`, as an accepted run would.
    fn accept(scratch: &Scratch, reference: &RgbaImage) {
        compare(scratch, reference, Tolerance::EXACT, true).expect("updating cannot fail");
    }

    /// A view with nothing in it.
    struct Blank;

    impl gpui::Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            gpui::div()
        }
    }

    /// CoreGraphics rasterises the first glyph a process draws with
    /// different antialiasing when two threads draw at once, so tests that
    /// run in parallel threads would flake on a reference. `capture` lets
    /// one scene at a time through, and this test is what notices when it
    /// stops doing so.
    #[test]
    fn scenes_are_never_captured_at_the_same_time() {
        let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let overlapped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (active, overlapped) = (active.clone(), overlapped.clone());
                std::thread::spawn(move || {
                    capture(Scene {
                        size: gpui::size(gpui::px(16.0), gpui::px(16.0)),
                        appearance: WindowAppearance::Light,
                        setup: |_: &mut App| {},
                        build: move |_: &mut Window, cx: &mut App| {
                            use std::sync::atomic::Ordering::SeqCst;
                            if active.fetch_add(1, SeqCst) > 0 {
                                overlapped.store(true, SeqCst);
                            }
                            // Long enough for the other threads to arrive.
                            let start = std::time::Instant::now();
                            while start.elapsed() < std::time::Duration::from_millis(100) {
                                std::hint::spin_loop();
                            }
                            active.fetch_sub(1, SeqCst);
                            cx.new(|_| Blank)
                        },
                        drive: |_: &mut HeadlessAppContext, _: &WindowHandle<Blank>| {},
                        view: std::marker::PhantomData,
                    })
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("the capture does not panic");
        }
        assert!(
            !overlapped.load(std::sync::atomic::Ordering::SeqCst),
            "two scenes were captured at the same time"
        );
    }

    #[test]
    fn a_missing_reference_fails_and_names_the_update_variable() {
        let scratch = Scratch::new();
        let error = compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, false)
            .expect_err("there is no reference");
        assert!(error.contains("TORCHSNAP_UPDATE_REFERENCES=1"), "{error}");
    }

    #[test]
    fn updating_writes_the_reference_and_the_next_comparison_passes() {
        let scratch = Scratch::new();
        let references = scratch.references();
        compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, true).expect("updating cannot fail");
        assert!(references.join("shot.png").exists());
        let image = image::open(references.join("shot.png"))
            .expect("the reference is a PNG")
            .into_rgba8();
        assert_eq!(image, flat(4, 4, 9));
    }

    #[test]
    fn an_equal_image_passes() {
        let scratch = Scratch::new();
        accept(&scratch, &flat(4, 4, 9));
        compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, false).expect("the images are equal");
    }

    #[test]
    fn a_changed_colour_fails_and_leaves_a_difference_image() {
        let scratch = Scratch::new();
        accept(&scratch, &flat(4, 4, 9));
        let mut other = flat(4, 4, 9);
        other.put_pixel(1, 2, image::Rgba([200, 9, 9, 9]));
        let error = compare(&scratch, &other, Tolerance::EXACT, false)
            .expect_err("one pixel has another colour");
        assert!(error.contains("6.2500 % of the pixels differ"), "{error}");

        let actual_dir = scratch.actual();
        let diff = image::open(actual_dir.join("shot.diff.png"))
            .expect("a failed comparison writes the difference image")
            .into_rgba8();
        assert_eq!(*diff.get_pixel(1, 2), image::Rgba([255, 0, 0, 255]));
        assert_eq!(diff.get_pixel(0, 0).0[3], 3, "equal pixels fade to a third");
    }

    #[test]
    fn a_tolerated_change_passes() {
        let scratch = Scratch::new();
        accept(&scratch, &flat(4, 4, 9));
        let mut other = flat(4, 4, 9);
        other.put_pixel(1, 2, image::Rgba([200, 9, 9, 9]));
        let tolerance = Tolerance {
            channel: 0,
            pixel_fraction: 0.07,
        };
        compare(&scratch, &other, tolerance, false).expect("one of sixteen is within 7 %");
    }

    #[test]
    fn a_different_size_fails_whatever_the_tolerance() {
        let scratch = Scratch::new();
        accept(&scratch, &flat(4, 4, 9));
        let tolerance = Tolerance {
            channel: 255,
            pixel_fraction: 1.0,
        };
        let error =
            compare(&scratch, &flat(4, 5, 9), tolerance, false).expect_err("the sizes differ");
        assert!(
            error.contains("(4, 5)") && error.contains("(4, 4)"),
            "{error}"
        );
    }
}
