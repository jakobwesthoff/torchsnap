// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_support::mascot_set::{dir_store, pack_path, pack_store};

fn info(character: &str, group: &str, nsfw: bool) -> MascotInfo {
    MascotInfo {
        alt: String::new(),
        occasions: Vec::new(),
        character: character.into(),
        group: group.into(),
        nsfw,
        ground_anchor: Some(Anchor { x: 0.5, y: 0.9 }),
        box_left: Some(0.1),
    }
}

// Expected values worked out as `src/launcher/placement.test.ts` did
// (at `7181e771`):
// centre `left = 340 - 192 x`, `top = 10.1 - 192 y`.
#[test]
fn centre_placement_puts_the_anchor_on_the_card_centre() {
    let mascot = info("a", "Heroes", false);
    let placement = place(MascotMode::Center, Some(&mascot), 680.0);
    assert!((placement.left - (340.0 - 96.0)).abs() < 1e-4);
    assert!((placement.top - (10.1 - 172.8)).abs() < 1e-4);
    assert_eq!(placement.size, 192.0);
    assert_eq!(placement.anchor_from_right, None);
}

#[test]
fn sidekick_placement_insets_the_anchor_and_clamps_wide_figures() {
    let mascot = info("a", "Heroes", false);
    let placement = place(MascotMode::Sidekick, Some(&mascot), 680.0);
    // right = max(48 - 48, -9.6) = 0.
    assert!((placement.left - (680.0 - 96.0)).abs() < 1e-4);
    assert!((placement.top - (11.0 - 86.4)).abs() < 1e-4);
    assert_eq!(placement.anchor_from_right, Some(48.0));

    let wide = MascotInfo {
        ground_anchor: Some(Anchor { x: 0.9, y: 1.0 }),
        box_left: Some(0.1),
        ..mascot
    };
    // right = max(48 - 86.4, -9.6) = -9.6: the figure stops at the edge.
    let placement = place(MascotMode::Sidekick, Some(&wide), 680.0);
    assert!((placement.left - (680.0 + 9.6 - 96.0)).abs() < 1e-4);
    assert!((placement.anchor_from_right.expect("sidekick") - (-9.6 + 86.4)).abs() < 1e-4);
}

#[test]
fn a_missing_anchor_is_bottom_centre() {
    let placement = place(MascotMode::Center, None, 680.0);
    assert_eq!(placement.left, 340.0 - 96.0);
    assert!((placement.top - (10.1 - 192.0)).abs() < 1e-4);
}

#[test]
fn mode_comes_from_the_setting() {
    assert_eq!(MascotMode::from_setting(None), MascotMode::Center);
    assert_eq!(
        MascotMode::from_setting(Some("sidekick")),
        MascotMode::Sidekick
    );
    assert_eq!(MascotMode::from_setting(Some("off")), MascotMode::Off);
    assert_eq!(MascotMode::from_setting(Some("bogus")), MascotMode::Center);
}

#[test]
fn file_size_matches_a_retina_srcset() {
    assert_eq!(file_size_for(192.0, 2.0), 384);
    assert_eq!(file_size_for(192.0, 1.0), 192);
    assert_eq!(file_size_for(96.0, 2.0), 192);
    assert_eq!(file_size_for(96.0, 1.0), 96);
    assert_eq!(file_size_for(192.0, 3.0), 384);
}

#[test]
fn a_mirrored_decode_is_the_plain_decode_flipped_left_to_right() {
    let store = dir_store();
    let name = image_name("original", 96);
    let plain = decode(&store, &name, false).expect("the export has the file");
    let mirrored = decode(&store, &name, true).expect("the export has the file");
    let size = plain.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    let (plain, mirrored) = (
        plain.as_bytes(0).expect("one frame"),
        mirrored.as_bytes(0).expect("one frame"),
    );
    assert_eq!(plain.len(), width * height * 4);
    for row in 0..height {
        for column in 0..width {
            let a = (row * width + column) * 4;
            let b = (row * width + (width - 1 - column)) * 4;
            assert_eq!(
                plain[a..a + 4],
                mirrored[b..b + 4],
                "row {row} column {column}"
            );
        }
    }
    assert_ne!(plain, mirrored, "the figure is not symmetric");
}

#[test]
fn a_decode_from_the_pack_equals_a_decode_from_the_directory() {
    let name = image_name("original", 192);
    let from_dir = decode(&dir_store(), &name, false).expect("decodes from the directory");
    let from_pack = decode(&pack_store(), &name, false).expect("decodes from the pack");
    assert_eq!(from_dir.size(0), from_pack.size(0));
    assert_eq!(from_dir.as_bytes(0), from_pack.as_bytes(0));
}

