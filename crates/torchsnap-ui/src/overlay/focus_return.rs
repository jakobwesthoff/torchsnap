// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where focus goes back to when a modal layer closes: the element that had
//! it before the layer opened.
//!
//! The opener lives in keyed window state under a return key. GPUI drops
//! that state once no frame draws the key any more, and dropping it gives
//! focus back. Layers that follow each other without a frame in between
//! and use the same key keep the first opener, as the second one finds the
//! slot already filled.

use gpui::{App, ElementId, FocusHandle, Window};

struct FocusReturn {
    opener: Option<FocusHandle>,
}

impl FocusReturn {
    /// Refocuses the opener, but only if focus sits on it or on an
    /// ancestor of it. That is where `keep_focus` leaves focus when the
    /// layer's focused element disappears. Focus anywhere else was put
    /// there by whoever closed the layer and stays.
    fn restore(&mut self, window: &mut Window, cx: &mut App) {
        let Some(opener) = self.opener.take() else {
            return;
        };
        let on_the_way = window
            .focused(cx)
            .is_some_and(|focused| focused.contains(&opener, window));
        if on_the_way {
            opener.focus(window, cx);
        }
    }
}

/// Remembers the element that has focus now as the place focus returns to
/// once no frame draws `key`. A layer calls it in every frame it is drawn,
/// and in its first frame before it moves focus in, so the slot holds the
/// opener.
pub(crate) fn remember_opener(key: ElementId, window: &mut Window, cx: &mut App) {
    window.use_keyed_state((key, "focus-return"), cx, |window, cx| {
        cx.on_release_in(window, |slot: &mut FocusReturn, window, cx| {
            slot.restore(window, cx);
        })
        .detach();
        FocusReturn {
            opener: window.focused(cx),
        }
    });
}
