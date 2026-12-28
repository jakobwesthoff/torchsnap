// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::{address, gid};
use std::sync::LazyLock;
use torchsnap_gadget_services::host_api::entry_store::SearchOrder;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

use super::*;
use crate::ports::launcher::ViewTree;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_services::host_api::commands::types::ViewRequest;

#[test]
fn an_action_that_cannot_be_undone_reaches_the_launcher_so() {
    let actions = core_types::EntryActions::new()
        .primary("Empty", "empty".to_owned())
        .destructive(Slot::Primary)
        .secondary("Show", "show".to_owned());
    assert_eq!(
        convert_actions(&actions),
        [
            crate::ports::launcher::Action::labeled(Slot::Primary, "Empty").destructive(),
            crate::ports::launcher::Action::labeled(Slot::Secondary, "Show"),
        ]
    );
}

#[test]
fn the_favicons_of_one_website_decode_in_that_websites_share() {
    use torchsnap_gadget_services::images::image_pool::DecodeSource;
    use torchsnap_gadget_services::network::website_metadata::favicon_url::host_favicon_url;
    use torchsnap_storage::StorageKey;
    let fixture = fixture(&[]);
    for url in [
        "https://cdn.example.com/a.svg",
        "https://cdn.example.com/b.svg",
    ] {
        let key = StorageKey::new(url).to_string();
        fixture.favicons.learn_website(&key, url);
        let favicon = asset(&host_favicon_url(&key, "svg"));
        assert_eq!(
            favicon_source(&favicon, &fixture.favicons),
            Some(DecodeSource::Website("cdn.example.com".to_owned())),
            "{url}"
        );
    }
}

#[test]
fn a_favicon_the_store_does_not_know_decodes_in_the_share_of_its_file() {
    use torchsnap_gadget_services::images::image_pool::DecodeSource;
    use torchsnap_gadget_services::network::website_metadata::favicon_url::host_favicon_url;
    use torchsnap_storage::StorageKey;
    let fixture = fixture(&[]);
    let key = StorageKey::new("https://unseen.example/i.svg").to_string();
    let url = host_favicon_url(&key, "svg");
    let stored = url
        .strip_prefix(HOST_FAVICON_SCHEME)
        .expect("the formatter writes the scheme");
    assert_eq!(
        favicon_source(&asset(&url), &fixture.favicons),
        Some(DecodeSource::Website(stored.to_owned()))
    );
}

#[test]
fn icons_that_are_no_favicon_decode_in_their_gadgets_share() {
    let fixture = fixture(&[]);
    for other in [
        Icon::AssetIcon("torchsnap-gadget://calculator/icon.png".into()),
        Icon::DataUrl("data:image/png;base64,AAAA".to_owned()),
        Icon::HeroIcon("star".to_owned()),
    ] {
        assert_eq!(favicon_source(&other, &fixture.favicons), None, "{other:?}");
    }
}

#[test]
fn an_icon_file_that_cannot_be_opened_is_logged_with_the_cause() {
    let records = crate::test_support::log_capture::logged_during(|| {
        assert!(read_limited("/this/file/does/not/exist.png").is_none());
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Debug);
    assert!(
        records[0]
            .message
            .starts_with("cannot open the icon file /this/file/does/not/exist.png: "),
        "{}",
        records[0].message
    );
}

#[test]
fn a_refresh_of_the_core_reaches_the_launcher_as_a_refresh_of_its_source() {
    let entry = torchsnap_gadget_services::host_api::commands::types::ScoredEntry {
        id: "e1".into(),
        title: "Weather".into(),
        subtitle: None,
        icon: None,
        score: 10,
        title_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        subtitle_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        actions: torchsnap_gadget_services::host_api::commands::types::EntryActions::new(),
    };
    let message = core_types::SearchMessage::Refreshed {
        source: gid("weather"),
        entries: vec![core_types::SourcedEntry::new(gid("weather"), entry)],
    };

    let Some(SearchMessage::Refreshed { source, entries }) = convert_message(message) else {
        panic!("a refresh stays a refresh");
    };

    assert_eq!(source, "weather");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "Weather");
}

#[test]
fn the_match_positions_reach_the_launcher_as_the_host_counts_them_in_utf16() {
    let entry = torchsnap_gadget_services::host_api::commands::types::ScoredEntry {
        id: "e1".into(),
        title: "🙂ab".into(),
        subtitle: Some("x🙂y".into()),
        icon: None,
        score: 10,
        title_positions: torchsnap_base::unicode::Utf16Positions(vec![2, 3]),
        subtitle_positions: torchsnap_base::unicode::Utf16Positions(vec![3]),
        actions: torchsnap_gadget_services::host_api::commands::types::EntryActions::new(),
    };
    let message = core_types::SearchMessage::Refreshed {
        source: gid("smileys"),
        entries: vec![core_types::SourcedEntry::new(gid("smileys"), entry)],
    };

    let Some(SearchMessage::Refreshed { entries, .. }) = convert_message(message) else {
        panic!("a refresh stays a refresh");
    };

    assert_eq!(entries[0].title_positions, [2, 3]);
    assert_eq!(entries[0].subtitle_positions, [3]);
}

// ---- inline views ----

use torchsnap_ui_kit::Icon as GadgetIcon;
use torchsnap_ui_kit::Primitive;

/// A `div` with one text.
fn stacked_text(content: &str) -> Primitive<String> {
    use torchsnap_ui_kit::primitives::{DivProps, TextProps};
    Primitive::from(DivProps {
        children: vec![Primitive::from(TextProps {
            text: torchsnap_ui_kit::text::Block::sanitized(content),
            ..TextProps::default()
        })],
        ..DivProps::default()
    })
}

fn core_inline(serial: u64, content: Primitive<String>) -> core_types::SearchMessage {
    core_types::SearchMessage::Inline(Some(core_types::InlineView {
        serial,
        offer: Arc::new(core_types::InlineOffer {
            owner: gid("app-torchsnap-calculator"),
            key: "result".into(),
            title: "4".into(),
            score: 1000,
            actions: EntryActions {
                copy: Some(core_types::Action::unlabeled("copy-4".into())),
                ..EntryActions::new().primary("Copy to Clipboard", "copy-4".to_owned())
            },
            content,
            icons: Default::default(),
            markdown: Default::default(),
            images: Default::default(),
        }),
        refreshed: true,
    }))
}

#[test]
fn an_inline_of_the_core_reaches_the_launcher_with_its_address_and_actions() {
    let Some(SearchMessage::Inline(Some(view))) =
        convert_message(core_inline(7, stacked_text("2+2")))
    else {
        panic!("an inline stays an inline");
    };

    assert_eq!(
        (view.owner.as_str(), view.key.as_str(), view.serial),
        ("app-torchsnap-calculator", "result", 7)
    );
    assert_eq!((view.title.as_str(), view.score), ("4", 1000));
    assert!(view.refreshed);
    assert_eq!(
        view.actions,
        [
            crate::ports::launcher::Action::labeled(Slot::Primary, "Copy to Clipboard"),
            crate::ports::launcher::Action::unlabeled(Slot::Copy),
        ]
    );
}

#[test]
fn an_inline_of_the_core_carries_its_package_pictures_and_parsed_markdown() {
    let document = Arc::new(torchsnap_markdown::parse("See docs"));
    let picture: Arc<[u8]> = Arc::from(&[1u8, 2, 3][..]);
    let mut message = core_inline(1, stacked_text("4"));
    if let core_types::SearchMessage::Inline(Some(view)) = &mut message {
        let offer = Arc::make_mut(&mut view.offer);
        offer
            .markdown
            .insert("/note".to_owned(), Arc::clone(&document));
        offer
            .images
            .insert("pic.png".to_owned(), Arc::clone(&picture));
    }

    let Some(SearchMessage::Inline(Some(view))) = convert_message(message) else {
        panic!("an inline stays an inline");
    };

    assert!(Arc::ptr_eq(&view.markdown["/note"], &document));
    let source = torchsnap_ui_kit::primitives::ImageSource::Asset("pic.png".into());
    assert_eq!(view.images.len(), 1);
    assert!(
        Arc::ptr_eq(&view.images[&source], &picture),
        "the bytes are handed on, not copied"
    );
}

