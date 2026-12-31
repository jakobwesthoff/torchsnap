// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `stats` item: the tree its source shows, loaded when the page
//! opens, after an action and on Refresh.

use super::{PageView, Pos, StatsTree, note_under, selected_as};
use crate::ports::PortError;
use gpui::{AnyElement, App, Context, IntoElement, Task, WeakEntity};
use std::sync::Arc;
use torchsnap_base::settings::page::Item;
use torchsnap_ui::controls::Button;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;
use torchsnap_ui_kit::components::ButtonKind;

/// A label and its value, as the facts of a stats tree show them: what a
/// test scripts and reads back.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatLine {
    pub label: String,
    pub value: String,
}

/// The stats tree that shows pairs of a label and its value as facts in
/// rows, as a host page builds it.
pub fn stats_tree<Label: AsRef<str>, Text: AsRef<str>>(
    pairs: impl IntoIterator<Item = (Label, Text)>,
) -> StatsTree {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    use torchsnap_ui_kit::text::Line;
    let facts_of = pairs
        .into_iter()
        .map(|(label, value)| Fact {
            label: Line::sanitized(label.as_ref()),
            value: FactValue::Text(Line::sanitized(value.as_ref())),
        })
        .collect();
    facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(facts_of)
    })
}

#[derive(Default)]
pub(super) struct StatsBlock {
    /// The tree of the last good load.
    tree: Option<Arc<StatsTree>>,
    error: Option<String>,
    loading: bool,
    task: Option<Task<()>>,
}

impl PageView {
    pub(super) fn load_stats(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let Some(Item::Stats { source, .. }) = self.item(pos) else {
            return;
        };
        let loading = self.source.stats(&source.clone(), cx);
        let block = self.stats.entry(pos).or_default();
        block.loading = true;
        // A load that is still running is replaced and so dropped: the
        // newest answer is the one that shows.
        block.task = Some(cx.spawn(async move |this, cx| {
            let result = loading.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.stats_loaded(pos, result, cx)),
            );
        }));
        cx.notify();
    }

    pub(super) fn stats_loaded(
        &mut self,
        pos: Pos,
        result: Result<StatsTree, PortError>,
        cx: &mut Context<Self>,
    ) {
        let block = self.stats.entry(pos).or_default();
        block.loading = false;
        block.task = None;
        match result {
            Ok(tree) => {
                block.tree = Some(Arc::new(tree));
                block.error = None;
            }
            // The tree of the last good load stays above the failure.
            Err(error) => block.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(super) fn stats_positions(&self) -> Vec<Pos> {
        let mut positions = Vec::new();
        for (s, section) in self.page.sections.iter().enumerate() {
            for (i, item) in section.items.iter().enumerate() {
                if matches!(item, Item::Stats { .. }) {
                    positions.push((s, i));
                }
            }
        }
        positions
    }

    /// Loads every stats block that never had a load or whose last one
    /// failed, as with a gadget that had not started yet. A disabled gadget
    /// cannot answer, so its blocks wait until it is on. Runs when the page's
    /// source changes.
    pub(super) fn load_missing_stats(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            return;
        }
        for pos in self.stats_positions() {
            // A block exists from its first load on.
            if self
                .stats
                .get(&pos)
                .is_none_or(|block| !block.loading && block.error.is_some())
            {
                self.load_stats(pos, cx);
            }
        }
    }

    pub(super) fn reload_stats(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            return;
        }
        for pos in self.stats_positions() {
            self.load_stats(pos, cx);
        }
    }

    pub(super) fn stats_elements(
        &self,
        pos: Pos,
        label: Option<&str>,
        refresh: bool,
        enabled: bool,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let default = StatsBlock::default();
        let block = self.stats.get(&pos).unwrap_or(&default);
        let mut elements = Vec::new();

        if label.is_some() || refresh {
            let mut header = Row::new(
                self.element_id(pos, "stats"),
                label.unwrap_or("Statistics").to_owned(),
            );
            if refresh {
                let button = Button::new(self.element_id(pos, "refresh"), "Refresh")
                    .kind(ButtonKind::Outline)
                    .small()
                    .disabled(block.loading || !enabled)
                    .on_click(move |_, cx| {
                        torchsnap_ui::released::ignore_released(
                            weak.update(cx, |this, cx| this.load_stats(pos, cx)),
                        );
                    });
                header =
                    header.control(selected_as(format!("refresh-{}-{}", pos.0, pos.1), button));
            }
            elements.push(header.into_any_element());
        }
        if let Some(tree) = &block.tree {
            let root = format!("stats:{}:{}", pos.0, pos.1);
            elements.push(
                selected_as(
                    format!("stats-{}-{}", pos.0, pos.1),
                    torchsnap_ui::primitive::TreeElement::inert(root, Arc::clone(tree)),
                )
                .into_any_element(),
            );
        }
        if let Some(error) = &block.error {
            elements.push(note_under(
                format!("stats-error-{}-{}", pos.0, pos.1),
                self.element_id(pos, "stats-error"),
                error.clone(),
                theme::palette(cx).danger_text,
            ));
        }
        elements
    }
}

#[cfg(test)]
impl PageView {
    pub(crate) fn stat_tree(&self, pos: Pos) -> Option<Arc<StatsTree>> {
        self.stats.get(&pos)?.tree.clone()
    }

    /// The facts the stats block at `pos` shows: its texts in tree order,
    /// a label and then its value.
    pub(crate) fn stat_rows(&self, pos: Pos) -> Vec<StatLine> {
        let Some(tree) = self.stat_tree(pos) else {
            return Vec::new();
        };
        let mut texts = Vec::new();
        tree.walk(&mut |node| {
            if let torchsnap_ui_kit::Primitive::Text(text) = node {
                texts.push(text.text.as_str().to_owned());
            }
        });
        let (labels, values) = texts.split_at(texts.len() / 2);
        labels
            .iter()
            .zip(values)
            .map(|(label, value)| StatLine {
                label: label.clone(),
                value: value.clone(),
            })
            .collect()
    }

    pub(crate) fn stats_error(&self, pos: Pos) -> Option<String> {
        self.stats.get(&pos)?.error.clone()
    }

    pub(crate) fn is_loading(&self, pos: Pos) -> bool {
        self.stats.get(&pos).is_some_and(|block| block.loading)
    }
}
