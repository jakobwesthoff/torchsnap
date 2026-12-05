// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `overlay`: its child centred over the view on the scrim.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::OverlayProps;

use super::{Context, TreeOwner, only_child};
use crate::theme::Theme;

// TODO: focus kept inside and Escape running `dismiss`, with the tab stops
// of step 1.6; the dialog frame is a shared component.
pub(super) fn render<A: Clone + 'static>(
    props: &OverlayProps<A, Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let scrim = Theme::of(cx).colors.modal_scrim;
    let child = only_child(&props.child, context, owner, window, cx);
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(scrim)
        .child(child)
        .into_any_element()
}
