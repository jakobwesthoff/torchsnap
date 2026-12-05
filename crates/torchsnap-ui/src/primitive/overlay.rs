// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `overlay`: its child in the frame of a modal dialog, centred on a
//! scrim, as the host's own modal draws them. The scrim covers the area
//! the owner names with [`TreeOwner::modal_area`], such as the whole card
//! around the view, and else the node the overlay sits in. It paints over
//! the rest of the window, wherever the overlay is in the tree.
//!
//! The overlay takes the keyboard focus in its first frame and gives it
//! back to the element that had it once the tree no longer shows the
//! overlay. While it has focus it sits in the modal key context, so Escape
//! is [`Cancel`] and runs its `dismiss` command. An overlay without one
//! still takes Escape, so the window behind does not close under it. The
//! overlay binds no other key: Tab and the arrows go on to the owner, whose
//! keyboard reaches only the overlay's stops while it shows
//! (`keyboard::Keyboard::stops`). GPUI's Tab walks every focus handle of
//! the window, so the stops behind the scrim take none while the overlay
//! shows (`Context::behind_overlay`). The owner takes Escape with the
//! focus outside the dialog.

use std::rc::Rc;

use gpui::{
    AnchoredPositionMode, AnyElement, App, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, anchored, deferred, div,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::OverlayProps;

use super::{Context, OVERLAY_DIALOG_SELECTOR, OVERLAY_SCRIM_SELECTOR, TreeOwner, only_child};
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

    // The dialog stands over the view, outside any scroll area the overlay
    // sits in, so nothing in it scrolls one. Its stops are the ones Tab
    // reaches while it shows, each its own, as the kit's walk gathers them,
    // even in a tabgroup, which the host refuses an overlay in.
    let inner = Context {
        scroller: None,
        behind_overlay: false,
        in_tabgroup: false,
        stop_focus: None,
        ..context.in_element(false)
    };
    let child = only_child(&props.child, &inner, owner, window, cx);
    let modal_area = owner.modal_area();
    let dismiss = props.dismiss.clone();
    let (owner, path) = (owner.clone(), context.path.clone());
    let dialog = Accessible::labelled(Role::Dialog, props.label.to_string())
        .modal()
        .apply(
            modal::frame(div(), cx)
                .id(context.part("dialog"))
                .debug_selector(|| OVERLAY_DIALOG_SELECTOR.into())
                .track_focus(&focus)
                .key_context(MODAL_CONTEXT)
                .on_action(move |_: &Cancel, window, cx| {
                    if let Some(command) = &dismiss {
                        owner.dismiss(&path, command, window, cx);
                    }
                })
                .child(child),
        );

    let scrim = modal::scrim(div().id(context.id()), cx)
        .debug_selector(|| OVERLAY_SCRIM_SELECTOR.into())
        .child(dialog);
    // An absolute element is placed against its parent, so only `anchored`
    // takes the scrim out of the node the overlay sits in and onto the area
    // its owner names.
    let layer = match modal_area {
        Some(area) => anchored()
            .position_mode(AnchoredPositionMode::Window)
            .position(area.bounds.origin)
            .child(
                scrim
                    .w(area.bounds.size.width)
                    .h(area.bounds.size.height)
                    .rounded(area.corner_radius),
            )
            .into_any_element(),
        None => scrim.absolute().inset_0().into_any_element(),
    };
    deferred(layer).into_any_element()
}