#[test]
fn a_note_of_the_core_reaches_the_launcher_with_its_gadget() {
    let message = core_types::SearchMessage::Note {
        gadget: gid("app-torchsnap-calculator"),
        text: "an inline view needs a title".into(),
    };
    assert_eq!(
        convert_message(message),
        Some(SearchMessage::Note {
            gadget: gid("app-torchsnap-calculator"),
            text: "an inline view needs a title".into(),
        })
    );
}

#[test]
fn no_inline_reaches_the_launcher_as_none() {
    assert_eq!(
        convert_message(core_types::SearchMessage::Inline(None)),
        Some(SearchMessage::Inline(None))
    );
}

fn history() -> ViewAsk {
    ViewAsk {
        view: "history".into(),
        argument: None,
        query: String::new(),
    }
}

#[test]
fn effects_fold_into_what_the_launcher_acts_on() {
    let view = || Effect::OpenView(ViewRequest::named("history"));
    let message = |text: &str| Effect::ShowMessage(text.into());
    let cases: [(Vec<Effect>, Result<PostAction, String>); 12] = [
        (vec![], Ok(PostAction::KeepOpen)),
        (vec![Effect::Dismiss], Ok(PostAction::Dismiss)),
        (vec![view()], Ok(PostAction::OpenView(history()))),
        // The view opens; a dismiss beside it would hide it.
        (
            vec![Effect::Dismiss, view()],
            Ok(PostAction::OpenView(history())),
        ),
        (
            vec![view(), Effect::Dismiss],
            Ok(PostAction::OpenView(history())),
        ),
        (
            vec![view(), message("done")],
            Ok(PostAction::OpenView(history())),
        ),
        // A message of a result action is its failure, the line the
        // footer shows under the entry's title.
        (vec![message("x")], Err("x".into())),
        // The first message is the failure.
        (vec![message("x"), message("y")], Err("x".into())),
        // A dismiss closes the launcher, so no footer is left to show it.
        (vec![Effect::Dismiss, message("x")], Ok(PostAction::Dismiss)),
        (vec![message("x"), Effect::Dismiss], Ok(PostAction::Dismiss)),
        (vec![message("x"), Effect::RerunQuery], Err("x".into())),
        (
            vec![Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            }],
            Ok(PostAction::KeepOpen),
        ),
    ];
    for (effects, expected) in cases {
        assert_eq!(convert_effects(&effects), expected, "{effects:?}");
    }
}

#[test]
fn every_effect_the_launcher_cannot_show_is_logged_even_after_a_view_request() {
    let effects = [
        Effect::OpenView(ViewRequest::named("history")),
        Effect::ShowMessage("done".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ];
    let records = crate::test_support::log_capture::logged_during(|| {
        assert_eq!(
            convert_effects(&effects),
            Ok(PostAction::OpenView(history()))
        );
    });
    let warns: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(warns.len(), 2, "{warns:?}");
    assert!(warns[0].contains("extension"), "{warns:?}");
    assert!(warns[1].contains("show-message"), "{warns:?}");
}

#[test]
fn many_effects_the_launcher_cannot_show_write_one_warn_per_kind_with_the_count() {
    let mut effects = vec![Effect::ShowMessage("first".into())];
    effects.extend(std::iter::repeat_n(
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
        1_000,
    ));
    effects.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 3));
    let records = crate::test_support::log_capture::logged_during(|| {
        assert_eq!(convert_effects(&effects), Err("first".into()));
    });
    let warns: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(warns.len(), 2, "{warns:?}");
    assert!(
        warns[0].contains("1000") && warns[0].contains("extension"),
        "{warns:?}"
    );
    assert!(
        warns[1].contains('3') && warns[1].contains("show-message"),
        "{warns:?}"
    );
}

// ---- icon files ----

use std::sync::Arc;

use torchsnap_gadget_services::gadget_source::source::{DirectorySource, GadgetSource};
use torchsnap_gadget_services::gadget_source::source_registry::new_registry;

fn encoded(side: u32, format: image::ImageFormat) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(side, side, image::Rgba([10, 20, 30, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut bytes), format)
        .expect("encoding to memory cannot fail");
    bytes
}

fn data_url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// A registry with one gadget, `pictured`, holding `files`, and a
/// favicon store in its own folder.
struct Fixture {
    _dir: tempfile::TempDir,
    favicons: FaviconStore,
    registry: GadgetSourceRegistry,
    gadget_root: std::path::PathBuf,
    outside: std::path::PathBuf,
}

fn fixture(files: &[(&str, &[u8])]) -> Fixture {
    let dir = tempfile::tempdir().expect("a temp dir");
    let gadget_root = dir.path().join("pictured");
    std::fs::create_dir_all(&gadget_root).expect("the gadget folder is created");
    std::fs::write(
        gadget_root.join("manifest.toml"),
        r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has icon files"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "heroicons:cube"
            api = "0.17"
            "#,
    )
    .expect("the manifest is written");
    std::fs::write(gadget_root.join("pictured.wasm"), b"").expect("the wasm is written");
    for (path, bytes) in files {
        let path = gadget_root.join(path);
        std::fs::create_dir_all(path.parent().expect("a file has a parent"))
            .expect("the folder is created");
        std::fs::write(path, bytes).expect("the file is written");
    }
    let outside = dir.path().join("secret.png");
    std::fs::write(&outside, encoded(8, image::ImageFormat::Png)).expect("a file outside");
    let source: Arc<dyn GadgetSource> =
        Arc::new(DirectorySource::open(&gadget_root).expect("the gadget opens"));
    let registry = new_registry();
    registry
        .write()
        .expect("nothing else holds the registry")
        .insert(gid("pictured"), source);
    Fixture {
        favicons: FaviconStore::new(dir.path().join("favicons")),
        _dir: dir,
        registry,
        gadget_root,
        outside,
    }
}

fn asset(path: &str) -> Icon {
    Icon::AssetIcon(path.into())
}

#[test]
fn a_data_url_icon_gives_its_image() {
    let fixture = fixture(&[]);
    let url = data_url(&encoded(8, image::ImageFormat::Png));
    let icon = icon_bytes_of(&Icon::DataUrl(url), &fixture.favicons, &fixture.registry)
        .expect("the image is read");
    assert_eq!(icon.format, crate::ports::launcher::IconFormat::Png);
}

#[test]
fn a_data_url_icon_that_is_no_image_of_a_known_format_gives_none() {
    let fixture = fixture(&[]);
    for url in [
        data_url(b"plain text, no image"),
        data_url(&encoded(8, image::ImageFormat::Png)[..20]),
        "data:text/plain;base64,AAAA".to_owned(),
        "data:image/png;base64,!!".to_owned(),
    ] {
        let icon = Icon::DataUrl(url);
        assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
    }
}

#[test]
fn a_relative_asset_icon_reads_the_file_from_the_gadget() {
    let png = encoded(8, image::ImageFormat::Png);
    let fixture = fixture(&[("assets/icon.png", &png)]);
    let icon = asset("torchsnap-gadget://localhost/pictured/assets/icon.png");
    let read =
        icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).expect("the file is read");
    assert_eq!(read.bytes, png);
}

#[test]
fn a_relative_asset_icon_cannot_leave_the_gadget() {
    let fixture = fixture(&[]);
    let outside = fixture.outside.display();
    for path in [
        "torchsnap-gadget://localhost/pictured/../secret.png".to_owned(),
        "torchsnap-gadget://localhost/pictured/assets/../../secret.png".to_owned(),
        format!("torchsnap-gadget://localhost/pictured/{outside}"),
        format!("torchsnap-gadget://localhost/pictured//{outside}"),
        "torchsnap-gadget://localhost/pictured/..\\secret.png".to_owned(),
    ] {
        assert!(
            icon_bytes_of(&asset(&path), &fixture.favicons, &fixture.registry).is_none(),
            "{path}"
        );
    }
}

