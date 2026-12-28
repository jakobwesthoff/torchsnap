// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::error::{Chain, find_source};

#[test]
fn a_window_is_named_by_its_label_or_its_lower_case_name() {
    let names = [
        ("main", WindowId::Launcher),
        ("launcher", WindowId::Launcher),
        ("Launcher", WindowId::Launcher),
        ("settings", WindowId::Settings),
        ("devtools", WindowId::Console),
        ("console", WindowId::Console),
        ("update", WindowId::Update),
        ("welcome", WindowId::Welcome),
    ];
    for (name, id) in names {
        assert_eq!(WindowId::from_name(name), Some(id), "{name}");
    }
}

#[test]
fn every_window_kind_has_its_label_and_title() {
    let listed: Vec<(&str, &str)> = WindowId::ALL
        .into_iter()
        .map(|id| (id.label(), id.title()))
        .collect();

    assert_eq!(
        listed,
        [
            ("main", "Torchsnap"),
            ("settings", "Torchsnap Settings"),
            ("devtools", "Developer Tools"),
            ("update", "Software Update"),
            ("welcome", "Welcome to Torchsnap"),
        ]
    );
}

#[test]
fn a_shell_error_words_itself_as_it_always_did() {
    let window = WindowId::Console;
    let texts = [
        (
            ShellError::NotRegistered(window),
            "no window is registered as Console",
        ),
        (
            ShellError::WrongRequest(window),
            "the request does not open Console",
        ),
        (
            ShellError::NotOpen(window),
            "the Console window is not open",
        ),
        (
            ShellError::NoRenderer,
            "this build cannot render a window to an image; build with the \
                 `window-screenshot` feature",
        ),
        (
            ShellError::Unavailable {
                window,
                reason: "collection is off".into(),
            },
            "the Console window did not open: collection is off",
        ),
        (
            ShellError::Gone { window },
            "the Console window did not open: the window was gone; the next open creates it",
        ),
        (
            ShellError::NotShown { window },
            "the Console window did not open: the panel could not be placed and shown",
        ),
    ];
    for (error, text) in texts {
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn an_open_failure_keeps_the_cause_after_the_colon() {
    let error = ShellError::OpenFailed {
        window: WindowId::Console,
        source: anyhow::anyhow!("no display").into(),
    };

    assert_eq!(error.to_string(), "the Console window did not open");
    assert_eq!(
        Chain(&error).to_string(),
        "the Console window did not open: no display"
    );
}

#[test]
fn a_screenshot_that_cannot_be_written_names_the_file_and_keeps_the_image_error() {
    let cause = image::ImageError::IoError(std::io::Error::other("disk full"));
    let cause_text = cause.to_string();
    let error = ShellError::ScreenshotNotWritten {
        window: WindowId::Console,
        path: "/tmp/x.png".into(),
        source: cause,
    };

    assert_eq!(
        Chain(&error).to_string(),
        format!("cannot write the screenshot of the Console window to /tmp/x.png: {cause_text}")
    );
    assert!(find_source::<image::ImageError>(&error).is_some());
}

#[test]
fn an_unknown_or_empty_name_is_no_window() {
    assert_eq!(WindowId::from_name("nope"), None);
    assert_eq!(WindowId::from_name(""), None);
}

#[test]
fn every_label_names_its_own_window() {
    for id in [
        WindowId::Launcher,
        WindowId::Settings,
        WindowId::Console,
        WindowId::Update,
        WindowId::Welcome,
    ] {
        assert_eq!(WindowId::from_name(id.label()), Some(id));
    }
}
