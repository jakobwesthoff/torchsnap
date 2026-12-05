// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_ui::controls::button::Button;

use super::*;

fn story(group: &'static str, name: &'static str) -> Story {
    Story::new(group, name, |_: &mut Window, _: &mut App| {
        div().into_any_element()
    })
}

/// A reference directory holding empty files of these names in its
/// directory for this platform, removed when the test ends.
fn references_with(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("the scratch directory can be created");
    let platform = torchsnap_ui::test_support::screenshot::platform_references(dir.path());
    std::fs::create_dir_all(&platform).expect("the platform directory can be created");
    for file in files {
        std::fs::write(platform.join(file), b"").expect("the scratch file can be written");
    }
    dir
}

/// The pixels that differ between two renderings of one button, one
/// with keyboard focus on its tab stop.
#[test]
fn a_story_with_a_tab_stop_shows_the_focus_ring_of_its_control() {
    let button = Story::new("Button", "ring", |_: &mut Window, _: &mut App| {
        Button::new("story-ring", "Install").into_any_element()
    });
    let (_, appearance) = APPEARANCES[0];

    let unfocused = render_story(button, appearance);
    let focused = render_story(button.focus_tab(1), appearance);

    assert_eq!(unfocused.dimensions(), focused.dimensions());
    assert_ne!(unfocused, focused, "the focused button has a ring");
}

#[test]
fn a_story_without_tab_stops_renders_the_same_twice() {
    let button = Story::new("Button", "ring", |_: &mut Window, _: &mut App| {
        Button::new("story-ring", "Install").into_any_element()
    });
    let (_, appearance) = APPEARANCES[0];

    assert_eq!(
        render_story(button, appearance),
        render_story(button, appearance)
    );
}

#[test]
fn a_story_expects_a_light_and_a_dark_reference() {
    let dir = references_with(&["badge-neutral-light.png", "badge-neutral-dark.png"]);
    assert_eq!(
        stale_references(dir.path(), &[story("Badge", "neutral")]),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn references_of_removed_stories_are_stale() {
    let dir = references_with(&[
        "badge-neutral-light.png",
        "badge-neutral-dark.png",
        "tag-neutral-light.png",
        "notes.txt",
    ]);
    assert_eq!(
        stale_references(dir.path(), &[story("Badge", "neutral")]),
        [
            torchsnap_ui::test_support::screenshot::platform_references(dir.path())
                .join("tag-neutral-light.png")
        ]
    );
}

#[test]
fn the_update_deletes_the_stale_reference_of_this_platform_only() {
    let dir = references_with(&["tag-neutral-light.png"]);
    let platform = torchsnap_ui::test_support::screenshot::platform_references(dir.path());
    let other = dir.path().join("tag-neutral-light.png");
    // On macOS the platform directory is the base directory itself, so
    // there is no second file to keep and the file below is the stale one.
    let keeps_other = platform != dir.path();
    if keeps_other {
        std::fs::write(&other, b"").expect("the scratch file can be written");
    }

    delete_stale_references(dir.path(), &[story("Badge", "neutral")]);

    assert!(!platform.join("tag-neutral-light.png").exists());
    assert_eq!(
        other.exists(),
        keeps_other,
        "the other platform's file stays"
    );
}

#[test]
fn the_update_deletes_a_stale_reference_without_a_file_for_the_other_platform() {
    let dir = references_with(&["tag-neutral-light.png", "badge-neutral-light.png"]);
    let platform = torchsnap_ui::test_support::screenshot::platform_references(dir.path());

    delete_stale_references(dir.path(), &[story("Badge", "neutral")]);

    assert!(!platform.join("tag-neutral-light.png").exists());
    assert!(platform.join("badge-neutral-light.png").exists());
}

#[test]
fn a_missing_reference_directory_has_no_stale_references() {
    let scratch = tempfile::tempdir().expect("the scratch directory can be created");
    let dir = scratch.path().join("absent");
    assert_eq!(
        stale_references(&dir, &[story("Badge", "neutral")]),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn a_reference_is_named_after_group_name_and_appearance() {
    let story = story("Filter pill", "on");
    assert_eq!(reference_name(&story, "light"), "filter-pill-on-light");
}

#[test]
fn punctuation_in_a_name_becomes_one_hyphen() {
    let story = story("Banner", "info, with  action!");
    assert_eq!(reference_stem(&story), "banner-info-with-action");
}

#[test]
fn a_story_is_rendered_in_a_window_of_its_size_and_padding() {
    let sized = story("Badge", "neutral").sized(100., 40.);
    assert_eq!(story_size(&sized), size(px(132.), px(72.)));
    let default = story("Badge", "neutral");
    assert_eq!(story_size(&default), size(px(392.), px(128.)));
}

#[test]
fn stories_that_collapse_to_one_stem_are_found() {
    let list = [
        story("Button", "primary"),
        story("Tag", "neutral"),
        story("button", "Primary!"),
    ];
    assert_eq!(duplicate_stem(&list), Some("button-primary".to_owned()));
    assert_eq!(duplicate_stem(&list[..2]), None);
}

fn forty_points_high(group: &'static str, name: &'static str) -> Story {
    Story::new(group, name, |_: &mut Window, _: &mut App| {
        div().h(px(40.)).into_any_element()
    })
}

#[gpui::test]
fn an_opened_story_is_drawn_under_its_group_and_name(cx: &mut TestAppContext) {
    let story = forty_points_high("Button", "default");
    let cx = open_story(cx, story);
    let bounds = story_bounds(cx, &story).expect("the story is drawn");
    assert_eq!(f32::from(bounds.size.height), 40.0);
}

#[gpui::test]
fn a_story_that_was_not_opened_has_no_bounds(cx: &mut TestAppContext) {
    let opened = forty_points_high("Button", "default");
    let other = forty_points_high("Switch", "on");
    let cx = open_story(cx, opened);
    assert!(story_bounds(cx, &other).is_none());
}

#[gpui::test]
fn an_opened_story_installs_the_window_appearance(cx: &mut TestAppContext) {
    let cx = open_story(cx, forty_points_high("Button", "default"));
    cx.update(|_, cx| {
        assert_eq!(
            Theme::of(cx).appearance,
            torchsnap_ui::theme::Appearance::Light
        );
    });
}
