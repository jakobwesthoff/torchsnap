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
use crate::controls::shortcut_combo::Input;
use crate::controls::shortcut_recorder::{KeySource, RecorderText, ShortcutRecorder};
use crate::keys::Modifiers;

const GROUP: &str = "ShortcutRecorder";

pub const STORIES: &[Story] = &[
    Story::new(GROUP, "idle", idle),
    Story::new(GROUP, "disabled", disabled),
    Story::new(GROUP, "recording waiting", recording_waiting),
    Story::new(GROUP, "recording modifiers", recording_modifiers),
    Story::new(GROUP, "recording rejected", recording_rejected),
];

/// English sample wording of the recorder's strings: demo content of the
/// gallery, also used by the recorder's own tests.
pub fn sample_text() -> RecorderText {
    RecorderText {
        hint_idle: "Hold ⌃, ⌥ or ⌘ and press a key. F-keys work on their own. Esc cancels.".into(),
        hint_rejected: "Add ⌃, ⌥ or ⌘. Without one, the key would stop working in every other app."
            .into(),
        cancel: "Cancel shortcut recording".into(),
        change_button: "Change".into(),
        waiting: "waiting…".into(),
        group: "Shortcut".into(),
        not_set: "not set".into(),
        change_name: |label, combo| match label {
            Some(label) => format!("Change shortcut: {label}, now {combo}"),
            None => format!("Change shortcut, now {combo}"),
        },
        committed: |combo| format!("Shortcut set to {combo}"),
    }
}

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
                sample_text(),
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
#[path = "shortcut_recorder_tests.rs"]
mod tests;
