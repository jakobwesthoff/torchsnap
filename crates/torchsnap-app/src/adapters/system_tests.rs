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

// ---- system actions --------------------------------------------

const EVERY_ACTION: [SystemAction; 9] = [
    SystemAction::LockScreen,
    SystemAction::Sleep,
    SystemAction::Restart,
    SystemAction::ShutDown,
    SystemAction::LogOut,
    SystemAction::ToggleDarkMode,
    SystemAction::EmptyTrash,
    SystemAction::StartScreenSaver,
    SystemAction::EjectDisc,
];

fn actions_on(fake: &Fake, features: Features) -> PlatformSystemActions {
    fake.state().features = features;
    PlatformSystemActions::new(&fake.platform())
}

#[test]
fn every_feature_offers_every_action_session_first() {
    let actions = actions_on(&Fake::new(), Features::ALL);

    assert_eq!(actions.available(), EVERY_ACTION);
}

#[test]
fn a_platform_without_the_features_offers_no_action() {
    let actions = actions_on(&Fake::new(), Features::NONE);

    assert!(actions.available().is_empty());
}

#[test]
fn each_feature_offers_only_its_own_actions() {
    let fake = Fake::new();
    let cases = [
        (
            Features {
                user_session: true,
                ..Features::NONE
            },
            vec![
                SystemAction::LockScreen,
                SystemAction::Sleep,
                SystemAction::Restart,
                SystemAction::ShutDown,
                SystemAction::LogOut,
            ],
        ),
        (
            Features {
                dark_mode: true,
                ..Features::NONE
            },
            vec![SystemAction::ToggleDarkMode],
        ),
        (
            Features {
                trash: true,
                ..Features::NONE
            },
            vec![SystemAction::EmptyTrash],
        ),
        (
            Features {
                screen_saver: true,
                ..Features::NONE
            },
            vec![SystemAction::StartScreenSaver],
        ),
        (
            Features {
                disc_drive: true,
                ..Features::NONE
            },
            vec![SystemAction::EjectDisc],
        ),
    ];

    for (features, expected) in cases {
        assert_eq!(
            actions_on(&fake, features).available(),
            expected,
            "{features:?}"
        );
    }
}

#[test]
fn each_action_reaches_its_platform_service() {
    let fake = Fake::new();
    let actions = actions_on(&fake, Features::ALL);

    for action in EVERY_ACTION {
        actions.run(action).expect("the fake takes every request");
    }

    assert_eq!(
        fake.calls(),
        [
            "UserSession::lock_screen",
            "UserSession::sleep",
            "UserSession::restart",
            "UserSession::shut_down",
            "UserSession::log_out",
            "DarkMode::is_enabled",
            "DarkMode::set_enabled true",
            "Trash::empty",
            "ScreenSaver::start",
            "DiscDrive::eject",
        ]
    );
}

#[test]
fn a_refused_action_fails_with_the_platforms_words() {
    let fake = Fake::new();
    fake.fail("Trash::empty");
    let actions = actions_on(&fake, Features::ALL);

    let error = actions
        .run(SystemAction::EmptyTrash)
        .expect_err("the fake refuses");

    let text = format!("{error:#}");
    assert!(text.contains("Trash::empty failed"), "{text}");
    assert!(text.contains("set to fail by the test"), "{text}");
}
