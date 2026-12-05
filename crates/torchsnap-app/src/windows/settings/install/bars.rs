// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parts of the Gadgets page that take installs in and apply them:
//! the drop zone with its file picker, and the restart bar.

use std::path::PathBuf;

use gpui::{
    App, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Styled, Text, div, px,
};
use torchsnap_core::gadget_install::InstallOrigin;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::drop_zone::DropZone;
use torchsnap_ui::layout::banner::{Banner, BannerKind};
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::models::install::InstallModel;

/// The restart bar's sentence for `count` gadgets with a change that
/// waits for a restart.
pub fn restart_text(count: usize) -> String {
    match count {
        1 => "1 change applies after a restart".to_owned(),
        count => format!("{count} changes apply after a restart"),
    }
}

/// The bar that offers the restart, while any change waits for one.
pub fn restart_bar(installs: &Entity<InstallModel>, cx: &App) -> Option<impl IntoElement> {
    let model = installs.read(cx);
    let count = model.pending().len();
    if count == 0 {
        return None;
    }
    let banner = if model.is_restarting() {
        Banner::new("restart-bar", BannerKind::Info, "Restarting Torchsnap...")
    } else {
        let installs = installs.clone();
        Banner::new("restart-bar", BannerKind::Info, restart_text(count))
            .action("Restart now", move |_, cx| {
                installs.update(cx, |model, cx| model.restart(cx))
            })
    };
    Some(
        div()
            .id("restart-bar-slot")
            .debug_selector(|| "restart-bar".into())
            .child(banner),
    )
}

/// The area that takes `.torchsnap` files dropped from Finder, with a
/// button for the file picker.
pub fn drop_area(installs: &Entity<InstallModel>, cx: &App) -> impl IntoElement {
    let palette = theme::palette(cx);
    let on_drop = {
        let installs = installs.clone();
        move |paths: &[PathBuf], _: &mut gpui::Window, cx: &mut App| {
            let paths = paths.to_vec();
            installs.update(cx, |model, cx| {
                model.submit_picked(paths, InstallOrigin::SettingsDrop, cx);
            });
        }
    };
    let picker = {
        let installs = installs.clone();
        div()
            .id("install-pick-slot")
            .debug_selector(|| "install-pick".into())
            .child(
                Button::new("install-pick", "Choose file...")
                    .variant(ButtonVariant::Outline)
                    .small()
                    .on_click(move |_, cx| pick_files(&installs, cx)),
            )
    };
    let zone = DropZone::new("install-drop", "Install a gadget from a file")
        .on_drop(on_drop)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_secondary)
                        .child(drop_text()),
                )
                .child(picker),
        );
    div()
        .id("install-drop-slot")
        .debug_selector(|| "install-drop-zone".into())
        .child(zone)
}

/// The line beside the file picker, as a text node.
fn drop_text() -> Text {
    a11y_text::text(
        &ElementId::from("install-drop"),
        "text",
        "Drop a .torchsnap file here, or",
    )
}

/// Asks for files with the system's open panel. The panel cannot filter
/// by extension, so the model checks the choice afterwards, as it does
/// a drop.
fn pick_files(installs: &Entity<InstallModel>, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some("Install".into()),
    });
    let installs = installs.downgrade();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        torchsnap_ui::released::ignore_released(installs.update(cx, |model, cx| {
            model.submit_picked(paths, InstallOrigin::SettingsPicker, cx);
        }));
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drop_line_is_a_text_node_below_the_drop_zone() {
        use gpui::{Element, accesskit::Node};

        let line = drop_text();
        assert_eq!(line.text().as_ref(), "Drop a .torchsnap file here, or");
        assert_eq!(
            Element::a11y_role(&line),
            Some(torchsnap_ui::a11y::Role::Label)
        );
        let mut node = Node::new(torchsnap_ui::a11y::Role::Label);
        Element::write_a11y_info(&line, &mut node);
        assert_eq!(node.value(), Some("Drop a .torchsnap file here, or"));
        assert_eq!(
            line.id(),
            Some(&ElementId::from((ElementId::from("install-drop"), "text")))
        );
    }

    #[test]
    fn the_restart_text_counts_the_changes() {
        assert_eq!(restart_text(1), "1 change applies after a restart");
        assert_eq!(restart_text(3), "3 changes apply after a restart");
    }
}
