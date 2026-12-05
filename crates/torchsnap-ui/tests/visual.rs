// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Visual tests of this crate: every story rendered in light and dark and
//! compared with `tests/references/`. Run by `just test-visual`.

use std::path::{Path, PathBuf};

use torchsnap_ui::gallery;
use torchsnap_ui::test_support::screenshot::Tolerance;
use torchsnap_ui::test_support::visual::{
    APPEARANCES, check_stories, reference_name, render_story, stale_references,
};

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

#[test]
fn every_story_matches_its_references() {
    check_stories(&references(), &gallery::stories(), Tolerance::EXACT);
}

/// The acceptance check of the runner: a colour that changed in one pixel
/// must fail the comparison, or the references would pin nothing.
#[test]
#[should_panic(expected = "theme-palette-light: 0.00")]
fn a_planted_colour_change_fails() {
    let story = gallery::stories()
        .into_iter()
        .find(|story| (story.group, story.name) == ("Theme", "palette"))
        .expect("the theme palette story is registered");
    let mut image = render_story(story, APPEARANCES[0].1);
    image.put_pixel(20, 20, image::Rgba([0, 0, 255, 255]));
    let scratch = tempfile::tempdir().expect("the scratch directory can be created");
    let actual_dir = scratch.path();
    let name = reference_name(&story, APPEARANCES[0].0);
    torchsnap_ui::test_support::screenshot::compare_to_reference(
        &references(),
        actual_dir,
        &name,
        &image,
        Tolerance::EXACT,
        false,
    )
    .unwrap_or_else(|message| panic!("{message}"));
}

/// Two renderings of one story are equal, the other acceptance check:
/// a reference is only worth tracking when a rerun cannot differ from it.
/// It runs over every story, so an animation or a clock in a new story
/// shows up here and not as a flaky reference.
#[test]
fn rendering_twice_gives_the_same_pixels() {
    for story in gallery::stories() {
        for (_, appearance) in APPEARANCES {
            assert_eq!(
                render_story(story, appearance),
                render_story(story, appearance),
                "{} / {} differs between two renderings",
                story.group,
                story.name
            );
        }
    }
}

#[test]
fn no_reference_is_left_without_a_story() {
    assert_eq!(
        stale_references(&references(), &gallery::stories()),
        Vec::<String>::new()
    );
}
