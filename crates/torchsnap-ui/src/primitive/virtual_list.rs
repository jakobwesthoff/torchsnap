// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `virtual_list`: rows of one height and section headers of another,
//! drawn where they are in view (`collection`).

use std::rc::Rc;

use gpui::{AnyElement, App, Window};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::VirtualListProps;

use super::collection::{Collection, Shape};
use super::{Context, TreeOwner};

pub(super) fn render<A: Clone + 'static>(
    props: &VirtualListProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    Collection {
        shape: Shape::List {
            row_height: props.row_height,
        },
        header_height: props.section_height.unwrap_or(props.row_height),
        total: props.total.unwrap_or(props.rows.len() as u32),
        offset: props.offset,
        items: props.rows.built(),
        sections: &props.sections,
        placeholder: &props.placeholder,
        scroll_x: props.scroll_x,
        snap: !props.reading,
    }
    .render(context, owner, window, cx)
}
