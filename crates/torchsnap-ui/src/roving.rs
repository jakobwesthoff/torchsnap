// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Roving focus for a group of controls that is one tab stop and moves
//! inside with the arrow keys (the WAI-ARIA radio group and tab list
//! patterns). Only the current member is in the tab order. The others
//! stay focusable, so an arrow key can move focus to them.

use gpui::{App, ElementId, FocusHandle, Modifiers, Window};

/// The keys that move between the members of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrows {
    /// Left and Up go back, Right and Down go forward: a radio group.
    Any,
    /// Up goes back and Down goes forward: a vertical list.
    Vertical,
}

/// The member a key moves to from `current` in a group of `len`, or `None`
/// if the key is not one of the group's. Arrows wrap around at the ends,
/// Home and End jump to them, and a key with a modifier held is left for
/// the window's own shortcuts.
pub(crate) fn target(
    key: &str,
    modifiers: &Modifiers,
    current: usize,
    len: usize,
    arrows: Arrows,
) -> Option<usize> {
    if len == 0 || modifiers.modified() {
        return None;
    }
    let horizontal = arrows == Arrows::Any;
    match key {
        "home" => Some(0),
        "end" => Some(len - 1),
        "down" => Some((current + 1) % len),
        "up" => Some((current + len - 1) % len),
        "right" if horizontal => Some((current + 1) % len),
        "left" if horizontal => Some((current + len - 1) % len),
        _ => None,
    }
}

/// The focus handles of the `count` members of the group `id`, kept
/// between frames. A member's handle is attached to its element, which
/// marks it a tab stop only while it is the current one.
pub(crate) fn handles(
    id: impl Into<ElementId>,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) -> Vec<FocusHandle> {
    let state = window.use_keyed_state(id, cx, |_, _| Vec::<FocusHandle>::new());
    state.update(cx, |handles, cx| {
        while handles.len() < count {
            handles.push(cx.focus_handle());
        }
        handles[..count].to_vec()
    })
}

#[cfg(test)]
#[path = "roving_tests.rs"]
mod tests;