#[test]
fn a_relative_asset_icon_cannot_follow_a_link_out_of_the_gadget() {
    let fixture = fixture(&[]);
    std::os::unix::fs::symlink(&fixture.outside, fixture.gadget_root.join("link.png"))
        .expect("the link is created");
    let icon = asset("torchsnap-gadget://localhost/pictured/link.png");
    assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
}

#[test]
fn a_relative_asset_icon_of_an_unknown_gadget_or_a_missing_file_gives_none() {
    let png = encoded(8, image::ImageFormat::Png);
    let fixture = fixture(&[("icon.png", &png)]);
    for path in [
        "torchsnap-gadget://localhost/other/icon.png",
        "torchsnap-gadget://localhost/pictured/missing.png",
        "torchsnap-gadget://localhost/pictured",
        "torchsnap-gadget://localhost/pictured/",
        "torchsnap-gadget://other-host/pictured/icon.png",
    ] {
        assert!(
            icon_bytes_of(&asset(path), &fixture.favicons, &fixture.registry).is_none(),
            "{path}"
        );
    }
}

#[test]
fn a_gadget_file_over_the_limits_is_refused() {
    let mut too_long = encoded(8, image::ImageFormat::Png);
    too_long.resize(gadget_icon::MAX_FILE_BYTES + 1, 0);
    let too_wide = encoded(gadget_icon::MAX_SIDE + 1, image::ImageFormat::Png);
    let fixture = fixture(&[("long.png", &too_long), ("wide.png", &too_wide)]);
    for name in ["long.png", "wide.png"] {
        let icon = asset(&format!("torchsnap-gadget://localhost/pictured/{name}"));
        assert!(
            icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none(),
            "{name}"
        );
    }
}

#[test]
fn a_website_favicon_resolves_through_the_favicon_store() {
    let fixture = fixture(&[]);
    let stored = fixture
        .favicons
        .store(
            "https://example.org/favicon.png",
            &encoded(16, image::ImageFormat::Png),
            "image/png",
        )
        .stored()
        .expect("the favicon is stored");
    let url = format!(
        "torchsnap-favicon://localhost/{}.{}",
        stored.key, stored.ext
    );
    let icon = icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry)
        .expect("the favicon is read");
    assert_eq!(icon.format, crate::ports::launcher::IconFormat::Webp);
    let unknown = "torchsnap-favicon://localhost/0000.webp";
    assert!(icon_bytes_of(&asset(unknown), &fixture.favicons, &fixture.registry).is_none());
}

#[test]
fn a_gadget_icon_file_is_read_under_the_icon_size_limit() {
    use super::super::recording_source::RecordingSource;

    let fixture = fixture(&[]);
    let source = Arc::new(RecordingSource::new("heroicons:cube", b"picture"));
    fixture
        .registry
        .write()
        .expect("nothing else holds the registry")
        .insert(gid("recorded"), source.clone());

    let bytes = gadget_asset_bytes(&fixture.registry, "localhost/recorded/assets/icon.png");

    assert_eq!(bytes, Some(b"picture".to_vec()));
    assert_eq!(
        source.capped_reads(),
        [(
            "assets/icon.png".to_owned(),
            gadget_icon::MAX_FILE_BYTES as u64
        )]
    );
    assert!(source.uncapped_reads().is_empty());
}

#[test]
fn a_gadget_icon_entry_that_declares_an_absurd_size_gives_none_without_panicking() {
    use torchsnap_gadget_services::gadget_source::source::ArchiveSource;
    use torchsnap_gadget_services::gadget_source::test_helpers::write_archive_declaring;

    let fixture = fixture(&[]);
    let png = encoded(8, image::ImageFormat::Png);
    let manifest = r#"
            [gadget]
            id = "lying"
            name = "Lying"
            description = "Declares a size it does not have"
            version = "1.0.0"
            wasm = "lying.wasm"
            icon = "heroicons:cube"
            api = "0.17"
        "#;
    let (_dir, path) = write_archive_declaring(manifest, "icon.png", &png, u64::MAX);
    let source: Arc<dyn GadgetSource> =
        Arc::new(ArchiveSource::open(&path).expect("the archive opens"));
    fixture
        .registry
        .write()
        .expect("nothing else holds the registry")
        .insert(gid("lying"), source);

    let icon = asset("torchsnap-gadget://localhost/lying/icon.png");
    let read =
        icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).expect("the icon is read");

    assert_eq!(read.bytes, png);
}

#[test]
fn a_favicon_url_with_a_key_that_is_no_hash_gives_none() {
    let fixture = fixture(&[]);
    let stored = fixture
        .favicons
        .store(
            "https://example.org/favicon.png",
            &encoded(16, image::ImageFormat::Png),
            "image/png",
        )
        .stored()
        .expect("the favicon is stored");
    for url in [
        "torchsnap-favicon://localhost/a.png".to_owned(),
        "torchsnap-favicon://localhost/\u{e9}.png".to_owned(),
        format!(
            "torchsnap-favicon://localhost/{}.{}?x",
            stored.key, stored.ext
        ),
        format!("torchsnap-favicon://localhost/{}/../../x.png", stored.key),
        format!("torchsnap-favicon://localhost/{}.exe", stored.key),
    ] {
        assert!(
            icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry).is_none(),
            "{url}"
        );
    }
}

#[test]
fn a_favicon_url_cannot_reach_an_image_outside_the_cache() {
    let fixture = fixture(&[]);
    let dir = fixture.outside.parent().expect("the temp dir");
    // The relative key walks up from `a/b/favicons` to `secret.png`.
    let cache = dir.join("a/b/favicons");
    std::fs::create_dir_all(&cache).expect("the cache folder is created");
    let favicons = FaviconStore::new(cache);
    let absolute = fixture.outside.display();
    for url in [
        "torchsnap-favicon://localhost/../../secret.png".to_owned(),
        format!("torchsnap-favicon://localhost/{absolute}"),
    ] {
        assert!(
            icon_bytes_of(&asset(&url), &favicons, &fixture.registry).is_none(),
            "{url}"
        );
    }
}

const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">
        <rect width="16" height="16" fill="#0a141e"/></svg>"##;

#[test]
fn a_website_favicon_stored_as_svg_is_read() {
    let fixture = fixture(&[]);
    let stored = fixture
        .favicons
        .store("https://example.org/favicon.svg", SVG, "image/svg+xml")
        .stored()
        .expect("the favicon is stored");
    assert_eq!(stored.ext, "svg");
    let url = format!(
        "torchsnap-favicon://localhost/{}.{}",
        stored.key, stored.ext
    );
    let icon = icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry)
        .expect("the favicon is read");
    assert_eq!(icon.format, crate::ports::launcher::IconFormat::Svg);
}

#[test]
fn an_svg_data_url_icon_and_an_svg_gadget_file_are_read() {
    let fixture = fixture(&[("icon.svg", SVG)]);
    let url = format!(
        "data:image/svg+xml,{}",
        "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%2F%3E"
    );
    let data = icon_bytes_of(&Icon::DataUrl(url), &fixture.favicons, &fixture.registry);
    assert_eq!(
        data.map(|icon| icon.format),
        Some(crate::ports::launcher::IconFormat::Svg)
    );
    let file = asset("torchsnap-gadget://localhost/pictured/icon.svg");
    let file = icon_bytes_of(&file, &fixture.favicons, &fixture.registry);
    assert_eq!(
        file.map(|icon| icon.format),
        Some(crate::ports::launcher::IconFormat::Svg)
    );
}

#[test]
fn an_absolute_path_reads_the_cached_file_and_other_urls_give_none() {
    let fixture = fixture(&[]);
    let path = fixture.outside.to_str().expect("a UTF-8 path");
    assert!(icon_bytes_of(&asset(path), &fixture.favicons, &fixture.registry).is_some());
    for url in ["https://example.org/a.png", "file:///etc/hosts"] {
        assert!(icon_bytes_of(&asset(url), &fixture.favicons, &fixture.registry).is_none());
    }
}

