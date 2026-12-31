// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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

    /// The names of the images the comparisons left, sorted.
    fn left(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.actual()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("the directory reads").file_name())
            .map(|name| name.into_string().expect("the names are UTF-8"))
            .collect();
        names.sort();
        names
    }
}

/// Checks that `error` names the image of `shot` and that the file holds
/// `actual`.
fn assert_left_and_named(scratch: &Scratch, actual: &RgbaImage, error: &str) {
    let path = scratch.actual().join("shot.png");
    assert!(error.contains(&path.display().to_string()), "{error}");
    let left = image::open(path).expect("the image is a PNG").into_rgba8();
    assert_eq!(left, *actual);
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
                capture(Scene::new(
                    gpui::size(gpui::px(16.0), gpui::px(16.0)),
                    WindowAppearance::Light,
                    |_: &mut App| {},
                    move |_: &mut Window, cx: &mut App| {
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
                    |_: &mut HeadlessAppContext, _: &WindowHandle<Blank>| {},
                ))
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
    assert_left_and_named(&scratch, &flat(4, 4, 9), &error);
    assert_eq!(scratch.left(), ["shot.png"]);
}

#[test]
fn updating_writes_the_reference_and_the_next_comparison_passes() {
    let scratch = Scratch::new();
    let references = scratch.references();
    compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, true).expect("updating cannot fail");
    let reference = super::platform_references(&references).join("shot.png");
    assert!(reference.exists());
    let image = image::open(reference)
        .expect("the reference is a PNG")
        .into_rgba8();
    assert_eq!(image, flat(4, 4, 9));
    assert!(scratch.left().is_empty(), "{:?}", scratch.left());
}

#[test]
fn an_equal_image_passes() {
    let scratch = Scratch::new();
    accept(&scratch, &flat(4, 4, 9));
    compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, false).expect("the images are equal");
    assert!(scratch.left().is_empty(), "{:?}", scratch.left());
}

#[test]
fn a_match_removes_what_an_earlier_failure_left() {
    let scratch = Scratch::new();
    accept(&scratch, &flat(4, 4, 9));
    compare(&scratch, &flat(4, 4, 200), Tolerance::EXACT, false).expect_err("another colour");
    assert_eq!(scratch.left(), ["shot.diff.png", "shot.png"]);

    compare(&scratch, &flat(4, 4, 9), Tolerance::EXACT, false).expect("the images are equal");

    assert!(scratch.left().is_empty(), "{:?}", scratch.left());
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

    assert_left_and_named(&scratch, &other, &error);
    let diff_path = scratch.actual().join("shot.diff.png");
    assert!(error.contains(&diff_path.display().to_string()), "{error}");
    let diff = image::open(diff_path)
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
    // An earlier failure left a difference image, which shows nothing of
    // this one.
    compare(&scratch, &flat(4, 4, 200), Tolerance::EXACT, false).expect_err("another colour");
    let error = compare(&scratch, &flat(4, 5, 9), tolerance, false).expect_err("the sizes differ");
    assert!(
        error.contains("(4, 5)") && error.contains("(4, 4)"),
        "{error}"
    );
    assert_left_and_named(&scratch, &flat(4, 5, 9), &error);
    assert_eq!(scratch.left(), ["shot.png"]);
}

/// The picture a window draws: a flat grey in the light appearance and
/// another in the dark one, so that a reference can be right for one and
/// wrong for the other.
fn window(light: u8, dark: u8) -> impl Fn(WindowAppearance) -> RgbaImage {
    move |appearance| match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => flat(4, 4, light),
        WindowAppearance::Dark | WindowAppearance::VibrantDark => flat(4, 4, dark),
    }
}

fn compare_both(
    scratch: &Scratch,
    image: impl Fn(WindowAppearance) -> RgbaImage,
    update: bool,
) -> Result<(), String> {
    compare_both_appearances(
        &scratch.references(),
        &scratch.actual(),
        "shot",
        Tolerance::EXACT,
        update,
        image,
    )
}

#[test]
fn both_appearances_are_compared_with_their_own_reference() {
    let scratch = Scratch::new();
    compare_both(&scratch, window(9, 200), true).expect("updating cannot fail");
    let references = super::platform_references(&scratch.references());
    assert!(references.join("shot-light.png").exists());
    assert!(references.join("shot-dark.png").exists());
    compare_both(&scratch, window(9, 200), false).expect("both match");
}

/// Planted: the dark picture is wrong, the light one is right.
#[test]
fn a_wrong_dark_picture_fails_and_names_only_the_dark_image() {
    let scratch = Scratch::new();
    compare_both(&scratch, window(9, 200), true).expect("updating cannot fail");
    let error = compare_both(&scratch, window(9, 100), false).expect_err("dark differs");
    assert!(error.contains("shot-dark"), "{error}");
    assert!(!error.contains("shot-light"), "{error}");
}

/// Planted: the light picture is wrong, so the dark one, which is also
/// wrong, must still be rendered and reported.
#[test]
fn both_wrong_pictures_are_named_in_one_failure() {
    let scratch = Scratch::new();
    compare_both(&scratch, window(9, 200), true).expect("updating cannot fail");
    let error = compare_both(&scratch, window(50, 100), false).expect_err("both differ");
    assert!(error.contains("shot-light"), "{error}");
    assert!(error.contains("shot-dark"), "{error}");
    assert!(scratch.actual().join("shot-dark.diff.png").exists());
}

#[test]
fn a_wrong_light_picture_does_not_hide_the_dark_one() {
    let scratch = Scratch::new();
    compare_both(&scratch, window(9, 200), true).expect("updating cannot fail");
    let drawn = std::cell::RefCell::new(Vec::new());
    let draw = |appearance| {
        drawn.borrow_mut().push(appearance);
        window(50, 200)(appearance)
    };
    let error = compare_both(&scratch, draw, false).expect_err("light differs");
    assert!(error.contains("shot-light"), "{error}");
    assert!(!error.contains("shot-dark"), "{error}");
    assert_eq!(
        drawn.into_inner(),
        [WindowAppearance::Light, WindowAppearance::Dark],
        "the dark image was rendered although the light one failed"
    );
}

/// A window with one line of text under the theme's window root.
#[cfg(target_os = "linux")]
struct EmojiLine;

#[cfg(target_os = "linux")]
impl gpui::Render for EmojiLine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        crate::theme::window_root(cx)
            .text_size(gpui::px(32.0))
            .child("😀 👍🏽 🇩🇪")
    }
}

/// The text system of the harness has no emoji font but the shipped
/// one, so emoji that draw in colour show that the family fallback of
/// `window_root` reaches the renderer. Inter's glyphs and the theme's
/// background are grey, so every pixel with a clear colour cast is emoji.
#[cfg(target_os = "linux")]
#[test]
fn emoji_draw_in_colour_with_the_shipped_font() {
    let image = capture(Scene::new(
        gpui::size(gpui::px(400.0), gpui::px(60.0)),
        WindowAppearance::Light,
        crate::theme::init,
        |_: &mut Window, cx: &mut App| cx.new(|_| EmojiLine),
        |_: &mut HeadlessAppContext, _: &WindowHandle<EmojiLine>| {},
    ));

    let coloured = image
        .pixels()
        .filter(|pixel| {
            let [red, green, blue, _] = pixel.0;
            red.max(green).max(blue) - red.min(green).min(blue) > 48
        })
        .count();
    // Each of the three emoji fills a good part of a 32 px cell, so a
    // sixth of one cell is far below what they draw and far above noise.
    assert!(
        coloured > 300,
        "only {coloured} coloured pixels: the emoji drew blank"
    );
}
