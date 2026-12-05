// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Visual tests of the gallery stories: each registered story is rendered
//! in the light and the dark appearance and compared with tracked
//! references. The gallery example shows the same stories, so what the
//! references pin is what a developer sees there.
//!
//! [`check_stories`] takes the directory of the references. The story
//! "Filter pill" / "on" leaves `filter-pill-on-light.png` and
//! `filter-pill-on-dark.png` in it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui::{
    App, Context, IntoElement, Pixels, Render, Window, WindowAppearance, prelude::*, px, size,
};

use super::screenshot::{
    Scene, Tolerance, capture, compare_to_reference, reference_names, screenshots_dir,
};
use crate::gallery::Story;
use crate::theme;

/// The two appearances every story is rendered in, with the suffix their
/// reference carries.
pub const APPEARANCES: [(&str, WindowAppearance); 2] = [
    ("light", WindowAppearance::Light),
    ("dark", WindowAppearance::Dark),
];

/// The window around a story: the theme's card colour behind it, as the
/// components sit on cards, and some room so shadows and focus rings are
/// not cut off at the window's edge.
struct StoryWindow {
    story: Story,
}

impl Render for StoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        theme::window_root(cx)
            .p(px(PADDING))
            .bg(palette.surface)
            .child((self.story.render)(window, cx))
    }
}

const PADDING: f32 = 16.0;

fn story_size(story: &Story) -> gpui::Size<Pixels> {
    let (width, height) = story.window_size();
    size(px(width + 2.0 * PADDING), px(height + 2.0 * PADDING))
}

/// Renders `story` under `appearance` and returns its pixels.
pub fn render_story(story: Story, appearance: WindowAppearance) -> image::RgbaImage {
    let tab_stops = story.tab_stops;
    capture(Scene {
        size: story_size(&story),
        appearance,
        setup: |_: &mut App| {},
        build: move |_: &mut Window, cx: &mut App| cx.new(|_| StoryWindow { story }),
        drive: move |cx: &mut gpui::HeadlessAppContext,
                     handle: &gpui::WindowHandle<StoryWindow>| {
            if tab_stops == 0 {
                return;
            }
            cx.update_window((*handle).into(), |_, window, cx| {
                // The Tab key switches the window to keyboard focus, which
                // is what makes a control draw its focus ring. The key has
                // no binding in the visual window, so `focus_next` does
                // the move.
                window.dispatch_keystroke(
                    gpui::Keystroke::parse("tab").expect("tab is a valid key"),
                    cx,
                );
                for _ in 0..tab_stops {
                    window.focus_next(cx);
                }
            })
            .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

/// `text` as a file name part: lowercase, with every run of other
/// characters as one hyphen.
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// The file stem the references of `story` share, from its group and name.
pub fn reference_stem(story: &Story) -> String {
    format!("{}-{}", slug(story.group), slug(story.name))
}

/// The reference name of `story` under the appearance called `suffix`.
pub fn reference_name(story: &Story, suffix: &str) -> String {
    format!("{}-{suffix}", reference_stem(story))
}

/// The references in `references` no story produces any more, as file
/// stems. A removed or renamed story would otherwise leave an image that
/// nothing compares and nobody deletes.
pub fn stale_references(references: &Path, stories: &[Story]) -> Vec<String> {
    let expected: BTreeSet<String> = stories
        .iter()
        .flat_map(|story| {
            APPEARANCES
                .iter()
                .map(|(suffix, _)| reference_name(story, suffix))
        })
        .collect();
    reference_names(references)
        .into_iter()
        .filter(|name| !expected.contains(name))
        .collect()
}

/// The first reference stem that two stories share. Names that differ
/// only in case or punctuation collapse to one stem.
pub fn duplicate_stem(stories: &[Story]) -> Option<String> {
    let mut seen = BTreeSet::new();
    stories
        .iter()
        .map(reference_stem)
        .find(|stem| !seen.insert(stem.clone()))
}

/// Renders every story in both appearances and compares each image with
/// its reference. Every failure is collected before the panic, so one run
/// shows all changed stories. `TORCHSNAP_UPDATE_REFERENCES` rewrites the
/// references instead, and deletes the stale ones.
pub fn check_stories(references: &Path, stories: &[Story], tolerance: Tolerance) {
    let update = std::env::var_os("TORCHSNAP_UPDATE_REFERENCES").is_some();
    let actual_dir: PathBuf = screenshots_dir();
    let mut failures = Vec::new();

    assert_eq!(
        duplicate_stem(stories),
        None,
        "two stories share a reference name"
    );
    for story in stories {
        for (suffix, appearance) in APPEARANCES {
            let image = render_story(*story, appearance);
            if let Err(message) = compare_to_reference(
                references,
                &actual_dir,
                &reference_name(story, suffix),
                &image,
                tolerance,
                update,
            ) {
                failures.push(message);
            }
        }
    }

    for name in stale_references(references, stories) {
        if update {
            std::fs::remove_file(references.join(format!("{name}.png")))
                .expect("a stale reference can be deleted");
        } else {
            failures.push(format!(
                "{name}: reference without a story. Run with TORCHSNAP_UPDATE_REFERENCES=1 \
                 to delete it."
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(test)]
mod tests {
    use gpui::div;

    use super::*;

    fn story(group: &'static str, name: &'static str) -> Story {
        Story::new(group, name, |_: &mut Window, _: &mut App| {
            div().into_any_element()
        })
    }

    /// A reference directory holding empty files of these names, removed when the test ends.
    fn references_with(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("the scratch directory can be created");
        for file in files {
            std::fs::write(dir.path().join(file), b"").expect("the scratch file can be written");
        }
        dir
    }

    /// The pixels that differ between two renderings of one button, one
    /// with keyboard focus on its tab stop.
    #[test]
    fn a_story_with_a_tab_stop_shows_the_focus_ring_of_its_control() {
        let button = Story::new("Button", "ring", |_: &mut Window, _: &mut App| {
            crate::controls::button::Button::new("story-ring", "Install").into_any_element()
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
            crate::controls::button::Button::new("story-ring", "Install").into_any_element()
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
            Vec::<String>::new()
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
            ["tag-neutral-light"]
        );
    }

    #[test]
    fn a_missing_reference_directory_has_no_stale_references() {
        let scratch = tempfile::tempdir().expect("the scratch directory can be created");
        let dir = scratch.path().join("absent");
        assert_eq!(
            stale_references(&dir, &[story("Badge", "neutral")]),
            Vec::<String>::new()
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
}
