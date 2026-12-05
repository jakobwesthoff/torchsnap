// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// A window picture of 400 by 300 pixels in one colour.
fn window(colour: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(400, 300, Rgba([colour[0], colour[1], colour[2], 255]))
}

/// The pixel of the framed canvas that lies at `(x, y)` pixels inside the
/// window.
fn in_window(framed: &RgbaImage, x: u32, y: u32) -> Rgba<u8> {
    *framed.get_pixel(MARGIN_SIDES + x, MARGIN_TOP + y)
}

/// The centre of button `index` of `lights`, in pixels inside the window.
fn button_centre(lights: TrafficLights, index: u32) -> (u32, u32) {
    (
        ((lights.left + BUTTON_DIAMETER / 2.0 + index as f32 * BUTTON_PITCH) * SCALE) as u32,
        (lights.centre_y * SCALE) as u32,
    )
}

fn channels(pixel: Rgba<u8>) -> [u8; 3] {
    [pixel[0], pixel[1], pixel[2]]
}

// =========================================================
// The plain framing
// =========================================================

#[test]
fn the_plain_window_keeps_its_size_and_the_colours_inside() {
    let picture = window([30, 60, 90]);

    let plain = plain(&picture);

    assert_eq!(plain.dimensions(), picture.dimensions());
    assert_eq!(plain.get_pixel(200, 150).0, [30, 60, 90, 255]);
}

#[test]
fn the_plain_window_is_transparent_in_the_corners_and_opaque_at_the_edges() {
    let plain = plain(&window([30, 60, 90]));

    assert_eq!(plain.get_pixel(0, 0)[3], 0, "the outer corner is cut away");
    assert_eq!(plain.get_pixel(399, 299)[3], 0);
    assert_eq!(plain.get_pixel(200, 0)[3], 255, "the top edge is whole");
    assert_eq!(plain.get_pixel(0, 150)[3], 255, "the left edge is whole");
}

#[test]
fn the_corner_arc_of_the_plain_window_has_the_radius_of_a_macos_window() {
    let plain = plain(&window([30, 60, 90]));
    let radius = (CORNER_RADIUS * SCALE) as u32;

    // On the diagonal the arc lies at radius * (1 - 1 / sqrt 2) from the
    // corner, which is 10 pixels at a radius of 34.
    let arc = (radius as f32 * (1.0 - std::f32::consts::FRAC_1_SQRT_2)) as u32;
    assert_eq!(plain.get_pixel(arc - 2, arc - 2)[3], 0);
    assert_eq!(plain.get_pixel(arc + 2, arc + 2)[3], 255);
}

// =========================================================
// The framed window
// =========================================================

#[test]
fn the_framed_canvas_leaves_room_for_the_shadow_round_the_window() {
    let picture = window([240, 240, 240]);

    let framed = framed(&picture, WindowAppearance::Light, TrafficLights::standard());

    assert_eq!(
        framed.dimensions(),
        (400 + 2 * MARGIN_SIDES, 300 + MARGIN_TOP + MARGIN_BOTTOM)
    );
    assert_eq!(framed.get_pixel(0, 0)[3], 0, "the canvas corner is clear");
}

#[test]
fn the_framed_window_keeps_its_pixels_inside() {
    let framed = framed(
        &window([30, 60, 90]),
        WindowAppearance::Light,
        TrafficLights::standard(),
    );

    assert_eq!(in_window(&framed, 200, 150).0, [30, 60, 90, 255]);
}

#[test]
fn the_shadow_falls_further_below_the_window_than_above_it() {
    for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
        let framed = framed(
            &window([240, 240, 240]),
            appearance,
            TrafficLights::standard(),
        );

        let above = framed.get_pixel(MARGIN_SIDES + 200, MARGIN_TOP - 20)[3];
        let below = framed.get_pixel(MARGIN_SIDES + 200, MARGIN_TOP + 300 + 20)[3];

        assert!(above > 0, "{appearance:?}: some shadow above");
        assert!(
            below > above,
            "{appearance:?}: {below} is not more than {above}"
        );
    }
}

