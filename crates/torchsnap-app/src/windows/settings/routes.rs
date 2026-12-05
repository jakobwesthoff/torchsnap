// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The routing table: which element a [`Destination`] shows.
//!
//! Every arm is a placeholder until the package that owns the page
//! replaces it: General (S3), Gadgets (S5), Appearance, Frecency and
//! Website Metadata (S4), a gadget's page (S7, over S2's renderer).
//! A replacement is a call to the page's `render` in its module under
//! `pages/` in place of the `placeholder` call.

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::theme;

use super::{Destination, Settings, pages};

/// The page `destination` shows.
pub fn page(
    destination: &Destination,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    match destination {
        Destination::General => pages::general::render(window, cx),
        Destination::Gadgets => pages::gadgets::render(window, cx),
        Destination::Appearance => placeholder("Appearance", cx),
        Destination::Frecency => placeholder("Frecency", cx),
        Destination::WebsiteMetadata => placeholder("Website Metadata", cx),
        Destination::Gadget(id) => placeholder(&gadget_title(id, cx), cx),
    }
}

/// What a gadget's page is called: the gadget's name.
fn gadget_title(id: &str, cx: &mut Context<Settings>) -> String {
    super::gadgets_model(cx)
        .read(cx)
        .gadgets()
        .iter()
        .find(|gadget| gadget.id == id)
        .map_or_else(|| id.to_owned(), |gadget| gadget.name.clone())
}

/// A page that names itself and says it is not built yet.
fn placeholder(title: &str, cx: &mut Context<Settings>) -> AnyElement {
    let palette = theme::palette(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_primary)
                .child(title.to_owned()),
        )
        .child(Section::new("placeholder").child(
            Row::new("placeholder-row", "This page is not available yet").into_any_element(),
        ))
        .into_any_element()
}
