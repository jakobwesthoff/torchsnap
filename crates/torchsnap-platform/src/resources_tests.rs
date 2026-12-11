// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::fs;

/// `<root>/Torchsnap.app/Contents/{MacOS/torchsnap,Resources/<names>}`.
fn bundle(root: &Path, names: &[ResourceName]) -> PathBuf {
    let contents = root.join("Torchsnap.app/Contents");
    fs::create_dir_all(contents.join("MacOS")).expect("create MacOS");
    fs::create_dir_all(contents.join("Resources")).expect("create Resources");
    for name in names {
        let path = contents.join("Resources").join(name.bundle_path());
        match name {
            // The pack and the acknowledgements are files, the other
            // names are directories.
            ResourceName::Mascots => fs::write(&path, b"pack").expect("create pack"),
            ResourceName::Acknowledgements => {
                fs::write(&path, b"text").expect("create acknowledgements");
            }
            ResourceName::EmojiFont => {
                fs::create_dir_all(path.parent().expect("a file below fonts/"))
                    .expect("create fonts dir");
                fs::write(&path, b"font").expect("create emoji font");
            }
            _ => fs::create_dir_all(&path).expect("create resource"),
        }
    }
    contents.join("MacOS/torchsnap")
}

fn checkout(root: &Path, names: &[ResourceName]) -> PathBuf {
    let repo = root.join("repo");
    for name in names {
        fs::create_dir_all(repo.join(name.checkout_path())).expect("create checkout dir");
    }
    repo
}

#[test]
fn the_bundle_of_the_running_binary_is_found() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Mascots]);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    let dir = tmp.path().join("Torchsnap.app/Contents/Resources");
    assert_eq!(resources.resource_dir(), Some(dir.clone()));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(dir.join("mascots.pack"))
    );
}

#[test]
fn a_binary_outside_a_bundle_has_no_resource_dir() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(tmp.path().join("target/debug")).expect("create dir");
    let exe = tmp.path().join("target/debug/torchsnap");
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    assert_eq!(resources.resource_dir(), None);
}

#[test]
fn the_override_wins_over_the_bundle_and_falls_through_for_missing_names() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Mascots, ResourceName::Gadgets]);
    let over = tmp.path().join("override");
    fs::create_dir_all(&over).expect("create override dir");
    fs::write(over.join("mascots.pack"), b"pack").expect("create override");
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        Some(over.clone()),
        Some(exe),
        None,
    );
    assert_eq!(resources.resource_dir(), Some(over.clone()));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(over.join("mascots.pack"))
    );
    let bundled = tmp.path().join("Torchsnap.app/Contents/Resources/gadgets");
    assert_eq!(resources.resolve(ResourceName::Gadgets), Some(bundled));
}

#[test]
fn a_missing_override_directory_is_ignored() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        Some(tmp.path().join("nowhere")),
        Some(exe),
        None,
    );
    assert_eq!(
        resources.resource_dir(),
        Some(tmp.path().join("Torchsnap.app/Contents/Resources"))
    );
}

#[test]
fn the_checkout_is_the_last_choice() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Mascots]);
    let repo = checkout(tmp.path(), &[ResourceName::Mascots]);
    let resources =
        ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), Some(repo));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(
            tmp.path()
                .join("Torchsnap.app/Contents/Resources/mascots.pack")
        )
    );
    assert_eq!(resources.resolve(ResourceName::Gadgets), None);
}

#[test]
fn a_bundle_without_the_pack_falls_back_to_the_checkout_directory() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let repo = checkout(tmp.path(), &[ResourceName::Mascots]);
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        None,
        Some(exe),
        Some(repo.clone()),
    );
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(repo.join("assets/mascot"))
    );
}

#[test]
fn the_acknowledgements_file_is_found_in_the_bundle() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Acknowledgements]);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    assert_eq!(
        resources.resolve(ResourceName::Acknowledgements),
        Some(
            tmp.path()
                .join("Torchsnap.app/Contents/Resources/ACKNOWLEDGEMENTS.txt")
        )
    );
}

#[test]
fn outside_a_bundle_the_acknowledgements_are_the_notices_of_the_checkout() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).expect("create repo");
    fs::write(repo.join("THIRD-PARTY-NOTICES"), b"notices").expect("create notices");
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        None,
        Some(exe),
        Some(repo.clone()),
    );
    assert_eq!(
        resources.resolve(ResourceName::Acknowledgements),
        Some(repo.join("THIRD-PARTY-NOTICES"))
    );
}

