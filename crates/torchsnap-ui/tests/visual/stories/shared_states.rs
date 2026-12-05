// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories that drive the states of the shared traits over every control
//! that has them: `Disableable`, `Sizable` and `Selectable`. Each line
//! shows a control without the state next to the same control with it, so
//! a control that ignores the state draws two equal halves in the
//! reference. `Row` and `DropZone` have no disabled look, so only their
//! accessibility tests can catch them. The sample texts are demo content.

use gpui::{AnyElement, App, Div, IntoElement, ParentElement, Styled, Window, div, px};

use super::{Story, sample_text};
use torchsnap_ui::controls::drop_zone::DropZone;
use torchsnap_ui::controls::{
    Button, Checkbox, ConfirmButton, CopyButton, FilterPill, SegmentOption, SegmentedControl,
    Select, SelectOption, Slider, Switch,
};
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::sidebar::SidebarItem;
use torchsnap_ui::list::list_row::ListRow;
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("Shared states", "disabled", disabled).sized(560.0, 500.0),
    Story::new("Shared states", "small", small).sized(560.0, 120.0),
    Story::new("Shared states", "selected", selected).sized(560.0, 160.0),
];

/// The control without the state and with it, side by side.
fn pair(without: impl IntoElement, with: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(cell(without))
        .child(cell(with))
}

/// A fixed-width cell that lets the control keep its own width.
fn cell(control: impl IntoElement) -> Div {
    div().flex().w(px(250.)).child(control)
}

fn column() -> Div {
    div().flex().flex_col().gap(px(10.))
}

fn options() -> Vec<SegmentOption> {
    vec![
        SegmentOption::new("list", "List"),
        SegmentOption::new("tree", "Tree"),
    ]
}

fn levels() -> Vec<SelectOption> {
    vec![
        SelectOption::new("warn", "Warnings"),
        SelectOption::new("error", "Errors"),
    ]
}

fn disabled(_: &mut Window, cx: &mut App) -> AnyElement {
    let zone = |id: &'static str, cx: &App| {
        DropZone::new(id, "Drop a gadget here").child(sample_text("Drop a gadget here", cx))
    };
    column()
        .child(pair(
            Button::new("shared-button", "Install"),
            Button::new("shared-button-off", "Install").disabled(true),
        ))
        .child(pair(
            ConfirmButton::new("shared-confirm", "Clear history", "Clear", "Cancel"),
            ConfirmButton::new("shared-confirm-off", "Clear history", "Clear", "Cancel")
                .disabled(true),
        ))
        .child(pair(
            CopyButton::new("shared-copy", "ssh-ed25519 AAAA", "Copy", "Copied"),
            CopyButton::new("shared-copy-off", "ssh-ed25519 AAAA", "Copy", "Copied").disabled(true),
        ))
        .child(pair(
            Checkbox::new("shared-checkbox", true, "Warnings"),
            Checkbox::new("shared-checkbox-off", true, "Warnings").disabled(true),
        ))
        .child(pair(
            Switch::new("shared-switch", true, "Launch at login"),
            Switch::new("shared-switch-off", true, "Launch at login").disabled(true),
        ))
        .child(pair(
            FilterPill::new("shared-pill", "Errors", true),
            FilterPill::new("shared-pill-off", "Errors", true).disabled(true),
        ))
        .child(pair(
            SegmentedControl::new("shared-segmented", "View", options(), "tree"),
            SegmentedControl::new("shared-segmented-off", "View", options(), "tree").disabled(true),
        ))
        .child(pair(
            Select::new("shared-select", "Level", levels(), Some("warn".into())),
            Select::new("shared-select-off", "Level", levels(), Some("warn".into())).disabled(true),
        ))
        .child(pair(
            Slider::new("shared-slider", 60.0, 0.0, 100.0, "Volume"),
            Slider::new("shared-slider-off", 60.0, 0.0, 100.0, "Volume").disabled(true),
        ))
        .child(pair(
            Row::new("shared-row", "Launch at login").control(Switch::new(
                "shared-row-switch",
                true,
                "Launch at login",
            )),
            Row::new("shared-row-off", "Launch at login")
                .control(
                    Switch::new("shared-row-switch-off", true, "Launch at login").disabled(true),
                )
                .disabled(true),
        ))
        .child(pair(
            zone("shared-zone", cx),
            zone("shared-zone-off", cx).disabled(true),
        ))
        .into_any_element()
}

fn small(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(pair(
            Button::new("shared-button-regular", "Retry"),
            Button::new("shared-button-small", "Retry").small(),
        ))
        .child(pair(
            ConfirmButton::new("shared-confirm-regular", "Clear history", "Clear", "Cancel"),
            ConfirmButton::new("shared-confirm-small", "Clear history", "Clear", "Cancel").small(),
        ))
        .child(pair(
            CopyButton::new("shared-copy-regular", "ssh-ed25519 AAAA", "Copy", "Copied").regular(),
            CopyButton::new("shared-copy-small", "ssh-ed25519 AAAA", "Copy", "Copied").small(),
        ))
        .into_any_element()
}

fn selected(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(pair(
            SidebarItem::new("shared-item", "General"),
            SidebarItem::new("shared-item-on", "General").selected(true),
        ))
        .child(pair(
            ListRow::new("shared-list-row", "Calendar").subtitle("Plans the week"),
            ListRow::new("shared-list-row-on", "Calendar")
                .subtitle("Plans the week")
                .selected(true),
        ))
        .into_any_element()
}
