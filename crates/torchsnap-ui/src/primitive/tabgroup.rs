// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `tabgroup`: its actionables as one tab stop. The group draws as its
//! child, whose element tracks the group's focus handle, and the handle
//! goes to the frame report so the owner can move the focus to the group.
//! A group whose actionables are all disabled is no stop of the kit's walk
//! and takes no handle.
//!
//! When the owner's reveal generation of the group changes, its selected
//! member scrolls itself into the nearest scroll area (`actionable`). The
//! group starts at the generation it is first drawn with, so a view that
//! opens leaves its scroll areas at their start.
//!
//! The group's focus handle and the generation its member last scrolled
//! into view on live under its key path, so unkeyed nodes moving around
//! the group keep them.

use std::rc::Rc;

use gpui::{AnyElement, App, Window};
use torchsnap_ui_kit::primitives::TabgroupProps;
use torchsnap_ui_kit::{Primitive, path};

use super::{Context, Reveal, TreeOwner, draw};

pub(super) fn render<A: Clone + 'static>(
    props: &TabgroupProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut inner = context.child(path::key_of(&props.child), 0);
    inner.in_tabgroup = true;
    inner.corners = context.corners;
    inner.stop_focus = torchsnap_ui_kit::stops::tabgroup_is_stop(props)
        .then(|| context.stop_handle(context.state("focus"), window, cx))
        .flatten();
    let generation = owner.reveal(&context.path);
    inner.reveal = Some(Reveal {
        generation,
        shown: window.use_keyed_state(context.state("revealed"), cx, move |_, _| generation),
    });
    draw(&props.child, &inner, owner, window, cx)
}