#[test]
fn the_dark_shadow_is_stronger_than_the_light_one() {
    let light = framed(
        &window([240, 240, 240]),
        WindowAppearance::Light,
        TrafficLights::standard(),
    );
    let dark = framed(
        &window([30, 30, 30]),
        WindowAppearance::Dark,
        TrafficLights::standard(),
    );

    let below = |framed: &RgbaImage| framed.get_pixel(MARGIN_SIDES + 200, MARGIN_TOP + 300 + 20)[3];

    assert!(below(&dark) > below(&light));
}

#[test]
fn the_rounded_corner_of_the_framed_window_shows_the_shadow_not_the_window() {
    let framed = framed(
        &window([240, 240, 240]),
        WindowAppearance::Light,
        TrafficLights::standard(),
    );

    let corner = in_window(&framed, 1, 1);

    assert!(corner[3] < 255, "{corner:?} is still the window");
    assert!(corner[0] < 100, "{corner:?} is not the shadow's black");
}

#[test]
fn the_light_window_has_a_dark_line_round_its_edge() {
    let framed = framed(
        &window([250, 250, 250]),
        WindowAppearance::Light,
        TrafficLights::standard(),
    );

    // One pixel outside the left edge at the window's middle height.
    let line = *framed.get_pixel(MARGIN_SIDES - 1, MARGIN_TOP + 150);

    assert!(line[0] < 60, "{line:?}");
    assert!((40..=120).contains(&line[3]), "{line:?}");
}

#[test]
fn the_dark_window_has_a_light_line_just_inside_its_edge() {
    let framed = framed(
        &window([38, 38, 40]),
        WindowAppearance::Dark,
        TrafficLights::standard(),
    );

    let rim = in_window(&framed, 0, 150);
    let inside = in_window(&framed, 20, 150);

    assert!(rim[0] > 100, "{rim:?}");
    assert_eq!(inside.0, [38, 38, 40, 255]);
}

// =========================================================
// The window buttons
// =========================================================

#[test]
fn the_buttons_are_red_yellow_and_green_with_the_pitch_of_macos() {
    let lights = TrafficLights::standard();
    let framed = framed(&window([240, 240, 240]), WindowAppearance::Dark, lights);

    for (index, expected) in [[255, 85, 77], [255, 189, 45], [41, 201, 63]]
        .into_iter()
        .enumerate()
    {
        let (x, y) = button_centre(lights, index as u32);
        assert_eq!(
            channels(in_window(&framed, x, y)),
            expected,
            "button {index}"
        );
    }
    let (first, _) = button_centre(lights, 0);
    let (second, _) = button_centre(lights, 1);
    assert_eq!(second - first, (BUTTON_PITCH * SCALE) as u32);
}

#[test]
fn a_button_is_as_wide_as_a_macos_button() {
    let lights = TrafficLights::standard();
    let framed = framed(&window([240, 240, 240]), WindowAppearance::Dark, lights);
    let (centre_x, centre_y) = button_centre(lights, 0);
    let half = (BUTTON_DIAMETER * SCALE / 2.0) as u32;

    assert_eq!(
        channels(in_window(&framed, centre_x + half - 2, centre_y)),
        [255, 85, 77]
    );
    assert_eq!(
        channels(in_window(&framed, centre_x + half + 2, centre_y)),
        [240, 240, 240]
    );
}

