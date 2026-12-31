// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The place of the settings page where the history's statistics stand: its
//! entries by format and the storage they take. While the database is cleaned
//! up it says so, and after a "Clear history" that failed it says why.

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, Layout, Sizing, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, TextSize};
use torchsnap_gadget_sdk::ui::{Block, Dimensions, Size, Space};

use crate::ClipboardGadget;
use crate::describe::format_label;
use crate::history::{self, Statistics};

/// What the view shows may have changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed;

enum Shown {
    /// `rows` is the number of rows of statistics the line stands in place
    /// of. Their height stays, so the settings page does not move under the
    /// pointer while a control on it is in use.
    CleaningUp {
        rows: usize,
    },
    Failed(String),
    Statistics(Statistics),
}

pub struct StatisticsView {
    shown: Shown,
}

impl View for StatisticsView {
    const NAME: &'static str = "statistics";
    type Context = ClipboardGadget;
    type Msg = Changed;

    fn open(gadget: &ClipboardGadget, _: OpenRequest) -> Result<(Self, Cmd<Changed>), String> {
        let shown = shown(gadget);
        Ok((StatisticsView { shown }, Cmd::none()))
    }

    fn update(&mut self, gadget: &ClipboardGadget, event: Event<Changed>) -> Cmd<Changed> {
        if let Event::Msg(Changed) = event {
            let replaced = match &self.shown {
                Shown::Statistics(statistics) => facts(statistics).len(),
                Shown::CleaningUp { rows } => *rows,
                Shown::Failed(_) => 0,
            };
            self.shown = shown(gadget);
            if let Shown::CleaningUp { rows } = &mut self.shown {
                *rows = replaced;
            }
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<Changed> {
        match &self.shown {
            Shown::CleaningUp { rows } => ui::Primitive::from(DivProps {
                layout: Layout {
                    axis: Axis::Horizontal,
                    align: Align::Center,
                    gap: Space::Points(8.0),
                    ..Layout::default()
                },
                sizing: Sizing {
                    min: Dimensions {
                        width: Size::Auto,
                        height: match rows {
                            0 => Size::Auto,
                            rows => Size::Points(*rows as f32 * ui::FACT_ROW_HEIGHT),
                        },
                    },
                    ..Sizing::default()
                },
                children: vec![ui::spinner(), line("Cleaning up the database")],
                ..DivProps::default()
            }),
            Shown::Failed(why) => line(why),
            Shown::Statistics(statistics) => ui::facts(ui::Facts {
                size: ui::STATS_TEXT_SIZE,
                ..ui::Facts::new(facts(statistics))
            }),
        }
    }
}

fn shown(gadget: &ClipboardGadget) -> Shown {
    if gadget.cleaning {
        return Shown::CleaningUp { rows: 0 };
    }
    if let Some(why) = &gadget.clear_failed {
        return Shown::Failed(why.clone());
    }
    match history::statistics(&sql_storage::connection()) {
        Ok(statistics) => Shown::Statistics(statistics),
        Err(error) => Shown::Failed(format!("Reading the statistics failed: {error}")),
    }
}

fn line(text: &str) -> ui::Primitive<Changed> {
    ui::Primitive::from(TextProps {
        text: Block::sanitized(text),
        size: TextSize::Sm,
        color: Color::TextSecondary,
        ..TextProps::default()
    })
}

/// The rows of the statistics: the total, the formats from the most to the
/// least used, then the storage.
fn facts(statistics: &Statistics) -> Vec<ui::Fact> {
    let fact = |label: &str, value: String| ui::Fact {
        label: label.into(),
        value: ui::FactValue::Text(value.into()),
    };

    let mut formats: Vec<_> = statistics.entries_by_format.iter().collect();
    // Formats of equal count go by their names in the database, so their
    // order does not change from one read to the next.
    formats.sort_by_key(|&(&format, &count)| (Reverse(count), history::format_name(format)));

    let mut facts = vec![fact("Total entries", statistics.total_entries.to_string())];
    facts.extend(
        formats
            .into_iter()
            .map(|(&format, count)| fact(count_label(format), count.to_string())),
    );
    facts.push(fact("Storage used", byte_size(statistics.total_size_bytes)));
    facts
}

/// The label of the number of entries of a format.
fn count_label(format: ClipFormat) -> &'static str {
    match format {
        ClipFormat::Image => "Images",
        other => format_label(other),
    }
}

/// A size in the largest unit that keeps it at one or more.
fn byte_size(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

#[cfg(test)]
#[path = "statistics_tests.rs"]
mod tests;
