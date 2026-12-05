// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `actionable`: its child as one entry that the owner selects and
//! that runs its primary command on a click. Its state goes down to the
//! looks below it through the context.

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Window, div,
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
    let group: SharedString = format!("actionable:{}", context.path).into();
    let inner = Context {
        group: Some(group.clone()),
        state,
        spin: None,
        ..context.clone()
    };
    let child = only_child(&props.child, &inner, owner, window, cx);
    let selector = props.key.clone();
    let mut element = div()
        .group(group)
        .debug_selector(move || selector)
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
