// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The render harness of the visual tests: each registered story is
//! rendered in the light and the dark appearance and compared with
//! tracked references.
//!
//! [`check_stories`] takes the directory of the references. The story
//! "Filter pill" / "on" leaves `filter-pill-on-light.png` and
//! `filter-pill-on-dark.png` in it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui::{
    App, Bounds, Context, IntoElement, Pixels, Render, TestAppContext, VisualTestContext, Window,
    WindowAppearance, div, prelude::*, px, size,
};

use torchsnap_ui::test_support::screenshot::{
    Scene, Tolerance, capture, compare_to_reference, platform_references, reference_names,
    screenshots_dir,
};
use torchsnap_ui::theme::{self, Theme};

use crate::stories::Story;

/// The two appearances every story is rendered in, with the suffix their
/// reference carries.
pub const APPEARANCES: [(&str, WindowAppearance); 2] = [
    ("light", WindowAppearance::Light),
    ("dark", WindowAppearance::Dark),
];

/// The window around a story: the theme's card colour behind it, as the
/// components sit on cards, and some room so shadows and focus rings are
/// not cut off at the window's edge. The story sits under a debug
/// selector, so a test can measure where it was drawn.
struct StoryWindow {
    story: Story,
}

impl Render for StoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        theme::window_root(cx)
            .p(px(PADDING))
            .bg(palette.surface)
            .child(
                div()
                    .debug_selector({
                        let selector = selector(&self.story);
                        move || selector
                    })
                    .child((self.story.render)(window, cx)),
            )
    }
}

fn selector(story: &Story) -> String {
    format!("story-{}-{}", story.group, story.name)
}

/// Opens `story` in a test window, in the light appearance. Its bounds
/// are read with [`story_bounds`].
pub fn open_story(cx: &mut TestAppContext, story: Story) -> &mut VisualTestContext {
    let (_, cx) = cx.add_window_view(|window, cx| {
        Theme::sync(window.appearance(), cx);
        StoryWindow { story }
    });
    cx
}

/// Where `story` was drawn in a window of [`open_story`], `None` when it
/// was not drawn at all.
pub fn story_bounds(cx: &mut VisualTestContext, story: &Story) -> Option<Bounds<Pixels>> {
    // `debug_bounds` takes a `'static` selector. A test run may leak it.
    cx.debug_bounds(Box::leak(selector(story).into_boxed_str()))
}

const PADDING: f32 = 16.0;

fn story_size(story: &Story) -> gpui::Size<Pixels> {
    let (width, height) = story.window_size();
    size(px(width + 2.0 * PADDING), px(height + 2.0 * PADDING))
}

/// Renders `story` under `appearance` and returns its pixels.
pub fn render_story(story: Story, appearance: WindowAppearance) -> image::RgbaImage {
    let tab_stops = story.tab_stops;
    capture(Scene::new(
        story_size(&story),
        appearance,
        |_: &mut App| {},
        move |_: &mut Window, cx: &mut App| cx.new(|_| StoryWindow { story }),
        move |cx: &mut gpui::HeadlessAppContext, handle: &gpui::WindowHandle<StoryWindow>| {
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
    ))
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

/// The reference files of this platform in `references` that no story
/// produces any more. A removed or renamed story would otherwise leave an
/// image that nothing compares and nobody deletes. The paths point into the
/// directory the listing read, so deleting them cannot touch another
/// platform's references.
pub fn stale_references(references: &Path, stories: &[Story]) -> Vec<PathBuf> {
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
        .map(|name| platform_references(references).join(format!("{name}.png")))
        .collect()
}

/// Deletes the references that no story produces any more.
pub fn delete_stale_references(references: &Path, stories: &[Story]) {
    for path in stale_references(references, stories) {
        std::fs::remove_file(&path).expect("a stale reference can be deleted");
    }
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

    if update {
        delete_stale_references(references, stories);
    } else {
        for path in stale_references(references, stories) {
            failures.push(format!(
                "{}: reference without a story. Run with TORCHSNAP_UPDATE_REFERENCES=1 \
                 to delete it.",
                path.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[path = "harness_tests.rs"]
mod tests;