#[test]
fn every_variant_of_the_export_decodes_from_the_pack_at_every_size() {
    let store = pack_store();
    let infos: std::collections::BTreeMap<String, MascotInfo> = serde_json::from_slice(
        &store
            .read("mascots.json")
            .expect("the pack holds mascots.json"),
    )
    .expect("mascots.json parses");
    assert!(infos.len() > 100, "{} variants", infos.len());
    for variant in infos.keys() {
        for size in FILE_SIZES {
            store
                .read(&image_name(variant, size))
                .unwrap_or_else(|error| panic!("{variant} {size}: {error}"));
        }
    }
    // Decoding all of them is slow in a debug build; one per size shows
    // that the entry ranges hold whole images.
    for size in FILE_SIZES {
        decode(&store, &image_name("original", size), false).expect("decodes");
    }
}

#[test]
fn a_missing_image_is_an_error_naming_it() {
    let error = decode(&pack_store(), "snappy-nobody-96.webp", false)
        .map(|_| ())
        .expect_err("the pack has no such image");
    assert!(
        format!("{error:#}").contains("snappy-nobody-96.webp"),
        "{error:#}"
    );
}

#[test]
fn an_image_that_cannot_be_read_keeps_the_os_cause_in_the_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(tmp.path().join("snappy-x-96.webp")).expect("a directory, not a file");
    let store = MascotStore::open(tmp.path()).expect("the directory opens");

    let error = decode(&store, "snappy-x-96.webp", false)
        .map(|_| ())
        .expect_err("a directory is no image");

    let text = format!("{error:#}");
    assert!(text.starts_with("read snappy-x-96.webp: read "), "{text}");
    assert!(text.contains("Is a directory"), "{text}");
    assert!(torchsnap_core::error::find_source::<std::io::Error>(&*error).is_some());
}

#[test]
fn bytes_that_are_no_image_keep_the_decoder_error_as_the_cause() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(tmp.path().join("snappy-x-96.webp"), b"not a webp").expect("write");
    let store = MascotStore::open(tmp.path()).expect("the directory opens");

    let error = decode(&store, "snappy-x-96.webp", false)
        .map(|_| ())
        .expect_err("garbage is no image");

    assert_eq!(error.to_string(), "decode snappy-x-96.webp");
    assert!(torchsnap_core::error::find_source::<image::ImageError>(&*error).is_some());
}

#[test]
fn the_names_follow_the_export() {
    assert_eq!(image_name("original", 192), "snappy-original-192.webp");
}

#[test]
fn the_store_comes_from_the_resolver_by_name() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fake = torchsnap_platform::fake::Fake::new();
    assert!(open_store(&fake).is_none());
    fake.state().resource_dir = Some(tmp.path().to_owned());
    assert!(open_store(&fake).is_none(), "no pack in the directory yet");
    std::fs::copy(pack_path(), tmp.path().join("mascots.pack")).expect("copy the pack");
    let store = open_store(&fake).expect("the pack opens");
    assert!(store.read("mascots.json").is_ok());
}

#[test]
fn an_unreadable_pack_gives_no_store() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(tmp.path().join("mascots.pack"), b"not a zip").expect("write");
    let fake = torchsnap_platform::fake::Fake::new();
    fake.state().resource_dir = Some(tmp.path().to_owned());
    assert!(open_store(&fake).is_none());
}

#[test]
fn an_unreadable_pack_is_logged_with_its_cause() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(tmp.path().join("mascots.pack"), b"not a zip").expect("write");
    let fake = torchsnap_platform::fake::Fake::new();
    fake.state().resource_dir = Some(tmp.path().to_owned());

    let records = crate::test_support::log_capture::logged_during(|| {
        assert!(open_store(&fake).is_none());
    });

    assert_eq!(records.len(), 1, "{records:?}");
    let message = &records[0].message;
    assert!(message.contains("is no mascot pack: "), "{message}");
    assert!(
        !message.trim_end().ends_with("is no mascot pack: "),
        "the zip error follows the colon: {message}"
    );
}

// =========================================================
// The exported data file
// =========================================================

#[test]
fn an_entry_of_the_data_file_gives_its_anchor_and_left_edge_by_their_snake_case_names() {
    let entry: MascotInfo = serde_json::from_str(
        r#"{
            "alt": "Snappy", "nsfw": false, "character": "robot", "group": "SciFi",
            "occasions": [],
            "ground_anchor": {"x": 0.5183, "y": 0.928},
            "box_left": 0.0703
        }"#,
    )
    .expect("an entry the export writes parses");

    assert_eq!(
        entry.ground_anchor,
        Some(Anchor {
            x: 0.5183,
            y: 0.928
        })
    );
    assert_eq!(entry.box_left, Some(0.0703));
}

#[test]
fn the_camel_case_names_of_an_older_export_are_not_read() {
    let entry: MascotInfo = serde_json::from_str(
        r#"{
            "alt": "Snappy", "nsfw": false, "character": "robot", "group": "SciFi",
            "groundAnchor": {"x": 0.5, "y": 0.9}, "boxLeft": 0.1
        }"#,
    )
    .expect("unknown fields are ignored");

    assert_eq!(entry.ground_anchor, None);
    assert_eq!(entry.box_left, None);
}
