// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::test_support::laid_out_height;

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
        assert_eq!(height, Icon::DEFAULT_SIZE);
        let height = laid_out_height(cx, move || build().size(36.).into_any_element());
        assert_eq!(height, 36.0);
    }
}

#[test]
fn an_unknown_name_shows_the_fallback() {
    let icon = Icon::hero(&HeroIconAssets::new(), "no-such-icon");
    let IconSource::Hero(path) = icon.source else {
        panic!("a hero icon");
    };
    assert_eq!(path.as_ref(), FALLBACK_ICON_PATH);
}

#[gpui::test]
fn the_list_box_is_36_points_for_every_source_and_a_pending_one(cx: &mut TestAppContext) {
    let builders: [fn() -> Icon; 5] = [
        || Icon::hero_path("heroicons/power.svg"),
        Icon::fallback,
        || Icon::emoji("🧮"),
        || Icon::image(decoded_square(72)),
        Icon::pending,
    ];
    for build in builders {
        let height = laid_out_height(cx, move || build().list_box().into_any_element());
        assert_eq!(height, Icon::LIST_SIZE);
        assert_eq!(Icon::LIST_SIZE, 36.0);
    }
}

#[gpui::test]
fn a_pending_icon_keeps_the_box_of_its_size(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || Icon::pending().into_any_element());
    assert_eq!(height, Icon::DEFAULT_SIZE);
    let height = laid_out_height(cx, || Icon::pending().size(50.).into_any_element());
    assert_eq!(height, 50.0);
}

#[test]
fn a_list_box_draws_a_heroicon_at_28_and_an_emoji_at_24() {
    let hero = Icon::hero_path("heroicons/power.svg").list_box();
    assert_eq!((hero.size, hero.glyph), (36.0, Some(28.0)));
    let emoji = Icon::emoji("🧮").list_box();
    assert_eq!(emoji.emoji_size, Some(24.0));
    let plain = Icon::emoji("🧮");
    assert_eq!((plain.glyph, plain.emoji_size), (None, None));
}

#[test]
fn a_heroicon_by_path_keeps_the_path_as_given() {
    let IconSource::Hero(path) = Icon::hero_path("heroicons/power.svg").source else {
        panic!("a hero icon");
    };
    assert_eq!(path.as_ref(), "heroicons/power.svg");
}

#[test]
fn an_emoji_is_drawn_at_80_percent_of_its_box_unless_the_list_box_fixes_it() {
    assert_eq!(Icon::emoji("🧮").emoji_font_size(), 16.0);
    assert_eq!(Icon::emoji("🧮").size(50.).emoji_font_size(), 40.0);
    assert_eq!(Icon::emoji("🧮").list_box().emoji_font_size(), 24.0);
}
