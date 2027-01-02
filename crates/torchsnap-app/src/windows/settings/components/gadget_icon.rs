// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's icon, for the sidebar and the Gadgets page.

use gpui::{App, Entity};
use torchsnap_gadget_manifest::{GadgetIcon, GadgetId};
use torchsnap_ui::icon::Icon;
use torchsnap_ui::theme::IconStep;

use crate::models::gadgets::GadgetsModel;

/// Which picture a gadget's icon names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Picture<'a> {
    /// A Heroicon by its bare name, such as `puzzle-piece`.
    Hero(&'a str),
    /// A character drawn as text, from an `emoji:` icon.
    Emoji(&'a str),
    /// An image file in the gadget's archive, read through the gadgets
    /// model.
    Image,
    /// No picture the app can draw.
    Fallback,
}

fn picture(icon: &GadgetIcon) -> Picture<'_> {
    match icon {
        GadgetIcon::Hero(name) => Picture::Hero(name),
        GadgetIcon::Emoji(emoji) if emoji.is_empty() => Picture::Fallback,
        GadgetIcon::Emoji(emoji) => Picture::Emoji(emoji),
        GadgetIcon::Asset(_) | GadgetIcon::Data(_) => Picture::Image,
    }
}

/// The icon of gadget `id`, as large as the icon step `size`. An image file shows
/// once the gadgets model has decoded it for this screen's `scale`;
/// until then, and for a file the app refuses, the fallback icon shows.
pub fn gadget_icon(
    gadgets: &Entity<GadgetsModel>,
    id: &GadgetId,
    icon: &GadgetIcon,
    size: IconStep,
    scale: f32,
    cx: &mut App,
) -> Icon {
    let drawn = match picture(icon) {
        Picture::Hero(name) => Icon::hero(name),
        Picture::Emoji(emoji) => Icon::emoji(emoji.to_owned()),
        Picture::Image => {
            let side = f32::from(torchsnap_ui::theme::metrics(cx).icon_step(size));
            let pixel_size = (side * scale).round() as u32;
            match gadgets.update(cx, |gadgets, cx| gadgets.icon_image(id, pixel_size, cx)) {
                Some(image) => Icon::image(image),
                None => Icon::fallback(),
            }
        }
        Picture::Fallback => Icon::fallback(),
    };
    drawn.size(size)
}

#[cfg(test)]
#[path = "gadget_icon_tests.rs"]
mod tests;
