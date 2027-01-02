// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ConsolePort` over core's `Collector`, the logger's `RecordSink`, and
//! the `console` step of the start, which builds the collector (ADR 37).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use gpui::{App, Global};
use jiff::civil::DateTime;
use torchsnap_base::console::{Batch, Collector, Level, Stack, Value};
use torchsnap_base::settings::SettingsStore;
use torchsnap_base::settings::keys::{self, SettingKey as _};
use torchsnap_base::settings::notifier::SettingsNotifier;

use crate::logging::log::RecordSink;
use crate::ports::console::{ConsolePort, CrashNote};

/// Records a subscription hands out per read. One batch is one update
/// and one redraw of the window.
const BATCH: usize = 1_000;

/// `crash.log`'s companion. It holds the modification time of the crash
/// file the console last showed, in nanoseconds since the Unix epoch.
const SEEN_FILE: &str = "crash.seen";

#[derive(Clone)]
pub struct CoreConsole {
    collector: Collector,
    /// The log directory with `crash.log` and `crash.seen`.
    dir: PathBuf,
}

impl CoreConsole {
    pub fn new(collector: Collector, dir: PathBuf) -> Self {
        Self { collector, dir }
    }

    /// The collector this port reads, for tests that look at what the
    /// port wrote.
    pub fn collector(&self) -> &Collector {
        &self.collector
    }

    fn take_crash_note_now(&self) -> Option<CrashNote> {
        if !self.collector.is_enabled() {
            return None;
        }
        let crash_file = crate::logging::crash::crash_file(&self.dir);
        let stamp = modified_nanos(&crash_file)?;
        if seen_nanos(&self.dir).is_some_and(|seen| seen >= stamp) {
            return None;
        }
        let report = std::fs::read_to_string(&crash_file).unwrap_or_else(|error| {
            log::warn!(
                path:% = crash_file.display(), reason:% = error; "Could not read the crash report {}: {error}",
                crash_file.display()
            );
            String::new()
        });
        let (message, first_line) = note_text(&report, &crash_file);
        self.collector.log().write(
            Level::Error,
            "app.crash",
            message,
            vec![
                (
                    "path".to_owned(),
                    Value::Text(crash_file.display().to_string()),
                ),
                ("panic".to_owned(), Value::Text(first_line)),
            ],
            None,
        );
        Some(CrashNote {
            stamp: stamp.to_string(),
        })
    }

    fn mark_crash_seen_now(&self, note: &CrashNote) {
        if let Err(error) = std::fs::write(self.dir.join(SEEN_FILE), &note.stamp) {
            log::warn!(file = SEEN_FILE, reason:% = error; "Could not write {SEEN_FILE}: {error}");
        }
    }
}

/// The logger's sink: every `log` record of the process reaches the
/// collector, which decides what to keep.
impl RecordSink for CoreConsole {
    fn record_log(&self, record: &log::Record, stack: Option<Stack>) {
        self.collector.record_log_with_stack(record, stack);
    }
}

impl ConsolePort for CoreConsole {
    fn enabled(&self) -> bool {
        self.collector.is_enabled()
    }

    fn stream(&self) -> Option<BoxStream<'static, Batch>> {
        let subscription = self.collector.subscribe()?;
        Some(
            futures::stream::unfold(subscription, |mut subscription| async move {
                let batch = subscription.next(BATCH).await.ok()?;
                Some((batch, subscription))
            })
            .boxed(),
        )
    }

    fn clear(&self) {
        self.collector.clear();
    }

    fn take_crash_note(&self) -> BoxFuture<'static, Option<CrashNote>> {
        let this = self.clone();
        async move {
            torchsnap_base::runtime::spawn_blocking(move || this.take_crash_note_now())
                .await
                .ok()
                .flatten()
        }
        .boxed()
    }

    fn copy_text(
        &self,
        record: Arc<torchsnap_base::console::Record>,
    ) -> BoxFuture<'static, String> {
        async move {
            // A job that did not run leaves the line without its details.
            torchsnap_base::runtime::spawn_blocking({
                let record = Arc::clone(&record);
                move || torchsnap_base::console::View::copy_record(&record)
            })
            .await
            .unwrap_or_else(|_| torchsnap_base::console::View::copy_line(&record))
        }
        .boxed()
    }

    fn detail_texts(
        &self,
        record: Arc<torchsnap_base::console::Record>,
    ) -> BoxFuture<'static, Vec<Arc<str>>> {
        async move {
            torchsnap_base::runtime::spawn_blocking(move || {
                record.details.iter().map(|detail| detail.text()).collect()
            })
            .await
            .unwrap_or_default()
        }
        .boxed()
    }

    fn mark_crash_seen(&self, note: CrashNote) -> BoxFuture<'static, ()> {
        let this = self.clone();
        async move {
            torchsnap_base::best_effort::discard(
                torchsnap_base::runtime::spawn_blocking(move || this.mark_crash_seen_now(&note))
                    .await,
                "a mark that did not run leaves the note unseen, and the next start shows it again",
            );
        }
        .boxed()
    }
}

