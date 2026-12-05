// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MaintenanceModel`: the statistics and the clear actions of the
//! Frecency and Website Metadata pages, over core's frecency store and
//! website metadata service.
//!
//! The model keeps no state of its own. The stores change under it, so
//! every call asks again, and a page that wants current numbers calls
//! again. It owns the wording of the numbers: the formatters at the end
//! of this file.

#![expect(
    clippy::disallowed_types,
    reason = "a model over core handles that need no fake (ADR 0086)"
)]

use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global, Task};
use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::wasm::manifest::GadgetId;

use crate::bridge::call::BlockingPool;
use crate::ports::PortError;

/// One formatted row of a statistics block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub label: String,
    pub value: String,
}

fn line(label: impl Into<String>, value: impl Into<String>) -> Line {
    Line {
        label: label.into(),
        value: value.into(),
    }
}

/// What the frecency store holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FrecencyUsage {
    total_events: u64,
    unique_items: u64,
    /// Events per gadget id, most events first; equal counts by id.
    by_gadget: Vec<(GadgetId, u64)>,
    /// Unix milliseconds of the oldest event. `None` for an empty store.
    oldest_event_ms: Option<i64>,
}

/// What the website metadata cache holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MetadataUsage {
    domains: u64,
    favicon_bytes: u64,
}

/// Every call reads or deletes database rows or files, so each runs on
/// the pool.
pub struct MaintenanceModel {
    frecency: Arc<FrecencyStore>,
    metadata: Arc<WebsiteMetadataService>,
    pool: BlockingPool,
    /// Unix milliseconds now, for the age of the oldest event.
    clock: fn() -> i64,
}

impl MaintenanceModel {
    pub fn new(frecency: Arc<FrecencyStore>, metadata: Arc<WebsiteMetadataService>) -> Self {
        Self::with_pool(frecency, metadata, BlockingPool::Core, unix_ms_now)
    }

    /// A model whose calls run on `pool` and whose ages count from
    /// `clock`; tests pass the test executor and a fixed time.
    pub fn with_pool(
        frecency: Arc<FrecencyStore>,
        metadata: Arc<WebsiteMetadataService>,
        pool: BlockingPool,
        clock: fn() -> i64,
    ) -> Self {
        Self {
            frecency,
            metadata,
            pool,
            clock,
        }
    }

    pub fn frecency_stats(&self, cx: &App) -> Task<Result<Vec<Line>, PortError>> {
        let store = self.frecency.clone();
        let now = (self.clock)();
        self.pool
            .run_port(cx, "Could not read the frecency statistics", move || {
                let stats = store.stats().map_err(|error| {
                    PortError::caused_by("Could not read the frecency statistics", error)
                })?;
                let mut by_gadget: Vec<(GadgetId, u64)> =
                    stats.events_by_gadget.into_iter().collect();
                by_gadget.sort_by(|(a_id, a), (b_id, b)| b.cmp(a).then_with(|| a_id.cmp(b_id)));
                Ok(frecency_lines(
                    &FrecencyUsage {
                        total_events: stats.total_events,
                        unique_items: stats.unique_items,
                        by_gadget,
                        oldest_event_ms: stats.oldest_event,
                    },
                    now,
                ))
            })
    }

    pub fn clear_frecency(&self, cx: &App) -> Task<Result<(), PortError>> {
        let store = self.frecency.clone();
        self.pool
            .run_port(cx, "Could not clear the frecency history", move || {
                store.clear_all().map_err(|error| {
                    PortError::caused_by("Could not clear the frecency history", error)
                })
            })
    }

    pub fn website_metadata_stats(&self, cx: &App) -> Task<Result<Vec<Line>, PortError>> {
        let service = self.metadata.clone();
        self.pool.run_port(
            cx,
            "Could not read the website metadata statistics",
            move || {
                let stats = service.stats();
                Ok(metadata_lines(&MetadataUsage {
                    domains: u64::try_from(stats.entry_count).unwrap_or(0),
                    favicon_bytes: stats.favicon_bytes,
                }))
            },
        )
    }

    pub fn clear_website_metadata(&self, cx: &App) -> Task<Result<(), PortError>> {
        let service = self.metadata.clone();
        self.pool.run_port(
            cx,
            "Could not clear the website metadata cache",
            move || {
                service.clear_cache().map_err(|error| {
                    PortError::caused_by("Could not clear the website metadata cache", error)
                })
            },
        )
    }
}

// =========================================================
// The process-wide handle
// =========================================================

struct Maintenance(Entity<MaintenanceModel>);

impl Global for Maintenance {}

/// Builds the model over the two stores (start step 13).
pub fn init(frecency: Arc<FrecencyStore>, metadata: Arc<WebsiteMetadataService>, cx: &mut App) {
    let model = cx.new(|_| MaintenanceModel::new(frecency, metadata));
    install(model, cx);
}

/// Makes `model` the process-wide one.
pub fn install(model: Entity<MaintenanceModel>, cx: &mut App) {
    cx.set_global(Maintenance(model));
}

/// The maintenance model. Panics before start step 13, when no settings
/// page can exist yet.
pub fn model(cx: &App) -> Entity<MaintenanceModel> {
    cx.global::<Maintenance>().0.clone()
}

// =========================================================
// Wording
// =========================================================

fn frecency_lines(usage: &FrecencyUsage, now_ms: i64) -> Vec<Line> {
    let mut lines = vec![
        line("Total events", usage.total_events.to_string()),
        line("Unique items", usage.unique_items.to_string()),
    ];
    lines.extend(
        usage
            .by_gadget
            .iter()
            .map(|(gadget, events)| line(gadget.to_string(), events.to_string())),
    );
    if let Some(oldest) = usage.oldest_event_ms {
        lines.push(line("Oldest event", format_age(now_ms, oldest)));
    }
    lines
}

fn metadata_lines(usage: &MetadataUsage) -> Vec<Line> {
    vec![
        line("Cached domains", usage.domains.to_string()),
        line("Favicon storage", format_bytes(usage.favicon_bytes)),
    ]
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// How long ago `then_ms` was at `now_ms`: today, whole days up to 29,
/// then whole months of 30 days. A time in the future counts as today.
pub fn format_age(now_ms: i64, then_ms: i64) -> String {
    let days = (now_ms - then_ms).max(0) / DAY_MS;
    match days {
        0 => "today".to_owned(),
        1 => "1 day ago".to_owned(),
        2..=29 => format!("{days} days ago"),
        _ => match days / 30 {
            1 => "1 month ago".to_owned(),
            months => format!("{months} months ago"),
        },
    }
}

/// A byte count in the largest binary unit it reaches, one decimal
/// from kilobytes up.
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    let scaled = |unit: u64, name: &str| format!("{:.1} {name}", bytes as f64 / unit as f64);
    match bytes {
        0..KB => format!("{bytes} B"),
        KB..MB => scaled(KB, "KB"),
        MB..GB => scaled(MB, "MB"),
        _ => scaled(GB, "GB"),
    }
}

fn unix_ms_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

#[cfg(test)]
#[path = "maintenance_tests.rs"]
mod tests;