#[test]
fn heroicons_and_emoji_have_no_file() {
    let fixture = fixture(&[]);
    for icon in [Icon::HeroIcon("cube".into()), Icon::Emoji("🧮".into())] {
        assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
    }
}

// ---- execute ----

use torchsnap_base::app_dirs::AppDirs;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_gadget_host::ProvisioningContext;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::{
    Action, CatalogEntry, EntryActions, GadgetResponse, NativeOutcome,
};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_contract::{ErasedSearch, Gadget};
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

/// A gadget with one entry whose action succeeds or fails as its
/// command says.
struct CommandGadget;

impl ErasedSearch for CommandGadget {
    fn entries(&self) -> Arc<[CatalogEntry]> {
        ["fail", "pass"]
            .into_iter()
            .map(|command| CatalogEntry {
                id: ItemId::new(command),
                title: format!("Run {command}"),
                subtitle: None,
                icon: None,
                keywords: Vec::new(),
                actions: EntryActions {
                    primary: Some(Action::unlabeled(command.to_owned())),
                    ..EntryActions::default()
                },
            })
            .collect()
    }

    fn execute(&self, command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        match command {
            "fail" => Err(anyhow::anyhow!("the socket is closed").context("run the command")),
            _ => Ok(NativeOutcome::dismiss()),
        }
    }
}

impl Gadget for CommandGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("command-gadget"));
        &ID
    }
}

/// A launcher over a real host that holds `CommandGadget`, after a
/// search put its entries into the host's entry store.
fn launcher_after_a_search() -> (CoreLauncher, tempfile::TempDir) {
    let searched = |_message: core_types::SearchMessage| -> Result<(), SinkClosed> { Ok(()) };
    launcher_over("command-gadget", CommandGadget, "run", Arc::new(searched))
}

/// A launcher over a real host that holds `gadget` as `id`, after a
/// search for `query` whose messages went to `sink`.
#[expect(
    clippy::disallowed_methods,
    reason = "the search runs on core's runtime and the test waits for it to fill the entry store"
)]
fn launcher_over<G: Gadget + 'static>(
    id: &str,
    gadget: G,
    query: &str,
    sink: Arc<dyn ResultSink>,
) -> (CoreLauncher, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = crate::adapters::core::open_settings(dir.path()).expect("settings open");
    let notifier = Arc::new(SettingsNotifier::new());
    let frecency = Arc::new(
        FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("frecency opens"),
    );
    let metadata = Arc::new(
        WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
            .expect("metadata service starts"),
    );
    let fake = torchsnap_platform::fake::Fake::new();
    let (main_thread, _recorder) = crate::bridge::main_thread::MainThread::recording();
    let (events, _received) = tokio::sync::broadcast::channel(8);
    let services: Arc<dyn HostServices> =
        Arc::new(crate::adapters::host_services::GpuiHostServices::new(
            AppDirs {
                home_dir: dir.path().into(),
                config_dir: dir.path().into(),
                data_dir: dir.path().into(),
                app_config_dir: dir.path().into(),
                app_data_dir: dir.path().into(),
                app_cache_dir: dir.path().into(),
                log_dir: dir.path().into(),
            },
            None,
            main_thread,
            fake.platform(),
            Arc::new(crate::adapters::host_services::HotkeyHandlers::default()),
            events,
            crate::interaction::InteractionCounter::default(),
        ));
    let context = ProvisioningContext {
        services: Arc::clone(&services),
        store: Arc::clone(&store),
        frecency: Arc::clone(&frecency),
        icon_cache: Arc::new(IconCache::new(dir.path().join("icons"))),
        metadata_service: Arc::clone(&metadata),
        migration_limit: torchsnap_gadget_host::MIGRATION_TIMEOUT,
        command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
            std::env::temp_dir(),
        ),
    };
    let mut host = GadgetHost::new(Arc::clone(&store), frecency);
    host.register_with_caps::<G, _>(
        &gid(id),
        vec![],
        &context,
        None,
        |_caps| Ok(gadget),
        GadgetSourceKind::Builtin,
    )
    .expect("the gadget registers");
    let icon_cache = Arc::clone(&context.icon_cache);
    host.initialize_and_start(context);
    let host = Arc::new(host);
    host.start_gadgets();
    let launcher = CoreLauncher::new(
        Arc::clone(&host),
        services,
        metadata.favicon_store(),
        icon_cache,
        torchsnap_gadget_services::gadget_source::source_registry::new_registry(),
    );
    runtime::block_on(host.search(query, sink));
    (launcher, dir)
}

/// A gadget that answers every search with an inline view whose
/// primary slot passes and whose secondary slot fails, and records the
/// commands it ran.
struct InlineGadget {
    ran: Arc<std::sync::Mutex<Vec<String>>>,
}

impl ErasedSearch for InlineGadget {
    fn search(
        &self,
        _query: &str,
        _prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let offer = core_types::InlineOffer {
            owner: gid("inline-gadget"),
            key: "answer".into(),
            title: "42".into(),
            score: 500,
            actions: EntryActions::new()
                .primary("Run", "pass".to_owned())
                .secondary("Break", "fail".to_owned()),
            content: stacked_text("42"),
            icons: Default::default(),
            markdown: Default::default(),
            images: Default::default(),
        };
        Some(GadgetResponse::WithInline {
            inline: core_types::InlineAnswer::Offer(Box::new(offer)),
            results: None,
        })
    }

    fn execute(&self, command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        self.ran
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(command.to_owned());
        match command {
            "fail" => Err(anyhow::anyhow!("the socket is closed")),
            _ => Ok(NativeOutcome::dismiss()),
        }
    }
}

impl Gadget for InlineGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("inline-gadget"));
        &ID
    }

    fn may_offer_inline(&self) -> bool {
        true
    }
}

/// A launcher whose last search showed `InlineGadget`'s view, the
/// serial it was shown under, and the gadget's record of commands.
fn launcher_with_an_inline() -> (
    CoreLauncher,
    u64,
    Arc<std::sync::Mutex<Vec<String>>>,
    tempfile::TempDir,
) {
    let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
    let serials = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = Arc::clone(&serials);
    let searched = move |message: core_types::SearchMessage| -> Result<(), SinkClosed> {
        if let core_types::SearchMessage::Inline(Some(view)) = message {
            record
                .lock()
                .expect("no test thread panics while holding the lock")
                .push(view.serial);
        }
        Ok(())
    };
    let gadget = InlineGadget {
        ran: Arc::clone(&ran),
    };
    let (launcher, dir) = launcher_over("inline-gadget", gadget, "x", Arc::new(searched));
    let serial = *serials
        .lock()
        .expect("no test thread panics while holding the lock")
        .last()
        .expect("the search showed the inline view");
    (launcher, serial, ran, dir)
}

