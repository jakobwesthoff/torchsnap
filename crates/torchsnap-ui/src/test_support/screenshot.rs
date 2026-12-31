// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshot tests: a window is drawn by GPUI's real renderer into an
//! off-screen texture and compared with a reference PNG. No window of the
//! operating system exists, so nothing appears on screen, and on Linux no
//! display server is needed.
//!
//! The context is `HeadlessAppContext`: a `TestPlatform` (deterministic
//! scheduling, scripted input) with a real text system and a real headless
//! renderer plugged in, so glyphs and pixels are the real ones. On macOS
//! these are the macOS text system and `MetalHeadlessRenderer`; on Linux
//! `CosmicTextSystem` and `WgpuHeadlessRenderer`, which needs a Vulkan
//! driver. `tools/nextest` picks lavapipe, Mesa's software driver, whose
//! pixels do not depend on the machine. `TestAppContext` cannot be used for
//! this, since its text system is a fake with made-up glyph metrics.
//!
//! References live in a directory the calling crate names, usually its
//! `tests/references/<name>.png`, and are tracked. Linux rasterises glyphs
//! differently from macOS, so its references are in the `linux`
//! subdirectory of that directory. An image that does not match its
//! reference is written to the workspace's `target/screenshots/<name>.png`.
//! To accept a changed rendering, run the tests with
//! `TORCHSNAP_UPDATE_REFERENCES=1` and commit the changed PNGs.

use std::path::{Path, PathBuf};

use gpui::{
    App, Entity, HeadlessAppContext, Pixels, Render, Size, Window, WindowAppearance, WindowHandle,
};
use image::RgbaImage;

use crate::theme;

/// How far a rendering may drift from its reference.
///
/// The renderer is deterministic on one machine, but on macOS glyph
/// antialiasing differs between system versions and GPUs, so a reference
/// made on one Mac can need a little slack on another.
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

impl<V, Setup, Build, Drive> Scene<V, Setup, Build, Drive> {
    /// A scene with the given hooks. Takes the place of the struct literal,
    /// whose `view` field only carries the root view's type.
    pub fn new(
        size: Size<Pixels>,
        appearance: WindowAppearance,
        setup: Setup,
        build: Build,
        drive: Drive,
    ) -> Self {
        Self {
            size,
            appearance,
            setup,
            build,
            drive,
            view: std::marker::PhantomData,
        }
    }
}

/// Registers the embedded fonts, like `main` does.
fn load_embedded_fonts(cx: &App) {
    crate::assets::load_fonts(cx).expect("the crate ships its fonts");
}

/// A new text system with real glyphs, for a scene's layout and for the
/// font tests. Each call returns one of its own, so fonts registered in
/// one test cannot answer for another. It is built on its own rather than
/// taken from `MacPlatform`, since `MacPlatform::new` insists on the main
/// thread, which `cargo test` never runs tests on.
#[cfg(target_os = "macos")]
pub(crate) fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

/// On Linux the text system knows only the fonts the harness registers,
/// the embedded ones and the shipped emoji font of the checkout, so a
/// rendering does not depend on the other fonts the machine has installed.
/// The emoji font is the one a Linux install ships
/// (`ResourceName::EmojiFont`), found in the checkout as a debug build
/// finds it.
#[cfg(target_os = "linux")]
pub(crate) fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    let system =
        gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts(crate::assets::FONT_FAMILY);
    let emoji_font = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts/TorchsnapEmoji.ttf");
    crate::assets::register_emoji_font(&emoji_font, |fonts| {
        gpui::PlatformTextSystem::add_fonts(&system, fonts)
    })
    .expect("the checkout ships the emoji font");
    std::sync::Arc::new(system)
}

/// The harness renders on macOS and Linux only.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    unimplemented!("the screenshot harness renders on macOS and Linux only")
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

    let mut cx = HeadlessAppContext::with_platform(
        text_system(),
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
        .expect("the headless renderer can draw the scene")
}

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The references of this platform below `references`: macOS keeps its
/// own in the directory itself, Linux in its `linux` subdirectory.
pub fn platform_references(references: &Path) -> PathBuf {
    if cfg!(target_os = "linux") {
        references.join("linux")
    } else {
        references.to_path_buf()
    }
}

