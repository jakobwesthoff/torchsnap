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

#[test]
fn a_heroicon_by_path_keeps_the_path_as_given() {
    let IconSource::Hero(path) = Icon::hero_path("heroicons/power.svg").source else {
        panic!("a hero icon");
    };
    assert_eq!(path.as_ref(), "heroicons/power.svg");
}

#[test]
fn an_emoji_is_drawn_at_80_percent_of_its_box() {
    assert_eq!(Icon::emoji("🧮").emoji_font_size(), 16.0);
    assert_eq!(Icon::emoji("🧮").size(50.).emoji_font_size(), 40.0);
}
