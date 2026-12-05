// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of disclosures, drop zones and tooltips.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, px};

use super::{Story, content_sized, sample_text};
use torchsnap_ui::controls::disclosure::Disclosure;
use torchsnap_ui::controls::drop_zone::DropZone;
use torchsnap_ui::overlay::tooltip::Tooltip;
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("Disclosure", "closed", disclosure_closed).sized(360.0, 80.0),
    Story::new("Disclosure", "open", disclosure_open).sized(360.0, 140.0),
    Story::new("Drop zone", "default", drop_zone).sized(360.0, 140.0),
    Story::new("Drop zone", "disabled", drop_zone_disabled).sized(360.0, 140.0),
    Story::new("Tooltip", "short", tooltip_short),
    Story::new("Tooltip", "wrapping", tooltip_wrapping).sized(360.0, 120.0),
];

fn disclosure_closed(_: &mut Window, cx: &mut App) -> AnyElement {
    Disclosure::new("story-disclosure-closed", "Details")
        .child(sample_text("Hidden until opened.", cx))
        .into_any_element()
}

fn disclosure_open(_: &mut Window, cx: &mut App) -> AnyElement {
    Disclosure::new("story-disclosure-open", "Details")
        .default_open(true)
        .child(sample_text("Shown from the first frame.", cx).pl(px(24.)))
        .into_any_element()
}

fn drop_zone(_: &mut Window, cx: &mut App) -> AnyElement {
    DropZone::new("story-drop-zone", "Drop a gadget here")
        .child(sample_text("Drop a gadget here", cx))
        .into_any_element()
}

fn drop_zone_disabled(_: &mut Window, cx: &mut App) -> AnyElement {
    DropZone::new("story-drop-zone-disabled", "Drop a gadget here")
        .disabled(true)
        .child(sample_text("Drop a gadget here", cx))
        .into_any_element()
}

/// The tooltip view drawn directly, since a hover tooltip appears only
/// while the pointer rests on its target.
fn tooltip_short(window: &mut Window, cx: &mut App) -> AnyElement {
    content_sized(Tooltip::text("Copy to clipboard")(window, cx))
}

fn tooltip_wrapping(window: &mut Window, cx: &mut App) -> AnyElement {
    Tooltip::text(
        "Starts Torchsnap when you log in, so the launcher is ready the first time you press the hotkey",
    )(window, cx)
    .into_any_element()
}