#[test]
fn an_inline_action_runs_the_command_of_the_view_on_screen() {
    let (launcher, serial, ran, _dir) = launcher_with_an_inline();

    let post_action = launcher
        .execute_inline(
            &gid("inline-gadget"),
            "answer",
            serial,
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect("the action passes");

    assert_eq!(post_action, PostAction::Dismiss);
    assert_eq!(*ran.lock().expect("not poisoned"), ["pass"]);
}

#[test]
fn an_inline_action_of_an_earlier_view_runs_nothing_and_keeps_the_launcher_open() {
    let (launcher, serial, ran, _dir) = launcher_with_an_inline();

    let post_action = launcher
        .execute_inline(
            &gid("inline-gadget"),
            "answer",
            serial + 1,
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect("a stale view is not an error");

    assert_eq!(post_action, PostAction::KeepOpen);
    assert!(ran.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_failing_inline_action_gives_the_footer_the_gadgets_error() {
    let (launcher, serial, _ran, _dir) = launcher_with_an_inline();

    let error = launcher
        .execute_inline(
            &gid("inline-gadget"),
            "answer",
            serial,
            Slot::Secondary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("the action fails");

    assert_eq!(error.to_string(), "the socket is closed");
}

#[test]
fn an_action_that_passes_reports_what_the_launcher_does_next() {
    let (launcher, _dir) = launcher_after_a_search();

    let post_action = launcher
        .execute(
            &address("command-gadget", "pass"),
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect("the action passes");

    assert_eq!(post_action, PostAction::Dismiss);
}

/// The launcher footer shows the error as `Display` words it: the
/// whole chain of what the gadget returned, which the copied details
/// carry as well.
#[test]
fn a_failing_action_gives_the_footer_the_whole_chain_of_the_gadgets_error() {
    let (launcher, _dir) = launcher_after_a_search();

    let error = launcher
        .execute(
            &address("command-gadget", "fail"),
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("the action fails");

    assert_eq!(error.to_string(), "run the command: the socket is closed");
    assert_eq!(
        error.root_cause().to_string(),
        "the socket is closed",
        "the cause stays a source and is not flattened into text"
    );
}

#[test]
fn an_entry_the_host_does_not_know_keeps_the_launcher_open() {
    let (launcher, _dir) = launcher_after_a_search();

    // The entry store knows no entry of this source, so the host
    // reports it and goes on without an action.
    let outcome = launcher.execute(
        &address("no-such-gadget", "pass"),
        Slot::Primary,
        crate::test_support::interaction::stamp(),
    );

    assert_eq!(
        outcome.expect("an unknown entry is not an error"),
        PostAction::KeepOpen
    );
}

// ---------------------------------------------------------
// Icons the host made
// ---------------------------------------------------------

#[test]
fn a_file_below_the_root_is_below_it() {
    let root = Path::new("/cache/icons");
    assert!(is_below(
        Path::new("/cache/icons/app-torchsnap-launcher/ab/abcdef.webp"),
        root
    ));
}

#[test]
fn a_path_that_only_looks_like_the_root_is_not_below_it() {
    let root = Path::new("/cache/icons");
    for path in [
        "/cache/icons",
        "/cache/icons/",
        "/cache/icons-evil/x.webp",
        "/cache/iconsx/x.webp",
        "/cache/other/x.webp",
        "icons/x.webp",
    ] {
        assert!(!is_below(Path::new(path), root), "{path}");
    }
}

#[test]
fn a_dot_or_dot_dot_segment_leaves_the_host_icons() {
    let root = Path::new("/cache/icons");
    for path in [
        "/cache/icons/../secret.png",
        "/cache/icons/a/../../secret.png",
        "/cache/icons/./x.webp",
        "/cache/icons/a/./x.webp",
    ] {
        assert!(!is_below(Path::new(path), root), "{path}");
    }
}

#[test]
fn only_an_asset_icon_below_the_cache_root_is_a_host_icon() {
    let (launcher, dir) = launcher_after_a_search();
    let root = dir.path().join("icons");
    let below = Icon::AssetIcon(
        root.join("app-torchsnap-launcher/ab/abcdef.webp")
            .display()
            .to_string(),
    );
    let sibling = Icon::AssetIcon(format!("{}-evil/x.webp", root.display()));
    let dotted = Icon::AssetIcon(root.join("../x.webp").display().to_string());

    assert!(launcher.is_host_icon(&below));
    assert!(!launcher.is_host_icon(&sibling));
    assert!(!launcher.is_host_icon(&dotted));
    assert!(!launcher.is_host_icon(&Icon::DataUrl("data:,x".into())));
    assert!(!launcher.is_host_icon(&Icon::HeroIcon("bolt".into())));
}

// ---- views ----

use crate::ports::launcher::{EndReason, OpenRefused, OpenViewRequest, UpdateEntry, ViewInput};
use torchsnap_gadget_services::host_api::views as core_views;

fn stamp() -> torchsnap_gadget_services::host_api::user_stamp::UserStamp {
    torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 7,
        user_event_at: std::time::Instant::now(),
    }
}

#[test]
fn an_open_request_reaches_the_host_with_every_field() {
    let open = core_open(OpenViewRequest {
        gadget: gid("app-torchsnap-calculator"),
        view: "calc".into(),
        argument: Some("h1".into()),
        query: "2+".into(),
        stamp: Some(stamp()),
        rebuild: true,
        remembered: Some(crate::ports::launcher::RememberedItem {
            key_path: "notes".into(),
            key: "h7".into(),
        }),
    });
    let remembered = open.remembered.expect("the item goes along");
    assert_eq!(
        (remembered.key_path.as_str(), remembered.key.as_str()),
        ("notes", "h7")
    );
    assert_eq!(open.view, "calc");
    assert_eq!(open.argument.as_deref(), Some("h1"));
    assert_eq!(open.query, "2+");
    assert_eq!(open.stamp.map(|stamp| stamp.value), Some(7));
    assert!(open.rebuild);
}

#[test]
fn the_launchers_inputs_become_the_hosts_events() {
    assert_eq!(
        ui_event(ViewInput::Query("2+".into())),
        core_views::UiEvent::Query("2+".into())
    );
    assert_eq!(
        ui_event(ViewInput::Selected(Some(
            torchsnap_gadget_ui::Selection::new("rows", "h1")
        ))),
        core_views::UiEvent::Selected(Some(torchsnap_gadget_ui::Selection::new("rows", "h1")))
    );
}

/// A view with one row titled "😀 é" with a star, built as the host
/// builds it.
fn core_tree() -> Arc<core_views::ViewTree> {
    use torchsnap_ui_kit::components::{List, ListEntry, list, list_entry};
    let row = list_entry(ListEntry {
        icon: Some(GadgetIcon::HeroIcon("star".into())),
        actions: torchsnap_ui_kit::Actions::new().primary("Copy", "copy".to_owned()),
        title_highlights: vec![3],
        ..ListEntry::new("c", torchsnap_ui_kit::text::Line::sanitized("😀 é"))
    });
    let tree = list(List::new(
        "notes",
        torchsnap_ui_kit::text::Line::sanitized("Notes"),
        vec![row],
    ));
    Arc::new(core_views::ViewTree::from_checked(
        tree,
        |_| Default::default(),
        |_| Default::default(),
    ))
}

fn update(session: u64, tree: bool) -> core_views::ViewMessage {
    core_views::ViewMessage::Update {
        session: core_views::SessionId(session),
        version: 1,
        tree: tree.then(core_tree),
        refused: None,
        failed: None,
        subscribes_selection: true,
        covered: 3,
        effects: vec![torchsnap_gadget_ui::Effect::Dismiss],
        stamp: Some(stamp()),
        entry: core_views::UpdateEntry::Rebuild,
        gadget_initiated: true,
        images: Default::default(),
    }
}

#[test]
fn an_update_reaches_the_launcher_with_its_tree_and_its_fields() {
    let ViewMessage::Update {
        session,
        version,
        tree,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection,
        ..
    } = convert_view_message(update(4, true))
    else {
        panic!("an update");
    };
    assert_eq!((session, version, covered), (4, 1, 3));
    assert_eq!(effects, [torchsnap_gadget_ui::Effect::Dismiss]);
    assert_eq!(stamp.map(|stamp| stamp.value), Some(7));
    assert!(gadget_initiated && subscribes_selection);
    assert_eq!(entry, UpdateEntry::Rebuild);
    let tree = tree.expect("a tree");
    assert!(
        Arc::ptr_eq(&tree, &tree.clone()),
        "the tree arrives as core sent it"
    );
    let (_, entry) = tree
        .actions
        .action("/notes/c", torchsnap_ui_kit::Slot::Primary)
        .expect("the row's action");
    assert_eq!(entry.label.as_str(), "😀 é");
}

#[test]
fn an_update_carries_its_image_bytes_by_the_models_names() {
    use torchsnap_ui_kit::primitives::ImageSource;
    let mut message = update(4, false);
    if let core_views::ViewMessage::Update { images, .. } = &mut message {
        *images = Arc::new(std::collections::HashMap::from([
            (
                ImageSource::Key("photo".into()),
                Arc::<[u8]>::from(&[1u8, 2][..]),
            ),
            (
                ImageSource::Asset("photo".into()),
                Arc::<[u8]>::from(&[3u8][..]),
            ),
        ]));
    }

    let ViewMessage::Update { images, .. } = convert_view_message(message) else {
        panic!("an update");
    };

    // A key that spells a package path names other bytes than the file.
    assert_eq!(images.len(), 2);
    assert_eq!(
        images
            .get(&ImageSource::Key("photo".into()))
            .map(|bytes| &bytes[..]),
        Some(&[1u8, 2][..])
    );
    assert_eq!(
        images
            .get(&ImageSource::Asset("photo".into()))
            .map(|bytes| &bytes[..]),
        Some(&[3u8][..])
    );
}

#[test]
fn a_failed_open_and_an_end_reach_the_launcher_with_their_reason() {
    assert!(matches!(
        convert_view_message(core_views::ViewMessage::Failed {
            session: core_views::SessionId(2),
            reason: "no notes".into(),
        }),
        ViewMessage::Failed { session: 2, reason } if reason == "no notes"
    ));
    for (core, ui) in [
        (core_views::EndReason::Crashed, EndReason::Crashed),
        (core_views::EndReason::Disabled, EndReason::Disabled),
        (core_views::EndReason::Failed, EndReason::Failed),
    ] {
        assert!(matches!(
            convert_view_message(core_views::ViewMessage::Ended {
                session: core_views::SessionId(2),
                reason: core,
            }),
            ViewMessage::Ended { session: 2, reason } if reason == ui
        ));
    }
}

#[test]
fn a_sessions_messages_reach_the_launcher_in_the_order_the_host_sent_them() {
    let (core_sink, messages) = tokio::sync::mpsc::unbounded_channel();
    let (seen, mut received) = tokio::sync::mpsc::unbounded_channel();
    forward_view_messages(
        messages,
        Box::new(move |message| {
            let label = match message {
                ViewMessage::Update { session, .. } => format!("update {session}"),
                ViewMessage::Failed { session, .. } => format!("failed {session}"),
                ViewMessage::Ended { session, .. } => format!("ended {session}"),
            };
            seen.send(label)
                .expect("the test listens until it has all four");
        }),
    );
    for session in 1..=3 {
        core_sink
            .send(update(session, false))
            .expect("the forwarder listens");
    }
    core_sink
        .send(core_views::ViewMessage::Ended {
            session: core_views::SessionId(3),
            reason: core_views::EndReason::Disabled,
        })
        .expect("the forwarder listens");
    // The test waits on a runtime of its own; the forwarder runs on
    // core's.
    let waiter = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a test runtime builds");
    let order: Vec<String> = waiter.block_on(async {
        let mut order = Vec::new();
        for _ in 0..4 {
            let next = tokio::time::timeout(std::time::Duration::from_secs(10), received.recv());
            order.push(
                next.await
                    .expect("a message comes")
                    .expect("the sink lives"),
            );
        }
        order
    });
    assert_eq!(order, ["update 1", "update 2", "update 3", "ended 3"]);
}

#[test]
fn an_excerpt_the_list_needs_reaches_the_host_in_its_terms() {
    let excerpt = core_excerpt(ViewExcerpt {
        key_path: "letters".into(),
        start: 100,
        count: 60,
        selected: Some("l120".into()),
        visible: 110..118,
    });
    assert_eq!(
        (
            excerpt.key_path.as_str(),
            excerpt.start,
            excerpt.count,
            excerpt.selected.as_deref(),
            excerpt.visible
        ),
        ("letters", 100, 60, Some("l120"), 110..118)
    );
}

// ---------------------------------------------------------
// The port over a real host with native views
// ---------------------------------------------------------

use torchsnap_gadget_services::host_api::views::{ErasedUi, ViewHost};

/// What the view code of the test gadgets heard, in order. The lane
/// runs the code on its own thread, so a test waits for a line.
#[derive(Default)]
pub(crate) struct Heard {
    lines: std::sync::Mutex<Vec<String>>,
    heard: std::sync::Condvar,
}

impl Heard {
    fn note(&self, line: impl Into<String>) {
        self.lines
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(line.into());
        self.heard.notify_all();
    }

    fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .expect("no test thread panics while holding the lock")
            .clone()
    }

    /// Whether the view code hears `line` within ten seconds.
    pub(crate) fn hears(&self, line: &str) -> bool {
        let (_lines, wait) = self
            .heard
            .wait_timeout_while(
                self.lines
                    .lock()
                    .expect("no test thread panics while holding the lock"),
                std::time::Duration::from_secs(10),
                |lines| !lines.iter().any(|heard| heard == line),
            )
            .expect("no test thread panics while holding the lock");
        !wait.timed_out()
    }
}

/// A list of two items behind the prefix `ii `, narrowed by the query.
/// Running an item says so in `Heard`.
struct ItemsView {
    query: String,
}

impl torchsnap_gadget_ui::View for ItemsView {
    const NAME: &'static str = "items";
    const PREFIX: Option<&'static str> = Some("ii ");
    const RECORD_FRECENCY: bool = true;
    type Context = Heard;
    type Msg = String;

    fn open(
        heard: &Heard,
        request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<String>), String> {
        heard.note(format!("open:{}", request.query));
        Ok((
            ItemsView {
                query: request.query,
            },
            torchsnap_gadget_ui::Cmd::none(),
        ))
    }

    fn update(
        &mut self,
        heard: &Heard,
        event: torchsnap_gadget_ui::Event<String>,
    ) -> torchsnap_gadget_ui::Cmd<String> {
        match event {
            torchsnap_gadget_ui::Event::Query(query) => {
                heard.note(format!("query:{query}"));
                self.query = query;
            }
            torchsnap_gadget_ui::Event::Msg(message) => heard.note(format!("msg:{message}")),
            _ => {}
        }
        torchsnap_gadget_ui::Cmd::none()
    }

    /// The items that hold the query, in a list keyed `items`, or the empty
    /// state.
    fn view(&self) -> Primitive<String> {
        use torchsnap_ui_kit::components::{
            EmptyState, List, ListEntry, empty_state, list, list_entry,
        };
        use torchsnap_ui_kit::text::Line;
        let rows: Vec<Primitive<String>> = ["milk", "bread"]
            .into_iter()
            .filter(|item| item.contains(&self.query))
            .map(|item| {
                list_entry(ListEntry {
                    actions: torchsnap_ui_kit::Actions::new().primary("Run", format!("run {item}")),
                    ..ListEntry::new(item, Line::sanitized(item))
                })
            })
            .collect();
        if rows.is_empty() {
            return empty_state(EmptyState::new(Line::sanitized("No items")));
        }
        list(List::new("items", Line::sanitized("Items"), rows))
    }

    fn close(self, heard: &Heard) {
        heard.note("close");
    }
}

/// A view behind the prefix `dd ` that is one markdown document with a
/// single https link.
struct DocsView;

impl torchsnap_gadget_ui::View for DocsView {
    const NAME: &'static str = "docs";
    const PREFIX: Option<&'static str> = Some("dd ");
    type Context = ();
    type Msg = ();

    fn open(
        _context: &(),
        _request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
        Ok((DocsView, torchsnap_gadget_ui::Cmd::none()))
    }

    fn update(
        &mut self,
        _context: &(),
        _event: torchsnap_gadget_ui::Event<()>,
    ) -> torchsnap_gadget_ui::Cmd<()> {
        torchsnap_gadget_ui::Cmd::none()
    }

    /// The markdown inside a `div` keyed `md`, since a markdown node takes
    /// no key of its own.
    fn view(&self) -> Primitive<()> {
        use torchsnap_ui_kit::primitives::{DivProps, MarkdownProps};
        Primitive::from(DivProps {
            key: Some("md".into()),
            children: vec![Primitive::from(MarkdownProps {
                source: torchsnap_ui_kit::text::Block::sanitized(
                    "[docs](https://example.com/docs)",
                ),
            })],
            ..DivProps::default()
        })
    }
}

/// A native gadget that runs one view and claims `search_prefixes` for
/// its search.
struct ViewGadget {
    ui: Arc<dyn ErasedUi>,
    search_prefixes: Vec<String>,
}

impl ErasedSearch for ViewGadget {
    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::dismiss())
    }
}

impl Gadget for ViewGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("views"));
        &ID
    }

    fn ui(&self) -> Option<Arc<dyn ErasedUi>> {
        Some(Arc::clone(&self.ui))
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(self.search_prefixes.as_slice())
    }
}

