// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sidebar: General and Gadgets, the Customization group, and one item
//! per gadget.

use gpui::{Context, Entity, Window};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::icon::Icon;
use torchsnap_ui::layout::sidebar::{Sidebar, SidebarGroup, SidebarItem};
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme::IconStep;

use super::{Destination, Settings};
use crate::models::gadgets::GadgetsModel;
use crate::ports::gadgets::GadgetDescription;
use crate::shared::gadget_icon::gadget_icon;

/// The element id of the sidebar.
pub const SIDEBAR_ID: &str = "settings-nav";

/// The sidebar's destinations in order, which is also the order Tab walks
/// them.
pub fn order(gadgets: &[GadgetDescription]) -> Vec<Destination> {
    let fixed = Destination::FIXED.into_iter();
    let gadget_pages = gadgets
        .iter()
        .map(|gadget| Destination::Gadget(gadget.id.clone()));
    fixed.chain(gadget_pages).collect()
}

/// The sidebar with `selected` marked. Selecting an item runs
/// [`Settings::select`].
pub fn sidebar(
    selected: &Destination,
    gadgets: &[GadgetDescription],
    gadgets_model: &Entity<GadgetsModel>,
    scale: f32,
    cx: &mut Context<Settings>,
) -> Sidebar {
    let assets = HeroIconAssets::new();
    let item = |destination: Destination, label: String, icon: Icon, cx: &mut Context<Settings>| {
        let target = destination.clone();
        let settings = cx.entity().downgrade();
        SidebarItem::new(format!("settings-nav-{}", destination.id()), label)
            .icon(icon)
            .selected(destination == *selected)
            .on_click(move |_: &mut Window, cx| {
                torchsnap_ui::released::ignore_released(
                    settings.update(cx, |settings, cx| settings.select(target.clone(), cx)),
                );
            })
    };
    let fixed = |destination: Destination, cx: &mut Context<Settings>| {
        let label = destination.fixed_label().unwrap_or_default().to_owned();
        let icon = Icon::hero(&assets, destination.fixed_icon().unwrap_or_default());
        item(destination, label, icon, cx)
    };

    let mut sidebar = Sidebar::new(SIDEBAR_ID)
        .under_traffic_lights(true)
        .group(
            SidebarGroup::new()
                .item(fixed(Destination::General, cx))
                .item(fixed(Destination::Gadgets, cx)),
        )
        .group(
            SidebarGroup::new()
                .title("Customization")
                .item(fixed(Destination::Appearance, cx))
                .item(fixed(Destination::Frecency, cx))
                .item(fixed(Destination::WebsiteMetadata, cx)),
        )
        .group(SidebarGroup::new().item(fixed(Destination::Developer, cx)));
    if !gadgets.is_empty() {
        let mut group = SidebarGroup::new().title("Gadgets");
        for gadget in gadgets {
            let icon = gadget_icon(
                &assets,
                gadgets_model,
                &gadget.id,
                &gadget.icon,
                IconStep::Sm,
                scale,
                cx,
            );
            group = group.item(item(
                Destination::Gadget(gadget.id.clone()),
                gadget.name.clone(),
                icon,
                cx,
            ));
        }
        sidebar = sidebar.group(group);
    }
    sidebar
}