#[test]
fn the_light_buttons_have_a_darker_ring_and_the_dark_ones_none() {
    let lights = TrafficLights::standard();
    let (centre_x, centre_y) = button_centre(lights, 0);
    let edge = centre_x + (BUTTON_DIAMETER * SCALE / 2.0) as u32 - 1;

    let light = framed(&window([240, 240, 240]), WindowAppearance::Light, lights);
    let dark = framed(&window([240, 240, 240]), WindowAppearance::Dark, lights);

    assert_eq!(channels(in_window(&light, edge, centre_y)), [224, 75, 68]);
    assert_eq!(channels(in_window(&dark, edge, centre_y)), [255, 85, 77]);
}

#[test]
fn a_disabled_close_button_is_grey_and_the_others_keep_their_colour() {
    let lights = TrafficLights::standard().with_close_disabled();
    let framed = framed(&window([240, 240, 240]), WindowAppearance::Light, lights);

    let (close_x, close_y) = button_centre(lights, 0);
    let (minimise_x, minimise_y) = button_centre(lights, 1);
    let close = in_window(&framed, close_x, close_y);

    assert_eq!(close[0], close[1]);
    assert_eq!(close[1], close[2]);
    assert_eq!(
        channels(in_window(&framed, minimise_x, minimise_y)),
        [255, 189, 45]
    );
}

#[test]
fn a_position_given_to_gpui_puts_the_circle_that_far_from_the_top_and_left() {
    let lights = TrafficLights::placed_at(14.0, 14.0);
    let framed = framed(&window([240, 240, 240]), WindowAppearance::Dark, lights);

    // The circle's top edge is 14 points down, and its left edge 14 from
    // the left.
    let (centre_x, centre_y) = button_centre(lights, 0);
    assert_eq!(centre_y, 21 * SCALE as u32);
    assert_eq!(
        channels(in_window(&framed, 14 * SCALE as u32 + 2, centre_y)),
        [255, 85, 77]
    );
    assert_eq!(
        channels(in_window(&framed, 14 * SCALE as u32 - 3, centre_y)),
        [240, 240, 240]
    );
    assert_eq!(centre_x, (14.0 + 7.0) as u32 * SCALE as u32);
}

// =========================================================
// The title bar
// =========================================================

/// A title bar picture of 400 by 64 pixels in one colour.
fn bar(colour: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(400, 64, Rgba([colour[0], colour[1], colour[2], 255]))
}

#[test]
fn the_stacked_picture_is_the_bar_the_hairline_and_the_content_one_above_the_other() {
    let stacked = stack_title_bar(
        &bar([255, 255, 255]),
        &window([30, 60, 90]),
        WindowAppearance::Light,
    );

    assert_eq!(stacked.dimensions(), (400, 64 + 1 + 300));
    assert_eq!(
        stacked.get_pixel(200, 0).0,
        [255, 255, 255, 255],
        "the bar's first row"
    );
    assert_eq!(
        stacked.get_pixel(200, 63).0,
        [255, 255, 255, 255],
        "the bar's last row"
    );
    assert_eq!(
        stacked.get_pixel(200, 65).0,
        [30, 60, 90, 255],
        "the content's first row"
    );
    assert_eq!(
        stacked.get_pixel(200, 364).0,
        [30, 60, 90, 255],
        "the content's last row"
    );
}

#[test]
fn the_hairline_between_bar_and_content_has_the_grey_of_each_appearance() {
    for (appearance, expected) in [
        (WindowAppearance::Light, [227, 227, 227]),
        (WindowAppearance::Dark, [41, 41, 41]),
    ] {
        let stacked = stack_title_bar(&bar([255, 255, 255]), &window([30, 60, 90]), appearance);

        assert_eq!(
            channels(*stacked.get_pixel(200, 64)),
            expected,
            "{appearance:?}"
        );
        assert_eq!(
            stacked.get_pixel(0, 64)[3],
            255,
            "{appearance:?}: across the whole width"
        );
        assert_eq!(stacked.get_pixel(399, 64)[3], 255);
    }
}