/// A launcher over the gadget `views` that runs the items view, and
/// what the view's code hears.
pub(crate) fn launcher_with_items() -> (CoreLauncher, Arc<Heard>, tempfile::TempDir) {
    let heard = Arc::new(Heard::default());
    let gadget = ViewGadget {
        ui: Arc::new(ViewHost::<ItemsView>::new(Arc::clone(&heard))),
        search_prefixes: vec!["ss ".to_owned()],
    };
    let searched = |_message: core_types::SearchMessage| -> Result<(), SinkClosed> { Ok(()) };
    let (launcher, dir) = launcher_over("views", gadget, "x", Arc::new(searched));
    wait_until_the_view_routes::<ItemsView>(&launcher);
    (launcher, heard, dir)
}

/// A launcher over the gadget `views` that runs the docs view.
pub(crate) fn launcher_with_docs() -> (CoreLauncher, tempfile::TempDir) {
    let gadget = ViewGadget {
        ui: Arc::new(ViewHost::<DocsView>::new(Arc::new(()))),
        search_prefixes: Vec::new(),
    };
    let searched = |_message: core_types::SearchMessage| -> Result<(), SinkClosed> { Ok(()) };
    let (launcher, dir) = launcher_over("views", gadget, "x", Arc::new(searched));
    wait_until_the_view_routes::<DocsView>(&launcher);
    (launcher, dir)
}

