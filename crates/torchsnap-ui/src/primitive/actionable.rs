// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `actionable`: its child as one entry that the owner selects and
//! that runs its primary command on a click. Its state goes down to the
//! looks below it through the context, and its bounds go to the frame
//! report for the neighbour search. Outside a tabgroup and the rows and
//! cells of a list or grid, whose stops hold it, it is a tab stop of its
//! own unless it is disabled. Its child is a leaf, which holds no stop.
//! The pointer moving over it goes to the owner. The selected member of a
//! tabgroup scrolls itself into the nearest scroll area on a new reveal
//! generation of the group.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, InteractiveElement, IntoElement, ParentElement, Pixels, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, div, point, px,
};
use torchsnap_ui_kit::primitives::ActionableProps;
use torchsnap_ui_kit::{Primitive, Slot};

use super::{Context, TreeOwner, only_child};

pub(super) fn render<A: Clone + 'static>(
    props: &ActionableProps<A, Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut state = owner.actionable_state(&context.path);
    state.disabled |= props.disabled;
    state.selected |= context.selected_item;
    let group: SharedString = format!("actionable:{}", context.path).into();
    let inner = Context {
        group: Some(group.clone()),
        state,
        spin: None,
        selected_item: false,
        fills_cell: false,
        stop_focus: None,
        leaf: true,
        ..context.clone()
    };
    let child = only_child(&props.child, &inner, owner, window, cx);
    let selector = props.key.clone();
    let mut element = div();
    if context.fills_cell {
        element = element.size_full();
    }
    // The neighbour search and the reveal go by what the actionable
    // shows, its one child: the element around it is a block that
    // stretches across its parent, wider than a narrow child.
    let report = context.report.clone();
    let reveal = context
        .reveal
        .clone()
        .filter(|reveal| state.selected && *reveal.shown.read(cx) != reveal.generation)
        .zip(context.scroller.clone());
    if report.is_some() || reveal.is_some() {
        let path = context.path.clone();
        element = element.on_children_prepainted(move |bounds, window, cx| {
            let Some(bounds) = bounds.first() else {
                return;
            };
            if let Some(report) = &report {
                report.laid_out(path.clone(), *bounds);
            }
            // The area's offset of this frame is set, so the new one
            // takes effect in the next frame.
            if let Some((reveal, scroller)) = &reveal {
                reveal
                    .shown
                    .update(cx, |shown, _| *shown = reveal.generation);
                if scroll_into_view(scroller, *bounds) {
                    window.request_animation_frame();
                }
            }
        });
    }
    // The element is the tab stop: of the tabgroup it is the child of, or,
    // outside every tabgroup and collection, of its own. The kit's walk
    // makes a disabled actionable no stop of its own.
    let focus = match (&context.stop_focus, context.in_tabgroup) {
        (Some(focus), _) => Some(focus.clone()),
        (None, false) if !props.disabled => context.stop_handle(window, cx),
        (None, _) => None,
    };
    if let Some(focus) = &focus {
        element = element.track_focus(focus);
    }
    let pointed = owner.clone();
    let pointed_path = context.path.clone();
    let mut element = element
        .group(group)
        .debug_selector(move || selector)
        .on_mouse_move(move |event, window, cx| {
            pointed.pointed(&pointed_path, event.position, window, cx);
        })
        .id(context.id())
        .child(child);
    if let (false, Some(primary)) = (state.disabled, props.actions.primary.clone()) {
        let owner = owner.clone();
        let path = context.path.clone();
        element = element
            .on_click(move |_, window, cx| owner.run(&path, Slot::Primary, &primary, window, cx));
    }
    element.into_any_element()
}

/// Scrolls the area of `handle` so `bounds`, in window coordinates as this
/// frame laid them out, lie in its viewport, by the least distance on each
/// axis: a box larger than the viewport comes in at its start. Returns
/// whether the offset changed.
fn scroll_into_view(handle: &ScrollHandle, bounds: Bounds<Pixels>) -> bool {
    let viewport = handle.bounds();
    let (offset, max) = (handle.offset(), handle.max_offset());
    // The content stands `offset` from its place, an offset that grows
    // negative as the area scrolls towards the end.
    let along =
        |offset: Pixels, start: Pixels, end: Pixels, from: Pixels, to: Pixels, max: Pixels| {
            let shift = if start < from {
                from - start
            } else if end > to {
                -(end - to).min(start - from)
            } else {
                px(0.0)
            };
            (offset + shift).clamp(-max, px(0.0))
        };
    let to = point(
        along(
            offset.x,
            bounds.left(),
            bounds.right(),
            viewport.left(),
            viewport.right(),
            max.x,
        ),
        along(
            offset.y,
            bounds.top(),
            bounds.bottom(),
            viewport.top(),
            viewport.bottom(),
            max.y,
        ),
    );
    if to == offset {
        return false;
    }
    handle.set_offset(to);
    true
}