#[test]
fn without_a_checkout_nothing_outside_the_bundle_resolves() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    checkout(tmp.path(), &ResourceName::ALL);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    for name in ResourceName::ALL {
        assert_eq!(resources.resolve(name), None, "{name:?}");
    }
}

// =========================================================
// An install prefix: `bin/` with `share/torchsnap/`
// =========================================================

/// Creates `relative` below `root` as an empty file, with its directories.
fn touch(root: &Path, relative: &str) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("a file below the root")).expect("create dirs");
    fs::write(&path, b"").expect("create the file");
    path
}

#[test]
fn an_install_prefix_has_its_resources_in_share_torchsnap_next_to_bin() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = touch(tmp.path(), "usr/bin/torchsnap");
    let pack = touch(tmp.path(), "usr/share/torchsnap/mascots.pack");
    let resources = ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, Some(exe), None);
    assert_eq!(
        resources.resource_dir(),
        Some(tmp.path().join("usr/share/torchsnap"))
    );
    assert_eq!(resources.resolve(ResourceName::Mascots), Some(pack));
}

/// A build directory is no install, even with a `share/torchsnap` beside it.
#[test]
fn a_binary_outside_bin_has_no_resource_dir_in_an_install_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = touch(tmp.path(), "target/debug/torchsnap");
    fs::create_dir_all(tmp.path().join("target/share/torchsnap")).expect("create share");
    let resources = ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, Some(exe), None);
    assert_eq!(resources.resource_dir(), None);
    assert_eq!(resources.missing_install_dir(), None);
}

#[test]
fn a_bin_without_share_torchsnap_is_a_broken_install() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = touch(tmp.path(), "opt/torchsnap/bin/torchsnap");
    let resources = ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, Some(exe), None);
    assert_eq!(resources.resource_dir(), None);
    assert_eq!(
        resources.missing_install_dir(),
        Some(tmp.path().join("opt/torchsnap/share/torchsnap"))
    );
}

#[test]
fn a_complete_install_is_not_broken() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = touch(tmp.path(), "usr/bin/torchsnap");
    fs::create_dir_all(tmp.path().join("usr/share/torchsnap")).expect("create share");
    let resources = ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, Some(exe), None);
    assert_eq!(resources.missing_install_dir(), None);
}

#[cfg(not(debug_assertions))]
#[test]
fn a_release_build_has_no_checkout_place() {
    assert_eq!(super::checkout_root(), None);
}

#[cfg(debug_assertions)]
#[test]
fn a_debug_build_finds_its_checkout() {
    let root = super::checkout_root().expect("debug builds know the checkout");
    assert!(root.join("packaging/macos/resources.manifest").is_file());
}

/// A Linux install keeps the emoji font under `share/torchsnap/fonts/`,
/// where the lookup finds it like the mascot pack.
#[test]
fn the_emoji_font_of_a_unix_prefix_install_is_found() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let share = tmp.path().join("prefix/share/torchsnap");
    fs::create_dir_all(share.join("fonts")).expect("create fonts dir");
    fs::write(share.join(ResourceName::EmojiFont.bundle_path()), b"font").expect("create font");
    fs::create_dir_all(tmp.path().join("prefix/bin")).expect("create bin");
    let exe = tmp.path().join("prefix/bin/torchsnap");
    let resources = ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, Some(exe), None);

    assert_eq!(
        resources.resolve(ResourceName::EmojiFont),
        Some(share.join("fonts/TorchsnapEmoji.ttf"))
    );
}

#[test]
fn the_emoji_font_of_a_checkout_is_found_without_an_install() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("assets/fonts")).expect("create fonts dir");
    fs::write(repo.join("assets/fonts/TorchsnapEmoji.ttf"), b"font").expect("create font");
    let resources =
        ResourceLookup::with_places(InstallLayout::UNIX_PREFIX, None, None, Some(repo.clone()));

    assert_eq!(
        resources.resolve(ResourceName::EmojiFont),
        Some(repo.join("assets/fonts/TorchsnapEmoji.ttf"))
    );
}

/// The shipped font is the one file of the checkout the lookup must find
/// for a debug build on Linux.
#[test]
fn the_checkout_has_the_emoji_font_the_name_points_at() {
    let font = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(ResourceName::EmojiFont.checkout_path());
    assert!(font.is_file(), "{}", font.display());
}

/// The macOS bundle does not ship the font, so its lists must not name it.
#[test]
fn the_macos_bundle_lists_do_not_name_the_emoji_font() {
    for list in ["required-resources.txt", "resources.manifest"] {
        let text = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../packaging/macos")
                .join(list),
        )
        .expect("the packaging list exists in the checkout");
        assert!(!text.contains("TorchsnapEmoji"), "{list}");
    }
}
