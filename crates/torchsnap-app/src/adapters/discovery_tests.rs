// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::path::PathBuf;

use torchsnap_base::error::Chain;
use torchsnap_platform::IconImage;
use torchsnap_platform::fake::Fake;

use super::*;

fn png(side: u32) -> IconImage {
    let image = image::RgbaImage::from_pixel(side, side, image::Rgba([1, 2, 3, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode a PNG");
    IconImage::Png(bytes.into_inner())
}

const SAFARI: &str = "/Applications/Safari.app";

#[test]
fn an_icon_is_the_decoded_file_icon_at_the_cache_size() {
    let fake = Fake::new();
    fake.state()
        .file_icons
        .insert(PathBuf::from(SAFARI), png(4));

    let icon = system_icon(fake.platform().icons.as_ref(), Path::new(SAFARI)).expect("drawn");

    let SystemIcon::Picture(picture) = icon else {
        panic!("{icon:?}");
    };
    assert_eq!((picture.width(), picture.height()), (4, 4));
    assert!(
        fake.calls()
            .contains(&format!("Icons::file_icon {SAFARI} {ICON_SIZE}")),
        "{:?}",
        fake.calls()
    );
}

#[test]
fn a_template_icon_is_handed_on_as_its_svg_file() {
    let fake = Fake::new();
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/apps/safari-symbolic.svg");
    fake.state()
        .file_icons
        .insert(PathBuf::from(SAFARI), IconImage::TemplateIcon(svg.clone()));

    let icon = system_icon(fake.platform().icons.as_ref(), Path::new(SAFARI)).expect("found");

    assert!(
        matches!(&icon, SystemIcon::TemplateIcon(file) if *file == svg),
        "{icon:?}"
    );
}

#[test]
fn a_template_icon_is_no_picture_where_a_picture_is_needed() {
    let fake = Fake::new();
    fake.state().file_icons.insert(
        PathBuf::from("/usr/share/applications/org.gnome.Terminal.desktop"),
        IconImage::TemplateIcon(PathBuf::from("/icons/terminal-symbolic.svg")),
    );

    let error = file_icon(
        fake.platform().icons.as_ref(),
        Path::new("/usr/share/applications/org.gnome.Terminal.desktop"),
    )
    .expect_err("no picture");

    assert_eq!(
        error.to_string(),
        "the icon of /usr/share/applications/org.gnome.Terminal.desktop is the template icon \
         /icons/terminal-symbolic.svg, which is no picture"
    );
}

#[test]
fn an_icon_that_cannot_be_drawn_is_an_error() {
    let fake = Fake::new();

    let error = system_icon(fake.platform().icons.as_ref(), Path::new(SAFARI))
        .expect_err("no icon was set");

    assert!(
        Chain(error.as_ref()).to_string().contains(SAFARI),
        "{error:#}"
    );
}
