// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `markdown`: the owner's parsed document drawn by the markdown view,
//! whose links the owner opens. Each link is a tab stop, except in a leaf
//! and in a tree drawn without stops, where it is clicked only. The focus
//! handle of every link goes to the frame report, which reads the focus
//! from them.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Window, div};
use torchsnap_ui_kit::primitives::MarkdownProps;

use super::{Context, TreeOwner};

pub(super) fn render<A: Clone + 'static>(
    props: &MarkdownProps,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    let Some(document) = owner.document(&context.path, &props.source) else {
        return div().into_any_element();
    };
    let opener = owner.clone();
    let path = context.path.clone();
    let view = crate::markdown::view::MarkdownView::new(
        context.id(),
        document,
        move |index, url, window, cx| {
            opener.open_link(&path, index, url, window, cx);
            // The click opened the link; an actionable around the text
            // would run on it too.
            cx.stop_propagation();
        },
    )
    .link_stops(context.takes_stops());
    let view = match context.report.clone() {
        Some(report) => {
            let path = context.path.clone();
            view.on_link_handles(move |first_link, handles| {
                for (offset, handle) in handles.iter().enumerate() {
                    report.link_drawn(path.clone(), first_link + offset, handle.clone());
                }
            })
        }
        None => view,
    };
    view.into_any_element()
}
