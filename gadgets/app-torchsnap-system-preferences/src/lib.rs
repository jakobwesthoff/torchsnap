// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pages of the system settings as entries of the launcher.
//!
//! The gadget lists the pages once at its start and again when the user asks
//! on its settings page, and publishes them as its catalog.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::launchables::{Launchable, LaunchableKind};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, Layout, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, TextSize};
use torchsnap_gadget_sdk::ui::{Block, Space};

/// The settings page's action that asks for the pages again.
const RESCAN_ACTION: &str = "rescan";

/// Words every page is found by, besides its own keywords.
const FIXED_KEYWORDS: [&str; 3] = ["settings", "preferences", "system"];

struct SystemSettings {
    /// What the last list that succeeded held.
    panes: Vec<Launchable>,
    /// A list runs. A second one would replace its task and drop its answer.
    listing: bool,
}

define_gadget!(SystemSettings, views: [FoundView]);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Msg {
    Listed(Result<Vec<Launchable>, String>),
    /// The user ran the entry of the page with this id.
    Open(String),
}

impl SystemSettings {
    fn list(&mut self) -> Cmd<Msg> {
        self.listing = true;
        notify::<FoundView>(&Changed);
        Cmd::task("list", async {
            Msg::Listed(
                launchables::list(LaunchableKind::SettingsPane)
                    .await
                    .map_err(|error| error.to_string()),
            )
        })
    }
}

impl Gadget for SystemSettings {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let mut gadget = Self {
            panes: Vec::new(),
            listing: false,
        };
        let list = gadget.list();
        Ok((gadget, list))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Listed(result)) => {
                self.listing = false;
                let done = match result {
                    Ok(panes) => {
                        self.panes = panes;
                        Cmd::clear_problem()
                    }
                    Err(why) => {
                        Cmd::report_problem(format!("Listing the settings pages failed: {why}"))
                    }
                };
                notify::<FoundView>(&Changed);
                done
            }
            GadgetEvent::Msg(Msg::Open(id)) => {
                match launchables::open(LaunchableKind::SettingsPane, &id) {
                    Ok(()) => Cmd::dismiss(),
                    Err(why) => {
                        Cmd::show_message(format!("Opening the settings page failed: {why}"))
                    }
                }
            }
            GadgetEvent::SettingsAction(action) if action == RESCAN_ACTION && !self.listing => {
                self.list()
            }
            _ => Cmd::none(),
        }
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        self.panes
            .iter()
            .map(|pane| {
                ui::item(pane.id.clone(), pane.name.clone())
                    .subtitle("Settings")
                    .icon(Icon::Launchable(pane.icon.clone()))
                    .keywords(
                        pane.keywords
                            .iter()
                            .map(String::as_str)
                            .chain(FIXED_KEYWORDS),
                    )
                    .primary("Open", Msg::Open(pane.id.clone()))
            })
            .collect()
    }
}

// =========================================================
// The line below the button
// =========================================================

/// A list started or ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Changed;

struct FoundView {
    /// How many pages the last list held, `None` while one runs.
    found: Option<usize>,
}

impl FoundView {
    fn of(gadget: &SystemSettings) -> Self {
        Self {
            found: (!gadget.listing).then_some(gadget.panes.len()),
        }
    }
}

impl View for FoundView {
    const NAME: &'static str = "found";

    type Context = SystemSettings;
    type Msg = Changed;

    fn open(gadget: &SystemSettings, _: OpenRequest) -> Result<(Self, Cmd<Changed>), String> {
        Ok((Self::of(gadget), Cmd::none()))
    }

    fn update(&mut self, gadget: &SystemSettings, event: Event<Changed>) -> Cmd<Changed> {
        if let Event::Msg(Changed) = event {
            *self = Self::of(gadget);
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<Changed> {
        let text = |content: &str| {
            ui::Primitive::from(TextProps {
                text: Block::sanitized(content),
                size: TextSize::Sm,
                color: Color::TextSecondary,
                ..TextProps::default()
            })
        };
        let parts = match self.found {
            None => vec![ui::spinner(), text("Scanning…")],
            Some(1) => vec![text("1 settings page")],
            Some(count) => vec![text(&format!("{count} settings pages"))],
        };
        ui::Primitive::from(DivProps {
            layout: Layout {
                axis: Axis::Horizontal,
                align: Align::Center,
                gap: Space::Points(8.0),
                ..Layout::default()
            },
            children: parts,
            ..DivProps::default()
        })
    }
}

#[cfg(test)]
mod tests;
