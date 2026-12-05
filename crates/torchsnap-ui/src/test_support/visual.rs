// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Visual tests of stories: functions that return one element, rendered
//! in the light and the dark appearance and compared with tracked
//! references. The gallery example shows the same functions, so what the
//! references pin is what a developer sees there.
//!
//! A crate keeps its stories in a list and calls [`check_stories`] with
//! the directory of its references. A story called `badge` leaves
//! `badge-light.png` and `badge-dark.png` in it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Context, IntoElement, Pixels, Render, Window, WindowAppearance, div,
    prelude::*, px, size,
};

use super::screenshot::{
    Scene, Tolerance, capture, compare_to_reference, reference_names, screenshots_dir,
};
use crate::theme;

/// The two appearances every story is rendered in, with the suffix their
/// reference carries.
pub const APPEARANCES: [(&str, WindowAppearance); 2] = [
    ("light", WindowAppearance::Light),
    ("dark", WindowAppearance::Dark),
];

/// One element to look at. The name is the file stem of its references, so
/// it stays stable and unique within a list.
#[derive(Clone, Copy)]
pub struct Story {
    pub name: &'static str,
    /// The window's width and height in points. A story that grows
    /// (a menu, a list) is given the size it can reach.
    pub size: (f32, f32),
    pub build: fn(&mut Window, &mut App) -> AnyElement,
}

/// The window around a story: the theme's card colour behind it, as the
/// components sit on cards, and some room so shadows and focus rings are
/// not cut off at the window's edge.
struct StoryWindow {
    story: Story,
}

impl Render for StoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .size_full()
            .p(px(PADDING))
            .bg(palette.surface)
            .child((self.story.build)(window, cx))
    }
}

const PADDING: f32 = 16.0;

fn story_size(story: &Story) -> gpui::Size<Pixels> {
    size(px(story.size.0), px(story.size.1))
}

/// Renders `story` under `appearance` and returns its pixels.
pub fn render_story(story: Story, appearance: WindowAppearance) -> image::RgbaImage {
    capture(Scene {
        size: story_size(&story),
        appearance,
        setup: |_: &mut App| {},
        build: move |_: &mut Window, cx: &mut App| cx.new(|_| StoryWindow { story }),
        drive: |_: &mut gpui::HeadlessAppContext, _: &gpui::WindowHandle<StoryWindow>| {},
        view: std::marker::PhantomData,
    })
}

/// The reference name of `story` under the appearance called `suffix`.
pub fn reference_name(story: &Story, suffix: &str) -> String {
    format!("{}-{suffix}", story.name)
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

/// The first name that appears twice in `stories`.
pub fn duplicate_name(stories: &[Story]) -> Option<&'static str> {
    let mut seen = BTreeSet::new();
    stories
        .iter()
        .map(|story| story.name)
        .find(|name| !seen.insert(*name))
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
        duplicate_name(stories),
        None,
        "two stories share a name, so they would share references"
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
    use super::*;

    fn nothing(_: &mut Window, _: &mut App) -> AnyElement {
        div().into_any_element()
    }

    fn story(name: &'static str) -> Story {
        Story {
            name,
            size: (100., 100.),
            build: nothing,
        }
    }

    fn references_with(test: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "torchsnap-visual-tests-{}-{test}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("the scratch directory can be created");
        for file in files {
            std::fs::write(dir.join(file), b"").expect("the scratch file can be written");
        }
        dir
    }

    #[test]
    fn a_story_expects_a_light_and_a_dark_reference() {
        let dir = references_with("complete", &["badge-light.png", "badge-dark.png"]);
        assert_eq!(
            stale_references(&dir, &[story("badge")]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn references_of_removed_stories_are_stale() {
        let dir = references_with(
            "stale",
            &[
                "badge-light.png",
                "badge-dark.png",
                "tag-light.png",
                "notes.txt",
            ],
        );
        assert_eq!(stale_references(&dir, &[story("badge")]), ["tag-light"]);
    }

    #[test]
    fn a_missing_reference_directory_has_no_stale_references() {
        let dir = std::env::temp_dir().join("torchsnap-visual-tests-absent");
        assert_eq!(
            stale_references(&dir, &[story("badge")]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_repeated_story_name_is_found() {
        assert_eq!(
            duplicate_name(&[story("badge"), story("tag"), story("badge")]),
            Some("badge")
        );
        assert_eq!(duplicate_name(&[story("badge"), story("tag")]), None);
    }
}
