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
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::tokens::{Color, IconSize, Step, TextSize, Weight};

use crate::parts::{centred_text, flex_row, icon, stack, text};
use crate::status::{Installed, Progress, Status, read_status, size_label, store_bytes};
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
        if let Some(progress) = &self.status.progress {
            parts.extend(importing(progress));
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
        if self.status.progress.is_none()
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
                warn!("the dictionary status could not be read: {error}");
                self.status = Status::default();
            }
        }
        self.store_bytes = store_bytes(&db).unwrap_or(0);
    }
}

fn importing(progress: &Progress) -> Vec<ui::Primitive<StatusMsg>> {
    let mut parts = vec![flex_row(
        8.0,
        vec![
            ui::spinner(),
            text(
                "Importing the dictionary…",
                TextSize::Base,
                Weight::Semibold,
                Color::Text,
            ),
        ],
    )];
    parts.push(ui::progress(None, progress.fraction()));
    if let Some(line) = progress.line() {
        parts.push(centred_text(&line, TextSize::Sm, Color::TextSecondary));
    }
    parts
}

fn installed_facts(installed: &Installed, store: u64) -> Vec<ui::Primitive<StatusMsg>> {
    let fact = |label: &str, value: ui::FactValue| ui::Fact {
        label: label.into(),
        value,
    };
    let mut facts = vec![
        fact(
            "Entries",
            ui::FactValue::Text(crate::status::thousands(installed.entries).into()),
        ),
        fact(
            "Headwords",
            ui::FactValue::Text(crate::status::thousands(installed.headwords).into()),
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
