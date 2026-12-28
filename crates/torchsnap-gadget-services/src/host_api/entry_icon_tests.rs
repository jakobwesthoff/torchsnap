// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use torchsnap_storage::StorageKey;

use super::*;
use crate::images::icons::IconCache;

#[test]
fn a_data_url_holds_at_most_the_limit() {
    let at_limit = "x".repeat(MAX_DATA_URL_BYTES);
    assert_eq!(
        DataUrl::new(at_limit.clone())
            .expect("at the limit")
            .as_str(),
        at_limit
    );
    assert_eq!(DataUrl::new("x".repeat(MAX_DATA_URL_BYTES + 1)), None);
}

#[test]
fn a_path_inside_the_package_is_taken_as_written() {
    for path in [
        "icon.svg",
        "assets/icon.svg",
        "assets/12:30.svg",
        "assets/..hidden",
    ] {
        let parsed = GadgetAssetPath::parse(path).expect("a path inside the package");
        assert_eq!(parsed.as_str(), path);
    }
}

#[test]
fn a_path_that_could_leave_the_package_is_refused_by_its_kind() {
    for (path, why) in [
        ("/etc/passwd", AssetPathError::Absolute),
        ("C:\\x.png", AssetPathError::Absolute),
        ("c:/x.png", AssetPathError::Absolute),
        ("file:///etc/passwd", AssetPathError::QualifiedUrl),
        ("../secret.png", AssetPathError::ParentSegment),
        ("a\\..\\b", AssetPathError::ParentSegment),
        ("a\\b", AssetPathError::Backslash),
        ("data:image/png", AssetPathError::Colon),
    ] {
        assert_eq!(GadgetAssetPath::parse(path), Err(why), "{path}");
    }
}

#[test]
fn only_an_icon_that_has_to_be_decoded_is_a_picture() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let cached = IconCache::new(dir.path().to_path_buf())
        .ensure_icon(
            &torchsnap_gadget_manifest::test_support::gid("g"),
            &StorageKey::new("app"),
            None,
            || Ok(Some(image::DynamicImage::new_rgba8(4, 4))),
        )
        .expect("the icon is cached");
    let pictures = [
        EntryIcon::Data(DataUrl::new("data:,x".into()).expect("a short URL")),
        EntryIcon::GadgetFile {
            gadget: torchsnap_gadget_manifest::test_support::gid("g"),
            path: GadgetAssetPath::parse("a.png").expect("a relative path"),
        },
        EntryIcon::Favicon(
            FaviconRef::parse(&format!("{}.png", &*StorageKey::new("site")))
                .expect("a key and an extension"),
        ),
        EntryIcon::Cached(cached),
    ];
    for icon in pictures {
        assert!(icon.is_picture(), "{icon:?}");
    }
    let drawn = [
        EntryIcon::Hero("star".into()),
        EntryIcon::Emoji("x".into()),
        EntryIcon::Template(
            TemplateIcon::new(PathBuf::from("/icons/a.svg")).expect("an absolute path"),
        ),
    ];
    for icon in drawn {
        assert!(!icon.is_picture(), "{icon:?}");
    }
}
