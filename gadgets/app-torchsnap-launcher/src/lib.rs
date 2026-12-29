// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The installed applications as entries of the launcher.
//!
//! The gadget lists the applications at its start and publishes them as its
//! catalog, which the host matches. A search asks for a new list once the
//! last one is old, so nothing is read while nobody uses the launcher. The
//! settings page asks at once.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::launchables::{Launchable, LaunchableKind};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::time::Instant;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, Layout, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, TextSize};
use torchsnap_gadget_sdk::ui::{Block, Space};

/// The settings page's action that asks for the applications again.
const RESCAN_ACTION: &str = "rescan";

/// How old a list gets before a search asks for a new one.
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);

/// How long searches ask for no list after one failed.
const RETRY_INTERVAL: Duration = Duration::from_secs(30);

struct AppLauncher {
    /// What the last list that succeeded held.
    applications: Vec<Launchable>,
    /// A list runs. A second one would replace its task and drop its answer.
    listing: bool,
    /// When a search may ask for the list again.
    next_list: Instant,
}

define_gadget!(AppLauncher, views: [FoundView]);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Msg {
    Listed(Result<Vec<Launchable>, String>),
    /// The user ran the entry of the application with this id.
    Open(String),
    /// The user asked to see the file at this path.
    Reveal(String),
}

impl AppLauncher {
    fn list(&mut self) -> Cmd<Msg> {
        self.listing = true;
        self.next_list = Instant::now() + REFRESH_INTERVAL;
        notify::<FoundView>(&Changed);
        Cmd::task("list", async {
            Msg::Listed(
                launchables::list(LaunchableKind::Application)
                    .await
                    .map_err(|error| error.to_string()),
            )
        })
    }
}

impl Gadget for AppLauncher {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let mut gadget = Self {
            applications: Vec::new(),
            listing: false,
            next_list: Instant::now(),
        };
        let list = gadget.list();
        Ok((gadget, list))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Listed(result)) => {
                self.listing = false;
                let done = match result {
                    Ok(applications) => {
                        self.applications = applications;
                        Cmd::clear_problem()
                    }
                    Err(why) => {
                        self.next_list = Instant::now() + RETRY_INTERVAL;
                        Cmd::report_problem(format!("Listing the applications failed: {why}"))
                    }
                };
                notify::<FoundView>(&Changed);
                done
            }
            GadgetEvent::Msg(Msg::Open(id)) => {
                match launchables::open(LaunchableKind::Application, &id) {
                    Ok(()) => Cmd::dismiss(),
                    Err(why) => Cmd::show_message(format!("Opening the application failed: {why}")),
                }
            }
            GadgetEvent::Msg(Msg::Reveal(path)) => match opener::reveal_path(&path) {
                Ok(()) => Cmd::dismiss(),
                Err(why) => Cmd::show_message(format!("Revealing the application failed: {why}")),
            },
            GadgetEvent::SettingsAction(action) if action == RESCAN_ACTION && !self.listing => {
                self.list()
            }
            _ => Cmd::none(),
        }
    }

    /// The rows come from the catalog, so a search gets none from here. It
    /// only tells the gadget that the launcher is in use.
    fn query(&mut self, _request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let list = if self.listing || Instant::now() < self.next_list {
            Cmd::none()
        } else {
            self.list()
        };
        (QueryResponse::nothing(), list)
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        self.applications
            .iter()
            .map(|application| {
                let item = ui::item(application.id.clone(), application.name.clone())
                    .icon(Icon::Launchable(application.icon.clone()))
                    .keywords(application.keywords.iter().map(String::as_str))
                    .primary("Open", Msg::Open(application.id.clone()));
                match &application.path {
                    Some(path) => item
                        .subtitle(path.clone())
                        .secondary("Reveal in Finder", Msg::Reveal(path.clone())),
                    None => item,
                }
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
    /// How many applications the last list held, `None` while one runs.
    found: Option<usize>,
}

impl FoundView {
    fn of(gadget: &AppLauncher) -> Self {
        Self {
            found: (!gadget.listing).then_some(gadget.applications.len()),
        }
    }
}

impl View for FoundView {
    const NAME: &'static str = "found";

    type Context = AppLauncher;
    type Msg = Changed;

    fn open(gadget: &AppLauncher, _: OpenRequest) -> Result<(Self, Cmd<Changed>), String> {
        Ok((Self::of(gadget), Cmd::none()))
    }

    fn update(&mut self, gadget: &AppLauncher, event: Event<Changed>) -> Cmd<Changed> {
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
            Some(1) => vec![text("1 application")],
            Some(count) => vec![text(&format!("{count} applications"))],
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
