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

#[test]
fn the_site_folder_lies_inside_the_gallery_directory() {
    assert_eq!(site_dir(Path::new("/gallery")), Path::new("/gallery/site"));
}

#[test]
fn a_site_picture_keeps_the_docs_file_name_inside_the_site_folder() {
    let directory = tempfile::tempdir().expect("the temporary directory can be created");

    write_both(&site_dir(directory.path()), "mascot-cosplay", |_| {
        RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]))
    });

    for suffix in ["light", "dark"] {
        let file = directory
            .path()
            .join("site")
            .join(format!("mascot-cosplay-{suffix}.png"));
        assert!(file.is_file(), "{} is missing", file.display());
    }
    assert!(!directory.path().join("mascot-cosplay-light.png").exists());
}
