// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Visual tests of this crate: every story rendered in light and dark and
//! compared with `tests/references/`. They run with the other tests; `just
//! test-visual` runs only these.

use std::path::{Path, PathBuf};

use torchsnap_ui::test_support::screenshot::Tolerance;

mod alignment;
mod harness;
mod stories;

use harness::{APPEARANCES, check_stories, reference_name, render_story, stale_references};

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

/// Renders every story in both appearances, one after the other, which makes
/// it the longest test of the workspace. The time is the renderings
/// themselves (starting the graphics driver is about a tenth of a second of
/// it), so splitting the test would not lower the CPU time.
/// `.config/nextest.toml` starts it first, so that no run ends waiting for
/// it.
#[test]
fn every_story_matches_its_references() {
    check_stories(&references(), &stories::stories(), Tolerance::EXACT);
}

/// The acceptance check of the runner: a colour that changed in one pixel
/// must fail the comparison, or the references would pin nothing.
#[test]
#[should_panic(expected = "theme-palette-light: 0.00")]
fn a_planted_colour_change_fails() {
    let story = stories::stories()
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

#[test]
fn no_reference_is_left_without_a_story() {
    assert_eq!(
        stale_references(&references(), &stories::stories()),
        Vec::<PathBuf>::new()
    );
}
