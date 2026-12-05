// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the shortcut recorder. The gallery has no platform key
//! capture, so a key pressed in a recording shows the rejection hint: the
//! recorder cannot name the physical key. The staged states show what a
//! recording looks like with the platform in place.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Window};

use super::Story;
use crate::controls::shortcut_combo::{Input, Modifiers};
use crate::controls::shortcut_recorder::{KeySource, ShortcutRecorder};

const GROUP: &str = "ShortcutRecorder";

pub const STORIES: &[Story] = &[
    Story {
        group: GROUP,
        name: "idle",
        render: idle,
    },
    Story {
        group: GROUP,
        name: "disabled",
        render: disabled,
    },
    Story {
        group: GROUP,
        name: "recording waiting",
        render: recording_waiting,
    },
    Story {
        group: GROUP,
        name: "recording modifiers",
        render: recording_modifiers,
    },
    Story {
        group: GROUP,
        name: "recording complete",
        render: recording_complete,
    },
    Story {
        group: GROUP,
        name: "recording rejected",
        render: recording_rejected,
    },
];

/// A key source that does nothing.
struct NoKeys;

impl KeySource for NoKeys {
    fn physical_code(&self) -> Option<u16> {
        None
    }
    fn physical_name(&self) -> Option<&'static str> {
        None
    }
    fn pause_hotkeys(&self) {}
    fn resume_hotkeys(&self) {}
}

const COMMAND: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    command: true,
};

/// The recorder of the story `name`, built once and kept across frames so
/// a click on "Change" in the gallery survives the redraw.
fn story(
    name: &'static str,
    window: &mut Window,
    cx: &mut App,
    stage: impl FnOnce(ShortcutRecorder) -> ShortcutRecorder,
) -> AnyElement {
    window
        .use_keyed_state(format!("story-recorder-{name}"), cx, |window, cx| {
            let recorder = ShortcutRecorder::new(
                format!("story-recorder-{name}"),
                "Control+Alt+Space",
                Rc::new(NoKeys),
                window,
                cx,
            );
            stage(recorder)
        })
        .into_any_element()
}

fn idle(window: &mut Window, cx: &mut App) -> AnyElement {
    story("idle", window, cx, |recorder| recorder)
}

fn disabled(window: &mut Window, cx: &mut App) -> AnyElement {
    story("disabled", window, cx, ShortcutRecorder::disabled)
}

fn recording_waiting(window: &mut Window, cx: &mut App) -> AnyElement {
    story("waiting", window, cx, |recorder| {
        recorder.staged([Input::Start])
    })
}

fn recording_modifiers(window: &mut Window, cx: &mut App) -> AnyElement {
    story("modifiers", window, cx, |recorder| {
        recorder.staged([Input::Start, Input::Modifiers(COMMAND)])
    })
}

fn recording_complete(window: &mut Window, cx: &mut App) -> AnyElement {
    story("complete", window, cx, |recorder| {
        recorder.staged([
            Input::Start,
            Input::KeyDown {
                modifiers: COMMAND,
                key: Some("K".to_owned()),
            },
        ])
    })
}

fn recording_rejected(window: &mut Window, cx: &mut App) -> AnyElement {
    story("rejected", window, cx, |recorder| {
        recorder.staged([
            Input::Start,
            Input::KeyDown {
                modifiers: Modifiers::default(),
                key: Some("A".to_owned()),
            },
        ])
    })
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::gallery::Gallery;

    const SELECTORS: [&str; 6] = [
        "story-ShortcutRecorder-idle",
        "story-ShortcutRecorder-disabled",
        "story-ShortcutRecorder-recording waiting",
        "story-ShortcutRecorder-recording modifiers",
        "story-ShortcutRecorder-recording complete",
        "story-ShortcutRecorder-recording rejected",
    ];

    fn height(cx: &mut gpui::VisualTestContext, selector: &'static str) -> f32 {
        let bounds = cx.debug_bounds(selector).expect("the story is drawn");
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
        let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(STORIES.to_vec(), window, cx));
        for selector in SELECTORS {
            assert!(height(cx, selector) > 0.0, "{selector}");
        }
    }

    #[gpui::test]
    fn a_recording_story_has_a_hint_line_below_the_row(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(STORIES.to_vec(), window, cx));
        let idle = height(cx, SELECTORS[0]);
        let waiting = height(cx, SELECTORS[2]);
        let rejected = height(cx, SELECTORS[5]);
        assert!(waiting > idle, "{waiting} is not above {idle}");
        // The rejection hint is longer, so it may wrap to a second line.
        assert!(rejected >= waiting);
    }
}