fn modified_nanos(path: &Path) -> Option<u128> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos(),
    )
}

fn seen_nanos(dir: &Path) -> Option<u128> {
    std::fs::read_to_string(dir.join(SEEN_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The note's sentence and the first line of the panic message, from the
/// text of a `crash.log` (see `crash.rs` for its format). The time the
/// report names is shown as it is written, which is the local time of
/// the crash.
fn note_text(report: &str, crash_file: &Path) -> (String, String) {
    let value = |key: &str| {
        report
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
    };
    let when = value("time")
        .and_then(|time| DateTime::strptime("%Y-%m-%dT%H:%M:%S%:z", time).ok())
        .map(|time| format!(" on {}", time.strftime("%Y-%m-%d at %H:%M")))
        .unwrap_or_default();
    let message = format!(
        "Torchsnap crashed{when}. The report is in {}",
        crash_file.display()
    );
    (message, value("message").unwrap_or_default().to_owned())
}

// =========================================================
// Start step
// =========================================================

/// The collector and what keeps it alive, built right after the settings
/// store opened. Core's start takes them from here.
pub struct EarlyConsole {
    pub collector: Collector,
    pub notifier: Arc<SettingsNotifier>,
}

impl Global for EarlyConsole {}

/// Builds the collector from the stored `dev_console.enabled` value,
/// hands it to the logger and keeps the logger's switch in step with
/// the setting. Runs before any step that can log, so a start with the
/// setting on holds its own records.
pub fn start(cx: &mut App) {
    let Some((dir, store)) = super::core::opened_parts(cx) else {
        return;
    };
    if let Err(error) = super::core::start_runtime(cx) {
        log::error!(reason:% = format_args!("{error:#}"); "Could not start the developer console: {error:#}");
        return;
    }
    install(&dir, store.as_ref(), cx);
    crate::logging::log::record_start(env!("CARGO_PKG_VERSION"));
}

/// Everything [`start`] does once the runtime runs.
fn install(dir: &Path, store: &dyn SettingsStore, cx: &mut App) {
    let notifier = Arc::new(SettingsNotifier::new());
    let collector = torchsnap_base::settings::console_start::start(store, &notifier);

    let port = Arc::new(CoreConsole::new(collector.clone(), dir.to_path_buf()));
    crate::logging::log::attach_sink(port.clone());
    crate::logging::log::mirror_records(&collector);
    crate::logging::log::set_collecting(collector.is_enabled());
    follow_setting(&notifier, collector.is_enabled());
    crate::logging::log::set_file_level_of_console(collector.file_level());
    follow_file_level(
        &notifier,
        collector.file_level(),
        crate::logging::log::set_file_level_of_console,
    );

    cx.set_global(EarlyConsole {
        collector,
        notifier,
    });
    cx.set_global(ConsoleHandle(port));
}

/// The port of the started console, for the window's `init`.
#[derive(Clone)]
pub struct ConsoleHandle(pub Arc<CoreConsole>);

impl Global for ConsoleHandle {}

/// Core's own follower switches the collector; this one switches the
/// logger, which has to format at every level while collection is on.
fn follow_setting(notifier: &SettingsNotifier, initial: bool) {
    let mut watch = notifier.watch_with_initial::<bool>(
        torchsnap_base::settings::console_start::SETTING_KEY,
        serde_json::json!(initial),
    );
    torchsnap_base::runtime::spawn(async move {
        while let Some(enabled) = watch.changed().await {
            crate::logging::log::set_collecting(enabled);
        }
    });
}

/// Follows `log_file.level` for the logger, whose `log` macros format down
/// to the level the file takes. Core's follower sets the collector's. The
/// value is watched as plain JSON: a typed watch panics on a value that is
/// no level, which would end this task and leave the level where it was.
fn follow_file_level(
    notifier: &SettingsNotifier,
    initial: Option<Level>,
    apply: impl Fn(Option<Level>) + Send + 'static,
) {
    let initial = serde_json::to_value(initial.map_or(keys::FileLevel::Off, keys::FileLevel::from))
        .unwrap_or_default();
    let mut watch =
        notifier.watch_with_initial::<serde_json::Value>(keys::LogFileLevel::KEY, initial);
    torchsnap_base::runtime::spawn(async move {
        while let Some(value) = watch.changed().await {
            // A value that is no level reads as the default; core's own
            // follower reports it, so this one stays quiet.
            let level = keys::read::<keys::LogFileLevel>(Some(&value))
                .unwrap_or_else(|(default, _wrong)| default);
            apply(level.level());
        }
    });
}

#[cfg(test)]
#[path = "console_tests.rs"]
mod tests;