#[test]
fn a_bar_of_another_width_than_the_content_is_refused() {
    let result = std::panic::catch_unwind(|| {
        stack_title_bar(
            &RgbaImage::new(300, 64),
            &window([30, 60, 90]),
            WindowAppearance::Light,
        )
    });

    assert!(result.is_err(), "the bar must span the window");
}

#[test]
fn glyph_pixels_take_the_measured_title_colour_and_the_rest_the_measured_background() {
    for (appearance, background, title) in [
        (WindowAppearance::Light, [255, 255, 255], [89, 89, 89]),
        (WindowAppearance::Dark, [52, 47, 45], [176, 171, 169]),
    ] {
        let mut glyphs = RgbaImage::from_pixel(4, 1, Rgba([255, 255, 255, 255]));
        glyphs.put_pixel(1, 0, Rgba([0, 0, 0, 255]));

        let bar = tint_title(&glyphs, appearance);

        assert_eq!(
            channels(*bar.get_pixel(0, 0)),
            background,
            "{appearance:?}: clear"
        );
        assert_eq!(
            channels(*bar.get_pixel(1, 0)),
            title,
            "{appearance:?}: covered"
        );
        assert_eq!(bar.get_pixel(1, 0)[3], 255, "the bar is opaque");
    }
}

#[test]
fn an_antialiased_glyph_edge_mixes_the_two_colours_by_its_coverage() {
    let mut glyphs = RgbaImage::from_pixel(2, 1, Rgba([255, 255, 255, 255]));
    glyphs.put_pixel(0, 0, Rgba([102, 102, 102, 255]));

    let bar = tint_title(&glyphs, WindowAppearance::Light);

    // Coverage 0.6 between white (255) and the title's 89.
    assert_eq!(channels(*bar.get_pixel(0, 0)), [155, 155, 155]);
}

#[test]
fn the_title_bar_is_32_points_high_and_as_wide_as_the_content() {
    let bar = title_bar("Developer Tools", 400, WindowAppearance::Light);

    assert_eq!(bar.dimensions(), (400, (TITLE_BAR_HEIGHT * SCALE) as u32));
    assert_eq!(bar.height(), 64);
}

#[test]
fn the_title_bar_has_the_background_of_each_appearance_and_its_title_in_the_text_colour() {
    for (appearance, background, text_is_darker) in [
        (WindowAppearance::Light, [255, 255, 255], true),
        (WindowAppearance::Dark, [52, 47, 45], false),
    ] {
        let bar = title_bar("Developer Tools", 900, appearance);

        assert_eq!(
            channels(*bar.get_pixel(890, 5)),
            background,
            "{appearance:?}: the empty bar"
        );
        let title_left = (TITLE_LEFT * SCALE) as u32;
        let extreme = bar
            .enumerate_pixels()
            .filter(|(x, _, _)| *x >= title_left && *x < title_left + 240)
            .map(|(_, _, pixel)| i32::from(pixel[0]))
            .fold(
                if text_is_darker { i32::MAX } else { i32::MIN },
                |extreme, value| {
                    if text_is_darker {
                        extreme.min(value)
                    } else {
                        extreme.max(value)
                    }
                },
            );
        let differs = (extreme - i32::from(background[0])).abs();
        assert!(
            differs > 60,
            "{appearance:?}: the title is not drawn, {extreme}"
        );
    }
}

#[test]
fn the_title_starts_after_the_buttons_and_leaves_the_left_of_the_bar_clear() {
    let bar = title_bar("Developer Tools", 900, WindowAppearance::Light);
    let title_left = (TITLE_LEFT * SCALE) as u32;

    let ink = |range: std::ops::Range<u32>| {
        bar.enumerate_pixels()
            .any(|(x, _, pixel)| range.contains(&x) && pixel[0] < 200)
    };

    assert!(
        !ink(0..title_left - 4),
        "nothing left of the title: the buttons are not part of the bar"
    );
    assert!(
        ink(title_left..title_left + 240),
        "the title lies at its offset"
    );
    assert!(
        title_left as f32 > (DEFAULT_LEFT + 2.0 * BUTTON_PITCH + BUTTON_DIAMETER) * SCALE,
        "the title starts to the right of the zoom button"
    );
}

