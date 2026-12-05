// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `virtual_grid`: cells of one aspect in as many columns as fit, drawn
//! where they are in view (`collection`). A grid has no sections.

use std::rc::Rc;

use gpui::{AnyElement, App, Window};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::VirtualGridProps;

use super::collection::{Collection, Shape};
use super::{Context, TreeOwner};

pub(super) fn render<A: Clone + 'static>(
    props: &VirtualGridProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    Collection {
        shape: Shape::Grid {
            min_cell_width: props.min_cell_width,
            aspect: props.aspect,
        },
        // A grid has no sections, so nothing takes header room.
        header_height: 0.0,
        total: props.total.unwrap_or(props.cells.len() as u32),
        offset: props.offset,
        items: props.cells.built(),
        sections: &[],
        placeholder: &props.placeholder,
        scroll_x: false,
        snap: true,
    }
    .render(context, owner, window, cx)
}
