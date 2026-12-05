// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `markdown`: the source parsed and drawn by the markdown view, whose
//! links the owner opens.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, IntoElement, Window};
use torchsnap_ui_kit::primitives::MarkdownProps;

use super::{Context, TreeOwner};

pub(super) fn render<A: Clone + 'static>(
    props: &MarkdownProps,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    let document = Arc::new(torchsnap_markdown::parse(&props.source));
    let owner = owner.clone();
    let path = context.path.clone();
    crate::markdown::view::MarkdownView::new(
        context.id(),
        document,
        move |index, url, window, cx| owner.open_link(&path, index, url, window, cx),
    )
    .into_any_element()
}
