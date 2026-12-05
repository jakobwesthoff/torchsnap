// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn write_both_writes_each_appearance_to_the_directory() {
    let directory = tempfile::tempdir().expect("the temporary directory can be created");
    let gallery = directory.path().join("nested").join("gallery");

    write_both(&gallery, "weather", |appearance| {
        let shade = if appearance == WindowAppearance::Dark {
            10
        } else {
            240
        };
        RgbaImage::from_pixel(2, 2, image::Rgba([shade, shade, shade, 255]))
    });

    let light = image::open(gallery.join("weather-light.png")).expect("the light PNG exists");
    let dark = image::open(gallery.join("weather-dark.png")).expect("the dark PNG exists");
    assert_eq!(light.to_rgba8().get_pixel(0, 0).0, [240, 240, 240, 255]);
    assert_eq!(dark.to_rgba8().get_pixel(0, 0).0, [10, 10, 10, 255]);
}
