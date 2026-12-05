// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Roving focus for a group of controls that is one tab stop and moves
//! inside with the arrow keys (the WAI-ARIA radio group and tab list
//! patterns). Only the current member is in the tab order. The others
//! stay focusable, so an arrow key can move focus to them.

use gpui::{App, ElementId, FocusHandle, Modifiers, Window};

/// The member a key moves to from `current` in a group of `len`, or `None`
/// if the key is not one of the group's. The four arrows wrap around at the ends,
/// Home and End jump to them, and a key with a modifier held is left for
/// the window's own shortcuts.
pub(crate) fn target(
    key: &str,
    modifiers: &Modifiers,
    current: usize,
    len: usize,
) -> Option<usize> {
    if len == 0 || modifiers.modified() {
        return None;
    }
    match key {
        "home" => Some(0),
        "end" => Some(len - 1),
        "down" => Some((current + 1) % len),
        "up" => Some((current + len - 1) % len),
        "right" => Some((current + 1) % len),
        "left" => Some((current + len - 1) % len),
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
mod tests {
    use super::*;

    fn go(key: &str, current: usize, len: usize) -> Option<usize> {
        target(key, &Modifiers::default(), current, len)
    }

    #[test]
    fn arrows_step_and_wrap() {
        assert_eq!(go("right", 0, 3), Some(1));
        assert_eq!(go("right", 2, 3), Some(0));
        assert_eq!(go("left", 0, 3), Some(2));
        assert_eq!(go("down", 1, 3), Some(2));
        assert_eq!(go("up", 0, 3), Some(2));
    }

    #[test]
    fn home_and_end_jump_to_the_ends() {
        assert_eq!(go("home", 2, 4), Some(0));
        assert_eq!(go("end", 0, 4), Some(3));
    }

    #[test]
    fn other_keys_modifiers_and_empty_groups_give_nothing() {
        assert_eq!(go("a", 0, 3), None);
        assert_eq!(go("tab", 0, 3), None);
        assert_eq!(go("right", 0, 0), None);
        let command = Modifiers::command();
        assert_eq!(target("right", &command, 0, 3), None);
        let shift = Modifiers::shift();
        assert_eq!(target("home", &shift, 1, 3), None);
    }

    #[test]
    fn a_single_member_stays_put() {
        assert_eq!(go("right", 0, 1), Some(0));
        assert_eq!(go("up", 0, 1), Some(0));
    }
}
