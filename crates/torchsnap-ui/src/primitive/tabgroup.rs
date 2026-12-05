// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `tabgroup`: its actionables as one tab stop. The tab stops are
//! collected from the tree while it is drawn (step 1.6 of the plan); the
//! group draws as its child.

use std::rc::Rc;

use gpui::{AnyElement, App, Window};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::TabgroupProps;

use super::{Context, TreeOwner, only_child};

pub(super) fn render<A: Clone + 'static>(
    props: &TabgroupProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    only_child(&props.child, context, owner, window, cx)
}
