// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Visual tests of this crate: every story rendered in light and dark and
//! compared with `tests/references/`. Run by `just test-visual`.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use torchsnap_ui::test_support::screenshot::Tolerance;
use torchsnap_ui::test_support::visual::{
    APPEARANCES, Story, check_stories, render_story, stale_references,
};
use torchsnap_ui::theme;

/// Text on the card colour and one swatch per palette colour that is
/// drawn as a fill. It pins the harness itself (fonts load, both palettes
/// reach the story, the card colour is the background) before any
/// component has a story.
fn palette_swatches(_: &mut Window, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    let swatch = |colour| div().size(px(32.)).bg(colour);
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_color(palette.text_primary)
                .child("Primary text on the card"),
        )
        .child(
            div()
                .text_color(palette.text_secondary)
                .child("Secondary text on the card"),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(swatch(palette.surface_inset))
                .child(swatch(palette.border))
                .child(swatch(palette.accent))
                .child(swatch(palette.selection))
                .child(swatch(palette.error)),
        )
        .into_any_element()
}

/// Every story of this crate. A component's package adds its stories
/// here, in the order they appear in the gallery.
fn stories() -> Vec<Story> {
    vec![Story {
        name: "harness-palette",
        size: (320., 140.),
        build: palette_swatches,
    }]
}

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

#[test]
fn every_story_matches_its_references() {
    check_stories(&references(), &stories(), Tolerance::EXACT);
}

/// The acceptance check of the runner: a colour that changed in one pixel
/// must fail the comparison, or the references would pin nothing.
#[test]
#[should_panic(expected = "harness-palette-light: 0.00")]
fn a_planted_colour_change_fails() {
    let story = stories()[0];
    let mut image = render_story(story, APPEARANCES[0].1);
    image.put_pixel(20, 20, image::Rgba([0, 0, 255, 255]));
    let (actual_dir, name) = (
        std::env::temp_dir().join(format!("torchsnap-planted-{}", std::process::id())),
        "harness-palette-light",
    );
    torchsnap_ui::test_support::screenshot::compare_to_reference(
        &references(),
        &actual_dir,
        name,
        &image,
        Tolerance::EXACT,
        false,
    )
    .unwrap_or_else(|message| panic!("{message}"));
}

/// Two renderings of one story are equal, the other acceptance check:
/// a reference is only worth tracking when a rerun cannot differ from it.
#[test]
fn rendering_twice_gives_the_same_pixels() {
    for (_, appearance) in APPEARANCES {
        let story = stories()[0];
        assert_eq!(
            render_story(story, appearance),
            render_story(story, appearance)
        );
    }
}

#[test]
fn no_reference_is_left_without_a_story() {
    assert_eq!(
        stale_references(&references(), &stories()),
        Vec::<String>::new()
    );
}
