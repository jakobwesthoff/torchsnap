// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::primitive::style;
use crate::test_support::{both_themes, laid_out_height};
use crate::theme::{IconStep, Metrics};
use torchsnap_ui_kit::tokens::Step;

fn decoded_square(side: u32) -> Arc<RenderImage> {
    let pixels = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 30, 30, 255]));
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

#[gpui::test]
fn every_source_fills_a_box_of_its_size(cx: &mut TestAppContext) {
    let builders: [fn() -> Icon; 4] = [
        || Icon::hero(&HeroIconAssets::new(), "power"),
        Icon::fallback,
        || Icon::emoji("🧮"),
        // A favicon or an app icon: decoded by the caller at the drawn
        // size.
        || Icon::image(decoded_square(40)),
    ];
    for build in builders {
        let height = laid_out_height(cx, move || build().into_any_element());
        assert_eq!(height, f32::from(Metrics::standard().icon_md));
        let height = laid_out_height(cx, move || build().size(IconStep::Xl).into_any_element());
        assert_eq!(height, f32::from(Metrics::standard().icon_xl));
    }
}

#[gpui::test]
fn a_drawn_heroicon_is_found_by_its_path(cx: &mut TestAppContext) {
    let (_, cx) = crate::test_support::probe(cx, || {
        Icon::hero(&HeroIconAssets::new(), "check").into_any_element()
    });
    assert!(cx.debug_bounds("heroicons/check.svg").is_some());
    assert!(cx.debug_bounds("heroicons/x-mark.svg").is_none());
}

#[test]
fn an_unknown_name_shows_the_fallback() {
    let icon = Icon::hero(&HeroIconAssets::new(), "no-such-icon");
    let IconSource::Hero(path) = icon.source else {
        panic!("a hero icon");
    };
    assert_eq!(path.as_ref(), FALLBACK_ICON_PATH);
}

#[test]
fn a_heroicon_by_path_keeps_the_path_as_given() {
    let IconSource::Hero(path) = Icon::hero_path("heroicons/power.svg").source else {
        panic!("a hero icon");
    };
    assert_eq!(path.as_ref(), "heroicons/power.svg");
}

#[test]
fn an_emoji_is_drawn_at_80_percent_of_its_box() {
    let metrics = Metrics::standard();
    assert_eq!(Icon::emoji("🧮").emoji_font_size(&metrics), 16.0);
    let large = Icon::emoji("🧮").size(IconStep::Xl);
    assert_eq!(large.emoji_font_size(&metrics), 36.0 * 0.8);
}

/// What the retired `IconTone` drew, as the wire colour that replaced it:
/// an icon is secondary unless told otherwise, and the accent icon is the
/// solid accent (step 9), not the accent text of a label.
#[test]
fn the_colours_that_replaced_the_icon_tones_draw_what_they_drew() {
    for theme in both_themes() {
        let p = theme.colors;
        let table = [
            ("Primary", Color::Text, p.text),
            ("Secondary", Icon::DEFAULT_COLOR, p.text_secondary),
            ("Muted", Color::TextMuted, p.text_muted),
            ("Accent", Color::Accent(Step::of(9)), p.accent),
        ];
        for (tone, color, drawn) in table {
            assert_eq!(style::colour(color, &theme), drawn, "{tone}");
        }
    }
}

#[test]
fn an_icon_is_secondary_until_given_a_colour_and_the_fallback_is_muted() {
    assert_eq!(Icon::emoji("🧮").color, Color::TextSecondary);
    assert_eq!(Icon::emoji("🧮").color(Color::Text).color, Color::Text);
    assert_eq!(Icon::fallback().color, Color::TextMuted);
}
