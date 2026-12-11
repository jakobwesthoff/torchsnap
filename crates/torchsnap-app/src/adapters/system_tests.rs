// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::path::PathBuf;

use torchsnap_platform::fake::Fake;

use super::*;

fn png(side: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(side, side, image::Rgba([9, 8, 7, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode a PNG");
    bytes.into_inner()
}

// ---- pasteboard marks ------------------------------------------

#[test]
fn the_concealed_type_marks_the_content_as_sensitive() {
    let fake = Fake::new();
    let marks = PasteboardMarks::new(fake.platform().clipboard);
    assert!(!marks.is_sensitive());

    fake.state()
        .clipboard_types
        .insert("org.nspasteboard.ConcealedType".to_owned());

    assert!(marks.is_sensitive());
    assert!(!marks.is_self_written());
}

#[test]
fn the_self_write_type_marks_the_content_as_written_by_torchsnap() {
    let fake = Fake::new();
    let marks = PasteboardMarks::new(fake.platform().clipboard);
    fake.state()
        .clipboard_types
        .insert("app.torchsnap.clipboard-self-write".to_owned());

    assert!(marks.is_self_written());
    assert!(!marks.is_sensitive());
    assert_eq!(
        marks.ownership_marker_type(),
        Some("app.torchsnap.clipboard-self-write")
    );
}

#[test]
fn a_pasteboard_that_cannot_answer_counts_as_unmarked() {
    let fake = Fake::new();
    fake.state()
        .clipboard_types
        .insert("org.nspasteboard.ConcealedType".to_owned());
    fake.fail("Clipboard::has_type");
    let marks = PasteboardMarks::new(fake.platform().clipboard);

    assert!(!marks.is_sensitive());
    assert!(!marks.is_self_written());
}

// ---- application lookup ----------------------------------------

fn lookup_of(fake: &Fake) -> PlatformAppLookup {
    let platform = fake.platform();
    PlatformAppLookup::new(platform.applications, platform.icons)
}

#[test]
fn an_application_is_found_by_its_bundle_identifier() {
    let fake = Fake::new();
    fake.state().applications.insert(
        "com.example.notes".to_owned(),
        PathBuf::from("/Applications/Notes.app"),
    );
    let lookup = lookup_of(&fake);

    assert_eq!(
        lookup.path_for_identifier("com.example.notes"),
        Some("/Applications/Notes.app".to_owned())
    );
    assert_eq!(lookup.path_for_identifier("com.example.missing"), None);
}

#[test]
fn a_failed_lookup_finds_no_application() {
    let fake = Fake::new();
    fake.fail("ApplicationLookup::path_for_bundle_identifier");

    assert_eq!(
        lookup_of(&fake).path_for_identifier("com.example.notes"),
        None
    );
}

#[test]
fn the_icon_of_an_application_is_the_decoded_icon_the_platform_draws() {
    let fake = Fake::new();
    fake.state().file_icons.insert(
        PathBuf::from("/Applications/Notes.app"),
        torchsnap_platform::IconImage::Png(png(512)),
    );

    let icon = lookup_of(&fake)
        .icon_for_path("/Applications/Notes.app")
        .expect("the platform draws the icon")
        .expect("there is an icon");

    assert_eq!((icon.width(), icon.height()), (512, 512));
}

#[test]
fn an_application_the_platform_cannot_draw_fails_with_its_path() {
    let error = lookup_of(&Fake::new())
        .icon_for_path("/Applications/Missing.app")
        .expect_err("the fake has no icon");

    assert!(
        format!("{error:#}").contains("/Applications/Missing.app"),
        "{error:#}"
    );
}

/// The icons gadgets show come from the platform's `Icons`, which draws
/// the representation AppKit picks for 256 points (512 px on a Retina
/// display). The icon cache stores 256 px, so the picture it resizes from
/// must not be smaller. Core once took the natural size of the NSImage,
/// which was only 64 px for common applications, and the cache scaled that
/// up to a blurry icon.
#[cfg(target_os = "macos")]
#[test]
fn the_real_finder_icon_is_at_least_as_large_as_the_icon_cache_stores() {
    let lookup = PlatformAppLookup::new(
        Arc::new(torchsnap_platform::macos::application_lookup::MacApplicationLookup),
        Arc::new(torchsnap_platform::macos::icons::MacIcons),
    );
    let path = lookup
        .path_for_identifier("com.apple.finder")
        .expect("Finder is registered on every Mac");

    let icon = lookup
        .icon_for_path(&path)
        .expect("the platform draws the icon")
        .expect("Finder has an icon");

    assert!(
        icon.width() >= 256 && icon.height() >= 256,
        "{}x{}",
        icon.width(),
        icon.height()
    );
    let processed = torchsnap_gadget_services::images::icons::process_icon(icon)
        .expect("the cache processes it");
    let stored = image::load_from_memory(&processed).expect("a WebP");
    assert_eq!((stored.width(), stored.height()), (256, 256));
}

// ---- script runner ---------------------------------------------

#[test]
fn a_script_goes_to_the_platform() {
    let fake = Fake::new();
    fake.state()
        .script_outputs
        .insert("return 1".to_owned(), "1".to_owned());
    let scripts = PlatformScripts::new(fake.platform().scripts);

    scripts
        .run_script("return 1")
        .expect("the platform runs it");

    assert_eq!(fake.calls(), ["Scripts::run_apple_script return 1"]);
}

#[test]
fn a_failing_script_fails_with_the_platforms_words() {
    let fake = Fake::new();
    let scripts = PlatformScripts::new(fake.platform().scripts);

    let error = scripts
        .run_script("return 2")
        .expect_err("no output is set");

    let text = format!("{error:#}");
    assert!(text.contains("run the script"), "{text}");
    assert!(text.contains("no output set for the script"), "{text}");
}
