// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::harness::{open_story, story_bounds};

const SELECTORS: [&str; 5] = [
    "story-ShortcutRecorder-idle",
    "story-ShortcutRecorder-disabled",
    "story-ShortcutRecorder-recording waiting",
    "story-ShortcutRecorder-recording modifiers",
    "story-ShortcutRecorder-recording rejected",
];

/// The height of the story called `selector`, drawn in a window of its own.
fn height(cx: &mut TestAppContext, selector: &str) -> f32 {
    let story = STORIES
        .iter()
        .find(|story| format!("story-{}-{}", story.group, story.name) == selector)
        .expect("the selector names a story");
    let cx = open_story(cx, *story);
    let bounds = story_bounds(cx, story).expect("the story is drawn");
    f32::from(bounds.size.height)
}

#[test]
fn the_selectors_name_the_stories() {
    let names: Vec<_> = STORIES
        .iter()
        .map(|story| format!("story-{}-{}", story.group, story.name))
        .collect();
    assert_eq!(names, SELECTORS);
}

#[gpui::test]
fn every_recorder_story_is_drawn(cx: &mut TestAppContext) {
    for selector in SELECTORS {
        assert!(height(cx, selector) > 0.0, "{selector}");
    }
}

#[gpui::test]
fn a_recording_story_has_a_hint_line_below_the_row(cx: &mut TestAppContext) {
    let idle = height(cx, SELECTORS[0]);
    let waiting = height(cx, SELECTORS[2]);
    let rejected = height(cx, SELECTORS[4]);
    assert!(waiting > idle, "{waiting} is not above {idle}");
    // The rejection hint is longer, so it may wrap to a second line.
    assert!(rejected >= waiting);
}
