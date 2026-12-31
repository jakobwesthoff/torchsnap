// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use torchsnap_platform::fake::Fake;

use super::*;

/// One content of every format, in core's and in the platform's types.
fn every_format() -> (Vec<ClipContent>, Vec<platform::ClipContent>) {
    let text = "plain".to_owned();
    let html = "<b>bold</b>".to_owned();
    let rtf = r"{\rtf1 rich}".to_owned();
    let paths = vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")];
    let png = vec![0x89, b'P', b'N', b'G'];
    (
        vec![
            ClipContent::Text(text.clone()),
            ClipContent::Html(html.clone()),
            ClipContent::Rtf(rtf.clone()),
            ClipContent::Files(paths.clone()),
            ClipContent::Image {
                format: ImageFormat::Png,
                bytes: png.clone(),
            },
            ClipContent::Image {
                format: ImageFormat::Jpeg,
                bytes: png.clone(),
            },
            ClipContent::Image {
                format: ImageFormat::Other("image/heic".to_owned()),
                bytes: png.clone(),
            },
        ],
        vec![
            platform::ClipContent::Text(text),
            platform::ClipContent::Html(html),
            platform::ClipContent::Rtf(rtf),
            platform::ClipContent::Files(paths),
            platform::ClipContent::Image {
                format: platform::ImageFormat::Png,
                bytes: png.clone(),
            },
            platform::ClipContent::Image {
                format: platform::ImageFormat::Jpeg,
                bytes: png.clone(),
            },
            platform::ClipContent::Image {
                format: platform::ImageFormat::Other("image/heic".to_owned()),
                bytes: png,
            },
        ],
    )
}

/// Starts a watch on `fake` that keeps every change it reports.
fn watched(fake: &Fake) -> (WatchHandle, Arc<Mutex<Vec<ClipboardChange>>>) {
    let changes: Arc<Mutex<Vec<ClipboardChange>>> = Arc::default();
    let into = Arc::clone(&changes);
    let watch = watch(
        fake.platform().clipboard.as_ref(),
        Box::new(move |change| {
            into.lock().expect("not poisoned").push(change);
        }),
    )
    .expect("the fake watches");
    (watch, changes)
}

#[test]
fn a_watched_change_reaches_core_with_every_format_and_its_source() {
    let fake = Fake::new();
    let (_watch, changes) = watched(&fake);
    let (core, platform) = every_format();

    fake.copy(platform::ClipboardChange {
        contents: platform,
        origin: platform::ContentOrigin {
            source_app: Some("com.example.notes".to_owned()),
            ..Default::default()
        },
    });

    assert_eq!(
        *changes.lock().expect("not poisoned"),
        [ClipboardChange {
            contents: core,
            origin: ContentOrigin {
                source_app: Some("com.example.notes".to_owned()),
                ..Default::default()
            },
        }]
    );
}

#[test]
fn every_mark_of_a_change_reaches_core() {
    let fake = Fake::new();
    let (_watch, changes) = watched(&fake);
    let unmarked = platform::ContentOrigin::default;

    for origin in [
        platform::ContentOrigin {
            own_write: true,
            ..unmarked()
        },
        platform::ContentOrigin {
            concealed: true,
            ..unmarked()
        },
        platform::ContentOrigin {
            transient: true,
            ..unmarked()
        },
        platform::ContentOrigin {
            auto_generated: true,
            ..unmarked()
        },
    ] {
        fake.copy(platform::ClipboardChange {
            contents: Vec::new(),
            origin,
        });
    }

    let origins: Vec<ContentOrigin> = changes
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|change| change.origin.clone())
        .collect();
    assert_eq!(
        origins,
        [
            ContentOrigin {
                own_write: true,
                ..Default::default()
            },
            ContentOrigin {
                concealed: true,
                ..Default::default()
            },
            ContentOrigin {
                transient: true,
                ..Default::default()
            },
            ContentOrigin {
                auto_generated: true,
                ..Default::default()
            },
        ]
    );
}

#[test]
fn dropping_the_handle_ends_the_platforms_watch() {
    let fake = Fake::new();
    let (watch, _changes) = watched(&fake);
    assert!(!fake.state().clipboard_watchers.is_empty());

    drop(watch);

    assert!(fake.state().clipboard_watchers.is_empty());
}

#[test]
fn a_write_hands_the_platform_every_format_and_each_mark() {
    let fake = Fake::new();
    let (core, platform) = every_format();

    for (own_write, concealed) in [(true, false), (false, true)] {
        write(
            fake.platform().clipboard.as_ref(),
            core.clone(),
            &WriteMarks {
                own_write,
                concealed,
            },
        )
        .expect("the fake writes");

        let written = fake.state().clipboard.clone().expect("a write arrived");
        assert_eq!(written.contents, platform);
        assert_eq!(
            written.marks,
            platform::WriteMarks {
                own_write,
                concealed,
            }
        );
    }
}

#[test]
fn a_clipboard_that_fails_keeps_the_platforms_error() {
    let fake = Fake::new();
    fake.fail("Clipboard::watch");
    fake.fail("Clipboard::write");
    let clipboard = fake.platform().clipboard;

    let errors = [
        watch(clipboard.as_ref(), Box::new(|_| {}))
            .map(drop)
            .expect_err("the watch fails"),
        write(clipboard.as_ref(), every_format().0, &WriteMarks::default())
            .expect_err("the write fails"),
    ];

    assert!(errors[0].to_string().contains("Clipboard::watch"));
    assert!(errors[1].to_string().contains("Clipboard::write"));
}

/// The platform crate may not depend on the gadget crates, so it has a
/// constant of its own for the bound on one copy.
#[test]
fn the_platform_and_the_gadgets_bound_a_copy_alike() {
    assert_eq!(
        platform::MAX_CHANGE_BYTES as u64,
        torchsnap_gadget_ui::limits::MAX_CHANGE_BYTES
    );
}
