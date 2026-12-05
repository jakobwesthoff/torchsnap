// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::WindowAppearance;

use super::super::resource_dir;
use super::*;

#[test]
fn the_bundle_of_a_mascot_scene_holds_the_pack_and_the_others_do_not() {
    let with = resource_dir(Variant::WithMascot);
    let without = resource_dir(Variant::Plain);

    assert!(with.path().join("mascots.pack").is_file());
    assert!(!without.path().join("mascots.pack").exists());
}

#[test]
fn the_last_page_shows_snappy_where_the_plain_one_shows_none() {
    let plain = welcome_image(WindowAppearance::Light, LAST_PAGE, Variant::Plain);
    let with_snappy = welcome_image(WindowAppearance::Light, LAST_PAGE, Variant::WithMascot);

    assert_eq!(plain.dimensions(), with_snappy.dimensions());
    let differing = plain
        .pixels()
        .zip(with_snappy.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        differing > 2_000,
        "only {differing} pixels differ: the figure is missing"
    );
}

#[test]
fn the_pages_of_the_docs_are_the_first_the_startup_one_and_the_last() {
    assert_eq!(
        PAGES.map(|(name, forward, _)| (name, forward)),
        [
            ("welcome-start", 0),
            ("welcome-startup-updates", 2),
            ("welcome-done", 3)
        ]
    );
    assert!(
        PAGES[2].2 == Variant::WithMascot,
        "the last page has Snappy"
    );
}
