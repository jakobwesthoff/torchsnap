// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the shortcut recorder. The visual window has no platform key
//! capture, so a key pressed in a recording shows the rejection hint: the
//! recorder cannot name the physical key. The staged states show what a
//! recording looks like with the platform in place.

use std::rc::Rc;

use gpui::{AnyElement, App, Context, IntoElement, Window};

use super::Story;
use torchsnap_ui::controls::shortcut_combo::Input;
use torchsnap_ui::controls::shortcut_recorder::{KeySource, ShortcutRecorder};
use torchsnap_ui::keys::{Modifiers, PhysicalKey};
use torchsnap_ui::test_support::sample_recorder_text;

const GROUP: &str = "ShortcutRecorder";

pub const STORIES: &[Story] = &[
    Story::new(GROUP, "idle", idle),
    Story::new(GROUP, "disabled", disabled),
    Story::new(GROUP, "recording waiting", recording_waiting),
    Story::new(GROUP, "recording modifiers", recording_modifiers),
    Story::new(GROUP, "recording rejected", recording_rejected),
];

/// A key source that does nothing.
struct NoKeys;

impl KeySource for NoKeys {
    fn physical_code(&self) -> Option<u16> {
        None
    }
    fn physical_key(&self) -> Option<PhysicalKey> {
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
/// a click on "Change" survives the redraw.
fn story(
    name: &'static str,
    window: &mut Window,
    cx: &mut App,
    stage: impl FnOnce(ShortcutRecorder, &mut Context<ShortcutRecorder>) -> ShortcutRecorder,
) -> AnyElement {
    window
        .use_keyed_state(format!("story-recorder-{name}"), cx, |window, cx| {
            let recorder = ShortcutRecorder::new(
                format!("story-recorder-{name}"),
                "Control+Alt+Space",
                Rc::new(NoKeys),
                sample_recorder_text(),
                window,
                cx,
            );
            stage(recorder, cx)
        })
        .into_any_element()
}

fn idle(window: &mut Window, cx: &mut App) -> AnyElement {
    story("idle", window, cx, |recorder, _| recorder)
}

fn disabled(window: &mut Window, cx: &mut App) -> AnyElement {
    story("disabled", window, cx, |mut recorder, cx| {
        recorder.set_disabled(true, cx);
        recorder
    })
}

fn recording_waiting(window: &mut Window, cx: &mut App) -> AnyElement {
    story("waiting", window, cx, |recorder, _| {
        recorder.staged([Input::Start])
    })
}

fn recording_modifiers(window: &mut Window, cx: &mut App) -> AnyElement {
    story("modifiers", window, cx, |recorder, _| {
        recorder.staged([Input::Start, Input::Modifiers(COMMAND)])
    })
}

fn recording_rejected(window: &mut Window, cx: &mut App) -> AnyElement {
    story("rejected", window, cx, |recorder, _| {
        recorder.staged([
            Input::Start,
            Input::KeyDown {
                modifiers: Modifiers::default(),
                key: Some(PhysicalKey::Letter('A')),
            },
        ])
    })
}

#[path = "shortcut_recorder_tests.rs"]
mod tests;
