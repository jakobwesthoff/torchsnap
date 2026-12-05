// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `actionable`: its child as one entry that the owner selects and
//! that runs its primary command on a click. Its state goes down to the
//! looks below it through the context, and its bounds go to the frame
//! report for the neighbour search. Outside a tabgroup and the rows and
//! cells of a list or grid, whose stops hold it, it is a tab stop of its
//! own unless it is disabled. Its child is a leaf, which holds no stop.
//! The pointer moving over it goes to the owner.

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div,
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
    // The neighbour search goes by what the actionable shows, its one
    // child: the element around it is a block that stretches across its
    // parent, wider than a narrow child.
    if let Some(report) = context.report.clone() {
        let path = context.path.clone();
        element = element.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                report.laid_out(path.clone(), *bounds);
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
