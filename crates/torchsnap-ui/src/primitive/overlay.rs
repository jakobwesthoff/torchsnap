// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `overlay`: its child in the frame of a modal dialog, centred over
//! the view on the scrim, as the host's own modal draws them.
//!
//! The overlay takes the keyboard focus in its first frame and gives it
//! back to the element that had it once the tree no longer shows the
//! overlay. While it has focus it sits in the modal key context, so Escape
//! is [`Cancel`] and runs its `dismiss` command. An overlay without one
//! still takes Escape, so the window behind does not close under it. Tab
//! and the arrows go on to the owner, which walks the overlay's stops only
//! (`stops::tab_stops`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Window, deferred, div,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::OverlayProps;

use super::{Context, TreeOwner, only_child};
use crate::a11y::{Accessible, Role};
use crate::actions::Cancel;
use crate::overlay::focus_return;
use crate::overlay::modal::{self, MODAL_CONTEXT};

pub(super) fn render<A: Clone + 'static>(
    props: &OverlayProps<A, Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let focus = window
        .use_keyed_state(context.part("focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    // Read before focus moves in below, so the slot holds the opener.
    focus_return::remember_opener(context.part("focus-return"), window, cx);
    let opened = window.use_keyed_state(context.part("opened"), cx, |_, _| false);
    let first_frame = !opened.update(cx, |opened, _| std::mem::replace(opened, true));
    if first_frame {
        // Deferred until the frame is drawn, when the handle is in the
        // window's focus tree.
        let focus = focus.clone();
        window.defer(cx, move |window, cx| focus.focus(window, cx));
    }

    let child = only_child(&props.child, context, owner, window, cx);
    let dismiss = props.dismiss.clone();
    let (owner, path) = (owner.clone(), context.path.clone());
    let dialog = Accessible::labelled(Role::Dialog, props.label.to_string())
        .modal()
        .apply(
            modal::frame(div(), cx)
                .id(context.part("dialog"))
                .track_focus(&focus)
                .key_context(MODAL_CONTEXT)
                .on_action(move |_: &Cancel, window, cx| {
                    if let Some(command) = &dismiss {
                        owner.dismiss(&path, command, window, cx);
                    }
                })
                .child(child),
        );

    deferred(modal::scrim(div().id(context.id()), cx).child(dialog)).into_any_element()
}