/// Waits until the gadget `views` runs and routes the prefix of view `V`.
/// `start_gadgets` starts each gadget on a blocking thread of its own, so
/// under load a test could route a query or open the view before the
/// gadget had started, and saw `Route::Plain` or `NoSuchView`.
fn wait_until_the_view_routes<V: torchsnap_gadget_ui::View>(launcher: &CoreLauncher) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let prefix = V::PREFIX.expect("the test views declare a prefix");
    while launcher.route(&format!("{prefix}x")) == Route::Plain {
        assert!(
            std::time::Instant::now() < deadline,
            "the views gadget started within 10 seconds"
        );
        pause_between_route_checks();
    }
}

/// Sleeps on the runtime's timer from a plain test thread. The timer is
/// created inside the future because `tokio::time::sleep` needs a current
/// runtime when it is called, and `block_on` enters the runtime only after
/// its argument exists.
#[expect(
    clippy::disallowed_methods,
    reason = "the test waits for a host thread, which no GPUI executor drives"
)]
fn pause_between_route_checks() {
    runtime::block_on(async { tokio::time::sleep(std::time::Duration::from_millis(5)).await });
}

#[test]
fn the_pause_between_route_checks_works_on_a_thread_outside_the_runtime() {
    pause_between_route_checks();
}

fn view_request(gadget: &str, view: &str, query: &str) -> OpenViewRequest {
    OpenViewRequest {
        gadget: gid(gadget),
        view: view.into(),
        argument: None,
        query: query.into(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

type ViewMessages = std::sync::mpsc::Receiver<ViewMessage>;

/// Opens `view` of the gadget `views` and returns the session with the
/// receiver of its messages.
fn open_view_of(launcher: &CoreLauncher, view: &str, query: &str) -> (ViewSession, ViewMessages) {
    let (sender, messages) = std::sync::mpsc::channel();
    let session = launcher
        .open_view(
            view_request("views", view, query),
            Box::new(move |message| {
                torchsnap_base::best_effort::discard(
                    sender.send(message),
                    "a finished test stops listening",
                );
            }),
        )
        .expect("the running gadget opens its view");
    (session, messages)
}

/// The next message of a session. The host sends from its own threads,
/// so the test waits on the channel, for ten seconds at most.
#[expect(
    clippy::disallowed_methods,
    reason = "the test waits for a host thread, which no GPUI executor drives"
)]
fn next_view_message(messages: &ViewMessages) -> ViewMessage {
    messages
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a message comes")
}

/// The next message, which must be an update: its version, tree, entry
/// and the number of the last input it covers.
fn next_update_of(messages: &ViewMessages) -> (u64, Option<Arc<ViewTree>>, UpdateEntry, u64) {
    match next_view_message(messages) {
        ViewMessage::Update {
            version,
            tree,
            entry,
            covered,
            ..
        } => (version, tree, entry, covered),
        other => panic!("an update, got {other:?}"),
    }
}

/// Where the item `key` of a tree's list stands.
fn path_of_item(tree: &ViewTree, key: &str) -> String {
    tree.actions
        .actionables
        .iter()
        .find(|(_, entry)| entry.item && entry.key == key)
        .unwrap_or_else(|| panic!("the list holds {key}"))
        .0
        .clone()
}

#[test]
fn a_query_goes_to_plain_a_gadgets_search_or_a_gadgets_view_by_its_prefix() {
    let (launcher, _heard, _dir) = launcher_with_items();

    assert_eq!(launcher.route("milk"), Route::Plain);
    assert_eq!(
        launcher.route("ss milk"),
        Route::Search {
            gadget: gid("views"),
            prefix: "ss ".into()
        }
    );
    assert_eq!(
        launcher.route("ii milk"),
        Route::View {
            gadget: gid("views"),
            view: "items".into(),
            prefix: "ii ".into()
        }
    );
}

#[test]
fn the_prefix_of_a_view_is_known_by_gadget_and_view_name() {
    let (launcher, _heard, _dir) = launcher_with_items();

    assert_eq!(
        launcher.view_prefix(&gid("views"), "items").as_deref(),
        Some("ii ")
    );
    assert_eq!(launcher.view_prefix(&gid("views"), "nope"), None);
    assert_eq!(launcher.view_prefix(&gid("ghost"), "items"), None);
}

#[test]
fn a_view_the_gadget_does_not_run_or_a_gadget_that_is_not_there_opens_nothing() {
    let (launcher, _heard, _dir) = launcher_with_items();
    let sink = || -> ViewSink { Box::new(|_| {}) };

    assert_eq!(
        launcher.open_view(view_request("views", "nope", ""), sink()),
        Err(OpenRefused::NoSuchView("nope".into()))
    );
    assert_eq!(
        launcher.open_view(view_request("ghost", "items", ""), sink()),
        Err(OpenRefused::Closed)
    );
}

#[test]
fn an_opened_view_sends_its_first_tree_as_the_open_the_user_asked_for() {
    let (launcher, heard, _dir) = launcher_with_items();

    let (session, messages) = open_view_of(&launcher, "items", "m");

    assert_eq!(session.gadget, "views");
    let (version, tree, entry, _) = next_update_of(&messages);
    assert_eq!(entry, UpdateEntry::OpenUser);
    assert!(version >= 1);
    path_of_item(&tree.expect("the first tree"), "milk");
    assert_eq!(heard.lines(), ["open:m"]);
}

#[test]
fn an_input_reaches_the_view_and_its_answer_is_an_update() {
    let (launcher, heard, _dir) = launcher_with_items();
    let (session, messages) = open_view_of(&launcher, "items", "");
    next_update_of(&messages);

    let seq = launcher
        .send(&session, ViewInput::Query("br".into()), None)
        .expect("the open session takes the input");

    let (_, tree, entry, covered) = next_update_of(&messages);
    assert_eq!(entry, UpdateEntry::Update);
    assert_eq!(covered, seq);
    path_of_item(&tree.expect("the list narrowed"), "bread");
    assert!(heard.hears("query:br"));
}

#[test]
fn an_input_for_a_session_the_host_does_not_hold_is_dropped() {
    let (launcher, _heard, _dir) = launcher_with_items();
    let query = || ViewInput::Query("m".into());
    let unknown_session = ViewSession {
        gadget: gid("views"),
        id: 99,
    };
    let unknown_gadget = ViewSession {
        gadget: gid("ghost"),
        id: 1,
    };

    assert_eq!(launcher.send(&unknown_session, query(), None), None);
    assert_eq!(launcher.send(&unknown_gadget, query(), None), None);
}

#[test]
fn the_excerpt_the_list_needs_makes_the_view_answer_again() {
    let (launcher, _heard, _dir) = launcher_with_items();
    let (session, messages) = open_view_of(&launcher, "items", "");
    next_update_of(&messages);

    launcher.collection_excerpt(
        &session,
        ViewExcerpt {
            key_path: "items".into(),
            start: 0,
            count: 50,
            selected: None,
            visible: 0..8,
        },
    );

    next_update_of(&messages);
}

#[test]
fn a_closed_session_takes_no_more_input() {
    let (launcher, heard, _dir) = launcher_with_items();
    let (session, messages) = open_view_of(&launcher, "items", "");
    next_update_of(&messages);
    assert!(
        launcher
            .send(&session, ViewInput::Query("m".into()), None)
            .is_some()
    );

    launcher.close(&session);

    assert_eq!(
        launcher.send(&session, ViewInput::Query("m".into()), None),
        None
    );
    assert!(heard.hears("close"));
}

#[test]
fn a_favicon_decodes_in_its_websites_share_and_any_other_icon_in_its_gadgets() {
    use torchsnap_gadget_services::network::website_metadata::favicon_url::host_favicon_url;
    use torchsnap_storage::StorageKey;
    let (launcher, _heard, _dir) = launcher_with_items();
    let url = "https://cdn.example.com/a.svg";
    let key = StorageKey::new(url).to_string();
    launcher.favicons.learn_website(&key, url);

    assert_eq!(
        launcher.decode_source(&gid("views"), &asset(&host_favicon_url(&key, "svg"))),
        image_pool::DecodeSource::Website("cdn.example.com".to_owned())
    );
    assert_eq!(
        launcher.decode_source(&gid("views"), &Icon::Emoji("x".into())),
        image_pool::DecodeSource::Gadget(gid("views"))
    );
}

#[test]
fn every_call_of_a_view_reaches_the_launcher_under_its_own_entry() {
    for (core, ui) in [
        (core_views::UpdateEntry::OpenUser, UpdateEntry::OpenUser),
        (core_views::UpdateEntry::Rebuild, UpdateEntry::Rebuild),
        (core_views::UpdateEntry::Update, UpdateEntry::Update),
    ] {
        let mut message = update(4, false);
        if let core_views::ViewMessage::Update { entry, .. } = &mut message {
            *entry = core;
        }

        let ViewMessage::Update { entry, .. } = convert_view_message(message) else {
            panic!("an update");
        };

        assert_eq!(entry, ui);
    }
}

// ---------------------------------------------------------
// Searches through the port
// ---------------------------------------------------------

type SearchMessages = std::sync::mpsc::Receiver<SearchMessage>;

/// The messages of a search up to its `Done`. The host sends from its
/// own threads, so the test waits on the channel, for ten seconds at
/// most.
#[expect(
    clippy::disallowed_methods,
    reason = "the test waits for a host thread, which no GPUI executor drives"
)]
fn messages_until_done(received: &SearchMessages) -> Vec<SearchMessage> {
    let mut messages = Vec::new();
    loop {
        let message = received
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the search ends");
        let done = message == SearchMessage::Done;
        messages.push(message);
        if done {
            return messages;
        }
    }
}

