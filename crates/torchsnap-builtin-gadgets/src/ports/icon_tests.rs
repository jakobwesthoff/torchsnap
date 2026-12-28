// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;

use torchsnap_gadget_manifest::test_support::gid;

use super::*;

fn picture() -> anyhow::Result<Option<SystemIcon>> {
    Ok(Some(SystemIcon::Picture(DynamicImage::new_rgba8(16, 16))))
}

#[test]
fn a_picture_is_cached_and_its_file_is_the_icon() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());

    let icon = entry_icon(
        &cache,
        &gid("apps"),
        &icon_key("Safari", None),
        None,
        picture,
    )
    .expect("an icon");

    let EntryIcon::Cached(cached) = &icon else {
        panic!("a picture is cached: {icon:?}");
    };
    assert!(cached.path().starts_with(tmp.path()), "{cached:?}");
    assert!(cached.path().is_file());
}

#[test]
fn a_template_icon_is_its_svg_and_not_cached() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/display-symbolic.svg");

    let icon = entry_icon(
        &cache,
        &gid("panes"),
        &icon_key("display", Some("Adwaita")),
        None,
        || Ok(Some(SystemIcon::TemplateIcon(svg.clone()))),
    );

    assert_eq!(
        icon,
        Some(EntryIcon::Template(
            TemplateIcon::new(svg.clone()).expect("an absolute path"),
        ))
    );
    assert!(
        std::fs::read_dir(tmp.path())
            .expect("the cache folder")
            .next()
            .is_none(),
        "nothing is cached"
    );
}

#[test]
fn a_template_icon_is_asked_for_on_every_pass() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let key = icon_key("display", None);
    let mut asked = 0;

    for _ in 0..2 {
        entry_icon(&cache, &gid("panes"), &key, None, || {
            asked += 1;
            Ok(Some(SystemIcon::TemplateIcon(PathBuf::from(
                "/a-symbolic.svg",
            ))))
        });
    }

    assert_eq!(asked, 2);
}

#[test]
fn no_icon_and_a_failed_icon_give_none() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());

    let none = entry_icon(&cache, &gid("apps"), &icon_key("a", None), None, || {
        Ok(None)
    });
    let failed = entry_icon(&cache, &gid("apps"), &icon_key("b", None), None, || {
        anyhow::bail!("no such icon")
    });

    assert_eq!((none, failed), (None, None));
}

#[test]
fn an_icons_key_changes_with_the_theme_and_not_without_one() {
    assert_eq!(icon_key("Safari", None), StorageKey::new("Safari"));
    assert_ne!(
        icon_key("org.gnome.Calculator.desktop", Some("Adwaita")),
        icon_key("org.gnome.Calculator.desktop", Some("Papirus"))
    );
}