#[test]
fn the_default_buttons_sit_on_the_title_bars_middle_line() {
    let middle = TITLE_BAR_HEIGHT / 2.0;

    assert!(
        (TrafficLights::standard().centre_y - middle).abs() < 0.5,
        "the buttons of a default bar are centred on it"
    );
}

#[test]
fn a_window_with_a_title_bar_has_its_buttons_on_the_bar_in_the_framed_picture() {
    let titled = with_title_bar(
        &window([240, 240, 240]),
        "Software Update",
        WindowAppearance::Dark,
    );
    let lights = TrafficLights::standard();

    let framed = framed(&titled, WindowAppearance::Dark, lights);

    let (x, y) = button_centre(lights, 0);
    assert_eq!(channels(in_window(&framed, x, y)), [255, 85, 77]);
    assert_eq!(
        framed.dimensions(),
        (
            400 + 2 * MARGIN_SIDES,
            64 + 1 + 300 + MARGIN_TOP + MARGIN_BOTTOM
        ),
        "the bar adds its height and the hairline"
    );
    assert_eq!(
        channels(in_window(&framed, 200, 64 + 1 + 150)),
        [240, 240, 240],
        "the content lies below the bar"
    );
}

// =========================================================
// Writing
// =========================================================

#[test]
fn the_samples_are_written_in_both_framings_and_both_appearances() {
    let directory = tempfile::tempdir().expect("the temporary directory can be created");
    let target = directory.path().join("nested");

    write_window_samples(
        &target,
        "window-demo",
        TrafficLights::standard(),
        |appearance| {
            window(if appearance == WindowAppearance::Dark {
                [30, 30, 30]
            } else {
                [240, 240, 240]
            })
        },
    );

    for framing in ["plain", "framed"] {
        for appearance in ["light", "dark"] {
            let path = target.join(format!("window-demo-{framing}-{appearance}.png"));
            let picture = image::open(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
                .to_rgba8();
            let expected = if framing == "plain" {
                (400, 300)
            } else {
                (400 + 2 * MARGIN_SIDES, 300 + MARGIN_TOP + MARGIN_BOTTOM)
            };
            assert_eq!(picture.dimensions(), expected, "{path:?}");
        }
    }
}

#[test]
fn framed_samples_write_one_framed_picture_per_appearance() {
    let directory = tempfile::tempdir().expect("the temporary directory can be created");
    let target = directory.path().join("nested");

    write_framed_samples(
        &target,
        "settings-demo",
        TrafficLights::standard(),
        |appearance| {
            window(if appearance == WindowAppearance::Dark {
                [30, 30, 30]
            } else {
                [240, 240, 240]
            })
        },
    );

    let mut written: Vec<String> = std::fs::read_dir(&target)
        .expect("the gallery directory exists")
        .map(|entry| {
            entry
                .expect("the entry reads")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    written.sort();
    assert_eq!(
        written,
        ["settings-demo-dark.png", "settings-demo-light.png"],
        "no plain picture beside the framed ones"
    );
    for appearance in ["light", "dark"] {
        let picture = image::open(target.join(format!("settings-demo-{appearance}.png")))
            .expect("the picture reads")
            .to_rgba8();
        assert_eq!(
            picture.dimensions(),
            (400 + 2 * MARGIN_SIDES, 300 + MARGIN_TOP + MARGIN_BOTTOM)
        );
    }
    let dark = image::open(target.join("settings-demo-dark.png"))
        .expect("the picture reads")
        .to_rgba8();
    assert_eq!(
        channels(in_window(&dark, 200, 150)),
        [30, 30, 30],
        "the dark picture holds the window drawn for the dark appearance"
    );
}