fn search_into_channel(launcher: &CoreLauncher, query: &str) -> (SearchHandle, SearchMessages) {
    let (sender, received) = std::sync::mpsc::channel();
    let handle = launcher.search(
        query.to_owned(),
        Box::new(move |message| {
            torchsnap_base::best_effort::discard(
                sender.send(message),
                "a finished test stops listening",
            );
        }),
    );
    (handle, received)
}

#[test]
fn a_search_hands_its_batches_and_its_end_to_the_sink_in_the_launchers_terms() {
    let (launcher, _dir) = launcher_after_a_search();

    let (_handle, received) = search_into_channel(&launcher, "run");
    let messages = messages_until_done(&received);

    let titles: Vec<&str> = messages
        .iter()
        .filter_map(|message| match message {
            SearchMessage::Results { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .map(|entry| entry.title.as_str())
        .collect();
    assert!(titles.contains(&"Run pass"), "{messages:?}");
    assert_eq!(messages.last(), Some(&SearchMessage::Done));
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test waits for a host thread, which no GPUI executor drives"
)]
fn a_search_on_screen_hears_of_a_withdrawn_inline_view() {
    let (launcher, _serial, _ran, _dir) = launcher_with_an_inline();
    let (_handle, received) = search_into_channel(&launcher, "x");
    messages_until_done(&received);

    launcher
        .host
        .handle_setting_changed("enabled.inline-gadget", serde_json::json!(false));

    assert_eq!(
        received
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the host withdraws the view of the gadget that went off"),
        SearchMessage::Inline(None)
    );
}

#[test]
fn a_dropped_search_hears_nothing_more_of_the_host() {
    let (launcher, _serial, _ran, _dir) = launcher_with_an_inline();
    let (handle, received) = search_into_channel(&launcher, "x");
    messages_until_done(&received);

    drop(handle);
    launcher
        .host
        .handle_setting_changed("enabled.inline-gadget", serde_json::json!(false));

    assert_eq!(received.try_recv().ok(), None);
}

/// A gadget that answers every search with one result, and holds the
/// search a test armed the gate for until the test lets it go.
struct GatedGadget {
    gate: Arc<std::sync::Mutex<Option<Gate>>>,
}

/// Tells the test the search entered, and waits for its release.
struct Gate {
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

impl ErasedSearch for GatedGadget {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test waits for a host thread, which no GPUI executor drives"
    )]
    fn search(
        &self,
        _query: &str,
        _prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let gate = self
            .gate
            .lock()
            .expect("no test thread panics while holding the lock")
            .take();
        if let Some(gate) = gate {
            torchsnap_base::best_effort::discard(gate.entered.send(()), "the test listens");
            gate.release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the search");
        }
        Some(GadgetResponse::Results(vec![
            torchsnap_gadget_services::host_api::commands::types::ScoredEntry {
                id: "answer".into(),
                title: "Answer".into(),
                subtitle: None,
                icon: None,
                score: 10,
                title_positions: torchsnap_base::unicode::Utf16Positions::empty(),
                subtitle_positions: torchsnap_base::unicode::Utf16Positions::empty(),
                actions: EntryActions::new(),
            },
        ]))
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::dismiss())
    }
}

impl Gadget for GatedGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("gated"));
        &ID
    }
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test waits for a host thread, which no GPUI executor drives"
)]
fn what_a_dropped_search_still_gets_answered_does_not_reach_its_sink() {
    let gate = Arc::new(std::sync::Mutex::new(None));
    let gadget = GatedGadget {
        gate: Arc::clone(&gate),
    };
    let searched = |_message: core_types::SearchMessage| -> Result<(), SinkClosed> { Ok(()) };
    let (launcher, _dir) = launcher_over("gated", gadget, "x", Arc::new(searched));
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release_tx, release) = std::sync::mpsc::channel();
    *gate.lock().expect("not poisoned") = Some(Gate {
        entered: entered_tx,
        release,
    });
    let (handle, dropped) = search_into_channel(&launcher, "q");
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reaches the gadget");

    drop(handle);
    release_tx.send(()).expect("the gadget waits");
    // A later search ends after the earlier one's answer was sent on.
    let (_later, later_received) = search_into_channel(&launcher, "q2");
    messages_until_done(&later_received);

    let after_the_drop: Vec<SearchMessage> = dropped.try_iter().collect();
    assert!(
        !after_the_drop.contains(&SearchMessage::Done),
        "{after_the_drop:?}"
    );
    assert!(
        after_the_drop.iter().all(|message| !matches!(
            message,
            SearchMessage::Results { source, .. } if source == "gated"
        )),
        "{after_the_drop:?}"
    );
}