fn reference_path(references: &Path, name: &str) -> PathBuf {
    platform_references(references).join(format!("{name}.png"))
}

/// The stems of this platform's PNG files in `references`, sorted. A
/// directory that does not exist yet has none.
pub fn reference_names(references: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(platform_references(references)) else {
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

/// Where a run leaves the images that failed their comparison, next to the
/// build output so that `cargo clean` removes them and git never sees them.
pub fn screenshots_dir() -> PathBuf {
    manifest_dir().join("../../target/screenshots")
}

fn save(image: &RgbaImage, path: &Path) {
    std::fs::create_dir_all(path.parent().expect("the paths have a parent"))
        .expect("the screenshot directory can be created");
    image.save(path).expect("the PNG can be written");
}

/// Removes the image an earlier failed run wrote to `path`.
fn remove_left_over(path: &Path) {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            panic!("{} cannot be removed: {error}", path.display())
        }
        _ => {}
    }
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

/// Compares `actual` with `<references>/<name>.png`. When they do not
/// match, or there is no reference, `actual` is saved as
/// `<actual_dir>/<name>.png`, and two images of one size also leave
/// `<name>.diff.png` there. What an earlier failure left under these names
/// is removed. With `update` the reference is overwritten instead of
/// compared.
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
    let reference_path = reference_path(references, name);

    if update {
        save(actual, &reference_path);
        return Ok(());
    }

    let actual_path = actual_dir.join(format!("{name}.png"));
    let diff_path = actual_dir.join(format!("{name}.diff.png"));
    remove_left_over(&actual_path);
    remove_left_over(&diff_path);

    let reference = image::open(&reference_path)
        .map_err(|error| {
            save(actual, &actual_path);
            format!(
                "{name}: no reference {}: {error}. Run with TORCHSNAP_UPDATE_REFERENCES=1 \
                 to create it. Actual image: {}",
                reference_path.display(),
                actual_path.display()
            )
        })?
        .into_rgba8();
    let fraction = differing_fraction(actual, &reference, tolerance.channel).ok_or_else(|| {
        save(actual, &actual_path);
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
    save(actual, &actual_path);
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

/// Compares `actual` with `<references>/<name>.png`, leaving an image that
/// does not match in `target/screenshots/`. With
/// `TORCHSNAP_UPDATE_REFERENCES` set the reference is overwritten instead.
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

/// The appearances every window is shot in, with the suffix of the
/// reference each one is compared with.
const APPEARANCES: [(&str, WindowAppearance); 2] = [
    ("light", WindowAppearance::Light),
    ("dark", WindowAppearance::Dark),
];

/// Renders `image` in both appearances and compares them with
/// `<references>/<name>-light.png` and `<name>-dark.png`. Both are
/// rendered and compared before the result is returned, so that a failure
/// in one appearance does not hide the other. The failure names every
/// mismatching image.
pub fn compare_both_appearances(
    references: &Path,
    actual_dir: &Path,
    name: &str,
    tolerance: Tolerance,
    update: bool,
    image: impl Fn(WindowAppearance) -> RgbaImage,
) -> Result<(), String> {
    let failures: Vec<String> = APPEARANCES
        .iter()
        .filter_map(|(suffix, appearance)| {
            compare_to_reference(
                references,
                actual_dir,
                &format!("{name}-{suffix}"),
                &image(*appearance),
                tolerance,
                update,
            )
            .err()
        })
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Compares the window `image` draws in each appearance with the
/// references `<name>-light` and `<name>-dark`, with
/// [`assert_matches_reference`]'s rules for the actual images and for
/// `TORCHSNAP_UPDATE_REFERENCES`.
pub fn assert_both_appearances(
    references: &Path,
    name: &str,
    tolerance: Tolerance,
    image: impl Fn(WindowAppearance) -> RgbaImage,
) {
    let update = std::env::var_os("TORCHSNAP_UPDATE_REFERENCES").is_some();
    if let Err(message) = compare_both_appearances(
        references,
        &screenshots_dir(),
        name,
        tolerance,
        update,
        image,
    ) {
        panic!("{message}");
    }
}

#[cfg(test)]
#[path = "screenshot_tests.rs"]
mod tests;
