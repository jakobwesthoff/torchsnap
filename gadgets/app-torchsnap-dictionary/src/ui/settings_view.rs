// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The status of the dictionary on its settings page.
//!
//! The page shows what the gadget holds: nothing, an import under way
//! with its progress, the installed data with its facts, or the reason the
//! last import failed with a button to try again. The page draws a view
//! of the gadget in a row of its own, which the import's task tells to
//! look again after each step.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, JobStatus};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::tokens::{Color, IconSize, Step, TextSize, Weight};

use crate::import::status::{Activity, Installed, Status, read_status, size_label, store_bytes};
use crate::ui::parts::{flex_row, icon, stack, text};
use crate::{Dictionary, Msg};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StatusMsg {
    /// The import moved on, or ended: read the status again.
    StatusChanged,
    /// Start the import again from where the last one took its text.
    Retry,
}

pub struct StatusView {
    status: Status,
    store_bytes: u64,
}

impl View for StatusView {
    const NAME: &'static str = "status";
    const TITLE: Option<&'static str> = Some("Dictionary status");

    type Context = Dictionary;
    type Msg = StatusMsg;

    fn open(_: &Dictionary, _: OpenRequest) -> Result<(Self, Cmd<StatusMsg>), String> {
        let mut view = StatusView {
            status: Status::default(),
            store_bytes: 0,
        };
        view.read();
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &Dictionary, event: Event<StatusMsg>) -> Cmd<StatusMsg> {
        match event {
            Event::Msg(StatusMsg::StatusChanged) => {
                self.read();
                Cmd::none()
            }
            Event::Msg(StatusMsg::Retry) => Self::to_gadget(Msg::Retry),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<StatusMsg> {
        let mut parts = Vec::new();
        if self.status.activity != Activity::Idle {
            parts.extend(running(&self.status.activity));
        } else if let Some(installed) = &self.status.installed {
            parts.extend(installed_facts(installed, self.store_bytes));
        } else {
            parts.push(text(
                "No dictionary installed",
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ));
        }
        if self.status.activity == Activity::Idle
            && let Some(reason) = &self.status.failure
        {
            parts.extend(failure(reason));
        }
        ui::Primitive::from(stack(10.0, parts))
    }
}

impl StatusView {
    fn read(&mut self) {
        let db = sql_storage::connection();
        match read_status(&db) {
            Ok(status) => self.status = status,
            Err(error) => {
                warn!(reason = error.to_string(); "Could not read the dictionary status: {error}");
                self.status = Status::default();
            }
        }
        self.store_bytes = store_bytes(&db).unwrap_or(0);
    }
}

/// A download shows a bar that slides, an import the card of its job.
fn running(activity: &Activity) -> Vec<ui::Primitive<StatusMsg>> {
    let (title, bar) = match activity {
        Activity::Downloading => ("Downloading the word list…", ui::progress(None, None)),
        Activity::Importing(job) => ("Importing the dictionary…", card(job)),
        Activity::Idle => return Vec::new(),
    };
    vec![
        flex_row(
            8.0,
            vec![
                ui::spinner(),
                text(title, TextSize::Base, Weight::Semibold, Color::Text),
            ],
        ),
        bar,
    ]
}

/// The progress card of the import job. The card has a Retry button for a
/// failed job, which this view shows in its own way.
fn card(job: &JobStatus) -> ui::Primitive<StatusMsg> {
    jobs::progress_card(job, StatusMsg::Retry)
}

fn installed_facts(installed: &Installed, store: u64) -> Vec<ui::Primitive<StatusMsg>> {
    let fact = |label: &str, value: ui::FactValue| ui::Fact {
        label: label.into(),
        value,
    };
    let mut facts = vec![
        fact(
            "Entries",
            ui::FactValue::Text(crate::import::status::thousands(installed.entries).into()),
        ),
        fact(
            "Headwords",
            ui::FactValue::Text(crate::import::status::thousands(installed.headwords).into()),
        ),
        fact(
            "Imported",
            ui::FactValue::Time {
                unix_seconds: installed.imported_at,
            },
        ),
    ];
    if store > 0 {
        facts.push(fact(
            "Store size",
            ui::FactValue::Text(size_label(store).into()),
        ));
    }
    vec![
        flex_row(
            8.0,
            vec![
                icon("check-circle", IconSize::Md, Color::Success(Step::of(9))),
                text(
                    &format!("Ding {}", installed.version_label()),
                    TextSize::Base,
                    Weight::Semibold,
                    Color::Text,
                ),
            ],
        ),
        ui::facts(ui::Facts {
            layout: ui::FactsLayout::Cells,
            size: ui::STATS_TEXT_SIZE,
            ..ui::Facts::new(facts)
        }),
    ]
}

fn failure(reason: &str) -> Vec<ui::Primitive<StatusMsg>> {
    vec![
        text(
            &format!("The last import failed: {reason}"),
            TextSize::Sm,
            Weight::Regular,
            Color::Danger(Step::of(11)),
        ),
        // In a row, the button keeps the width of its label.
        flex_row(
            0.0,
            vec![ui::button(ui::Button::new(
                "retry",
                "Retry",
                Actions::new().primary("Retry", StatusMsg::Retry),
            ))],
        ),
    ]
}

#[cfg(test)]
#[path = "settings_view_tests.rs"]
mod tests;
