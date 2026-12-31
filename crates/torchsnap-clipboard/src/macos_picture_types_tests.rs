// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// The type read of a copy whose program offered `own`, without files.
fn read_of(own: &[&str]) -> Option<String> {
    chosen(own, false)
}

fn chosen(own: &[&str], files_copied: bool) -> Option<String> {
    let own: Vec<String> = own.iter().map(|&name| name.to_owned()).collect();
    picture_type(&own, files_copied).map(str::to_owned)
}

#[test]
fn a_type_of_a_format_wins_over_the_order_of_the_program() {
    for (own, read) in [
        (["public.tiff", "public.jpeg"], "public.jpeg"),
        (["org.webmproject.webp", "public.png"], "public.png"),
        (
            ["public.jpeg", "org.webmproject.webp"],
            "org.webmproject.webp",
        ),
        (["com.compuserve.gif", "public.jpeg"], "public.jpeg"),
        (["public.tiff", "com.compuserve.gif"], "com.compuserve.gif"),
        (["com.microsoft.bmp", "public.tiff"], "public.tiff"),
        (["public.heic", "com.microsoft.bmp"], "com.microsoft.bmp"),
    ] {
        assert_eq!(read_of(&own).as_deref(), Some(read), "{own:?}");
    }
}

#[test]
fn without_a_type_of_a_format_the_first_of_the_program_is_read() {
    assert_eq!(
        read_of(&["public.heic", "public.avif"]).as_deref(),
        Some("public.heic")
    );
    assert_eq!(read_of(&[]), None);
}

/// Finder copies a file's icon beside the file.
#[test]
fn the_icon_beside_copied_files_is_no_picture_of_the_copy() {
    assert_eq!(chosen(&["com.apple.icns"], true), None);
    assert_eq!(
        chosen(&["com.apple.icns", "public.png"], true).as_deref(),
        Some("public.png")
    );
    assert_eq!(
        chosen(&["com.apple.icns"], false).as_deref(),
        Some("com.apple.icns")
    );
}

#[test]
fn a_name_past_the_bound_of_the_api_is_not_read() {
    let longest = "a".repeat(255);
    let longer = "a".repeat(256);

    assert_eq!(read_of(&[&longest]), Some(longest.clone()));
    assert_eq!(read_of(&[&longer]), None);
    assert_eq!(
        read_of(&[&longer, "public.heic"]).as_deref(),
        Some("public.heic")
    );
}

/// What is read under a name is written under it again.
#[test]
fn a_type_name_and_its_format_lead_back_to_each_other() {
    for (format, name) in [
        (ImageFormat::Png, "public.png"),
        (ImageFormat::Webp, "org.webmproject.webp"),
        (ImageFormat::Jpeg, "public.jpeg"),
        (ImageFormat::Gif, "com.compuserve.gif"),
        (ImageFormat::Tiff, "public.tiff"),
        (ImageFormat::Bmp, "com.microsoft.bmp"),
        (ImageFormat::Other("public.heic".to_owned()), "public.heic"),
    ] {
        assert_eq!(type_of(&format), name);
        assert_eq!(format_of(name), format);
    }
}
