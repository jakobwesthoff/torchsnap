// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MaintenanceModel`: the statistics and the clear actions of the
//! Frecency and Website Metadata pages, over `MaintenancePort`.
//!
//! The model keeps no state of its own. The stores change under it, so
//! every call asks again, and a page that wants current numbers calls
//! again. It owns the wording of the numbers: the formatters at the end
//! of this file.

use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global, Task};

use crate::bridge::call::BlockingPool;
use crate::ports::PortError;
use crate::ports::maintenance::{FrecencyUsage, MaintenancePort, MetadataUsage};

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

pub struct MaintenanceModel {
    port: Arc<dyn MaintenancePort>,
    pool: BlockingPool,
    /// Unix milliseconds now, for the age of the oldest event.
    clock: fn() -> i64,
}

impl MaintenanceModel {
    pub fn new(port: Arc<dyn MaintenancePort>) -> Self {
        Self::with_pool(port, BlockingPool::Core, unix_ms_now)
    }

    /// A model whose calls run on `pool` and whose ages count from
    /// `clock`; tests pass the test executor and a fixed time.
    pub fn with_pool(
        port: Arc<dyn MaintenancePort>,
        pool: BlockingPool,
        clock: fn() -> i64,
    ) -> Self {
        Self { port, pool, clock }
    }

    pub fn frecency_stats(&self, cx: &App) -> Task<Result<Vec<Line>, PortError>> {
        let port = self.port.clone();
        let now = (self.clock)();
        self.call(cx, "Could not read the frecency statistics", move || {
            port.frecency_usage()
                .map(|usage| frecency_lines(&usage, now))
        })
    }

    pub fn clear_frecency(&self, cx: &App) -> Task<Result<(), PortError>> {
        let port = self.port.clone();
        self.call(cx, "Could not clear the frecency history", move || {
            port.clear_frecency()
        })
    }

    pub fn website_metadata_stats(&self, cx: &App) -> Task<Result<Vec<Line>, PortError>> {
        let port = self.port.clone();
        self.call(
            cx,
            "Could not read the website metadata statistics",
            move || port.metadata_usage().map(|usage| metadata_lines(&usage)),
        )
    }

    pub fn clear_website_metadata(&self, cx: &App) -> Task<Result<(), PortError>> {
        let port = self.port.clone();
        self.call(
            cx,
            "Could not clear the website metadata cache",
            move || port.clear_metadata(),
        )
    }

    /// Runs `work` on the pool. A job that did not finish (a panic, core
    /// shutting down) becomes an error with `failure` as its sentence.
    fn call<T: Send + 'static>(
        &self,
        cx: &App,
        failure: &'static str,
        work: impl FnOnce() -> Result<T, PortError> + Send + 'static,
    ) -> Task<Result<T, PortError>> {
        let job = self.pool.run(cx, work);
        cx.background_executor().spawn(async move {
            match job.await {
                Ok(result) => result,
                Err(error) => Err(PortError::caused_by(failure, error)),
            }
        })
    }
}

// =========================================================
// The process-wide handle
// =========================================================

struct Maintenance(Entity<MaintenanceModel>);

impl Global for Maintenance {}

/// Builds the model over `port` (start step 13).
pub fn init(port: Arc<dyn MaintenancePort>, cx: &mut App) {
    let model = cx.new(|_| MaintenanceModel::new(port));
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
            .map(|(gadget, events)| line(gadget.clone(), events.to_string())),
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
