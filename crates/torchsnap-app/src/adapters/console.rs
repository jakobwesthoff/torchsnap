// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ConsolePort` over core's `Collector`, the logger's `RecordSink`, and
//! the start step that builds the collector (LG1 design 4.3, 8.5, 15).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use gpui::{App, Global};
use torchsnap_core::console::{self, Batch, Collector, Level, Stack, Value};
use torchsnap_core::settings::SettingsStore;
use torchsnap_core::settings::keys::{self, SettingKey as _};
use torchsnap_core::settings::notifier::SettingsNotifier;

use crate::log::RecordSink;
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
    /// The app data directory with `crash.log` and `crash.seen`.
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
        let crash_file = crate::crash::crash_file(&self.dir);
        let stamp = modified_nanos(&crash_file)?;
        if seen_nanos(&self.dir).is_some_and(|seen| seen >= stamp) {
            return None;
        }
        let report = std::fs::read_to_string(&crash_file).unwrap_or_else(|error| {
            log::warn!(
                "cannot read the crash report {}: {error}",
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
            log::warn!("{SEEN_FILE} cannot be written: {error}");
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
            torchsnap_core::runtime::spawn_blocking(move || this.take_crash_note_now())
                .await
                .ok()
                .flatten()
        }
        .boxed()
    }

    fn copy_text(&self, record: Arc<console::Record>) -> BoxFuture<'static, String> {
        async move {
            // A job that did not run leaves the line without its details.
            torchsnap_core::runtime::spawn_blocking({
                let record = Arc::clone(&record);
                move || console::View::copy_record(&record)
            })
            .await
            .unwrap_or_else(|_| console::View::copy_line(&record))
        }
        .boxed()
    }

    fn mark_crash_seen(&self, note: CrashNote) -> BoxFuture<'static, ()> {
        let this = self.clone();
        async move {
            torchsnap_core::best_effort::discard(
                torchsnap_core::runtime::spawn_blocking(move || this.mark_crash_seen_now(&note))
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
        .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
        .map(|time| format!(" on {}", time.format("%Y-%m-%d at %H:%M")))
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

/// Builds the collector from the stored `devConsole.enabled` value,
/// hands it to the logger and keeps the logger's switch in step with
/// the setting. Runs before any step that can log, so a start with the
/// setting on holds its own records.
pub fn start(cx: &mut App) {
    let Some((dir, store)) = super::core::opened_parts(cx) else {
        return;
    };
    if let Err(error) = super::core::start_runtime(cx) {
        log::error!("the console cannot start: {error:#}");
        return;
    }
    install(&dir, store.as_ref(), cx);
}

/// Everything [`start`] does once the runtime runs.
fn install(dir: &Path, store: &dyn SettingsStore, cx: &mut App) {
    let notifier = Arc::new(SettingsNotifier::new());
    let collector = console::start(store, &notifier);

    let port = Arc::new(CoreConsole::new(collector.clone(), dir.to_path_buf()));
    crate::log::attach_sink(port.clone());
    crate::log::mirror_records(&collector);
    crate::log::set_collecting(collector.is_enabled());
    follow_setting(&notifier, collector.is_enabled());
    crate::log::set_file_level_of_console(collector.file_level());
    follow_file_level(
        &notifier,
        collector.file_level(),
        crate::log::set_file_level_of_console,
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
    let mut watch =
        notifier.watch_with_initial::<bool>(console::SETTING_KEY, serde_json::json!(initial));
    torchsnap_core::runtime::spawn(async move {
        while let Some(enabled) = watch.changed().await {
            crate::log::set_collecting(enabled);
        }
    });
}

/// Follows `logFile.level` for the logger, whose `log` macros format down
/// to the level the file takes. Core's follower sets the collector's. The
/// value is watched as plain JSON: a typed watch panics on a value that is
/// no level, which would end this task and leave the level where it was.
fn follow_file_level(
    notifier: &SettingsNotifier,
    initial: Level,
    apply: impl Fn(Level) + Send + 'static,
) {
    let initial = serde_json::to_value(keys::FileLevel::from(initial)).unwrap_or_default();
    let mut watch =
        notifier.watch_with_initial::<serde_json::Value>(keys::LogFileLevel::KEY, initial);
    torchsnap_core::runtime::spawn(async move {
        while let Some(value) = watch.changed().await {
            // A value that is no level reads as the default; core's own
            // follower reports it, so this one stays quiet.
            let level = keys::read::<keys::LogFileLevel>(Some(&value))
                .unwrap_or_else(|(default, _wrong)| default);
            apply(level.into());
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn the_logger_follows_the_log_file_level_and_survives_a_bad_value() {
        let notifier = SettingsNotifier::new();
        let (told, mut levels) = tokio::sync::mpsc::unbounded_channel();
        follow_file_level(&notifier, Level::Warn, move |level| {
            told.send(level).expect("the test listens");
        });
        let mut next = async || {
            tokio::time::timeout(Duration::from_secs(10), levels.recv())
                .await
                .expect("the follower answers")
                .expect("the channel is open")
        };

        notifier.notify("logFile.level", serde_json::json!("debug"));
        assert_eq!(next().await, Level::Debug);
        notifier.notify("logFile.level", serde_json::json!("verbose"));
        assert_eq!(next().await, Level::Warn);
        notifier.notify("logFile.level", serde_json::Value::Null);
        assert_eq!(next().await, Level::Warn);
        notifier.notify("logFile.level", serde_json::json!("trace"));
        assert_eq!(next().await, Level::Trace, "the follower is still alive");
    }

    fn console(dir: &tempfile::TempDir, enabled: bool) -> CoreConsole {
        CoreConsole::new(Collector::new(enabled), dir.path().to_path_buf())
    }

    const REPORT: &str = "Torchsnap 0.16.0 crashed\n\
        time: 2026-11-14T23:10:04+01:00\n\
        thread: main\n\
        location: src/start.rs:97:9\n\
        message: index out of bounds\nsecond line\n\
        \n\
        backtrace:\nframe 0\n";

    fn write_crash(dir: &tempfile::TempDir) {
        std::fs::write(crate::crash::crash_file(dir.path()), REPORT).expect("write");
    }

    fn notes(console: &CoreConsole) -> Vec<Arc<console::Record>> {
        console
            .collector
            .records()
            .into_iter()
            .filter(|record| record.target == "app.crash")
            .collect()
    }

    #[test]
    fn an_unreadable_crash_report_is_logged_with_the_cause_and_still_noted() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A directory has a modification time but cannot be read as text.
        std::fs::create_dir(crate::crash::crash_file(dir.path())).expect("mkdir");
        let console = console(&dir, true);

        let records = crate::test_support::log_capture::logged_during(|| {
            assert!(console.take_crash_note_now().is_some());
        });

        let warning = records
            .iter()
            .find(|record| record.level == log::Level::Warn)
            .unwrap_or_else(|| panic!("a warning about the report: {records:?}"));
        assert!(
            warning.message.starts_with("cannot read the crash report "),
            "{}",
            warning.message
        );
    }

    #[test]
    fn the_note_names_the_crash_time_and_the_report() {
        let (message, first_line) = note_text(REPORT, Path::new("/data/crash.log"));
        assert_eq!(
            message,
            "Torchsnap crashed on 2026-11-14 at 23:10. The report is in /data/crash.log"
        );
        assert_eq!(first_line, "index out of bounds");
    }

    #[test]
    fn a_report_without_a_time_gives_a_note_without_one() {
        let (message, first_line) = note_text("garbage", Path::new("/data/crash.log"));
        assert_eq!(
            message,
            "Torchsnap crashed. The report is in /data/crash.log"
        );
        assert_eq!(first_line, "");
    }

    #[test]
    fn an_unseen_crash_becomes_one_error_record_and_a_stamp() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_crash(&dir);
        let console = console(&dir, true);

        let note = console.take_crash_note_now().expect("an unseen crash");

        let held = notes(&console);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].level, Level::Error);
        assert!(
            held[0]
                .message
                .starts_with("Torchsnap crashed on 2026-11-14")
        );
        assert!(!note.stamp.is_empty());
    }

    #[test]
    fn a_crash_marked_seen_is_not_shown_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_crash(&dir);
        let console = console(&dir, true);
        let note = console.take_crash_note_now().expect("an unseen crash");
        console.mark_crash_seen_now(&note);

        assert_eq!(console.take_crash_note_now(), None);
        assert_eq!(notes(&console).len(), 1, "no second record");
    }

    #[test]
    fn a_crash_without_the_mark_shows_again_until_it_is_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_crash(&dir);
        let console = console(&dir, true);
        console.take_crash_note_now().expect("first");
        assert!(console.take_crash_note_now().is_some(), "still unseen");
    }

    #[test]
    fn a_newer_crash_shows_even_after_an_older_one_was_seen() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_crash(&dir);
        let console = console(&dir, true);
        let note = console.take_crash_note_now().expect("first");
        console.mark_crash_seen_now(&note);

        write_crash(&dir);
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(crate::crash::crash_file(dir.path()))
            .expect("open")
            .set_modified(later)
            .expect("set the modification time");

        assert!(console.take_crash_note_now().is_some());
    }

    #[test]
    fn with_the_console_off_the_note_waits_and_nothing_is_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_crash(&dir);
        let console = console(&dir, false);

        assert_eq!(console.take_crash_note_now(), None);
        assert!(!dir.path().join(SEEN_FILE).exists());

        console.collector.set_enabled(true);
        assert!(console.take_crash_note_now().is_some(), "shown once on");
    }

    #[test]
    fn without_a_crash_file_there_is_no_note() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(console(&dir, true).take_crash_note_now(), None);
    }

    #[test]
    fn there_is_no_stream_while_the_console_is_off() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(console(&dir, false).stream().is_none());
    }

    #[test]
    fn the_stream_gives_the_history_first_and_ends_when_collection_stops() {
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        console
            .collector
            .log()
            .write(Level::Info, "t", "held before", vec![], None);
        let mut stream = console.stream().expect("on");

        let first = futures::executor::block_on(stream.next()).expect("history");
        assert!(first.records.iter().any(|r| r.message == "held before"));

        console.collector.set_enabled(false);
        assert!(futures::executor::block_on(stream.next()).is_none());
    }

    #[test]
    fn dropping_the_stream_ends_the_subscription() {
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        let stream = console.stream().expect("on");
        assert_eq!(console.collector.subscriber_count(), 1);
        drop(stream);
        assert_eq!(console.collector.subscriber_count(), 0);
    }

    #[test]
    fn copy_text_resolves_the_details_of_a_record_off_the_calling_thread() {
        let _serial = crate::log::stack_serial();
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        let mut record =
            console::Record::new(Level::Error, console::Origin::Host, "t", "copied record");
        record.details = vec![console::Detail::stack(Stack::capture_unbudgeted())];

        let text = futures::executor::block_on(console.copy_text(Arc::new(record)));

        let mut lines = text.lines();
        assert!(lines.next().expect("a line").contains("copied record"));
        assert_eq!(lines.next(), Some("  stack:"));
        assert!(
            text.contains("copy_text_resolves_the_details_of_a_record"),
            "{text}"
        );
    }

    #[test]
    fn the_sink_keeps_the_stack_of_a_record_as_a_detail() {
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        console.record_log(
            &log::Record::builder()
                .level(log::Level::Error)
                .target("torchsnap_app::tray")
                .args(format_args!("tray broke"))
                .build(),
            Some(Stack::capture_unbudgeted()),
        );
        let record = console
            .collector
            .records()
            .into_iter()
            .find(|r| r.message == "tray broke")
            .expect("the record");
        assert_eq!(record.details.len(), 1);
        assert_eq!(record.details[0].name(), "stack");
    }

    #[test]
    fn the_sink_hands_log_records_to_the_collector() {
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        console.record_log(
            &log::Record::builder()
                .level(log::Level::Warn)
                .target("torchsnap_app::tray")
                .args(format_args!("tray trouble"))
                .build(),
            None,
        );
        assert!(
            console
                .collector
                .records()
                .iter()
                .any(|r| r.message == "tray trouble")
        );
    }

    fn store_with(dir: &tempfile::TempDir, enabled: Option<bool>) -> Arc<dyn SettingsStore> {
        let store: Arc<dyn SettingsStore> = Arc::new(
            torchsnap_core::settings::FileSettingsStore::open(dir.path().join("settings.json"))
                .expect("opens"),
        );
        if let Some(enabled) = enabled {
            store.set(console::SETTING_KEY, serde_json::json!(enabled));
        }
        store
    }

    #[gpui::test]
    fn the_start_step_with_the_setting_on_collects_from_the_first_record(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_with(&dir, Some(true));

        cx.update(|cx| install(dir.path(), store.as_ref(), cx));

        let early = cx.update(|cx| cx.global::<EarlyConsole>().collector.clone());
        early
            .log()
            .write(Level::Error, "app.start", "first step", vec![], None);
        assert!(early.records().iter().any(|r| r.message == "first step"));
        assert!(cx.update(|cx| cx.global::<ConsoleHandle>().0.enabled()));
    }

    #[gpui::test]
    fn the_start_step_with_the_setting_off_or_unset_collects_nothing(
        cx: &mut gpui::TestAppContext,
    ) {
        for stored in [Some(false), None] {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = store_with(&dir, stored);

            cx.update(|cx| install(dir.path(), store.as_ref(), cx));

            let early = cx.update(|cx| cx.global::<EarlyConsole>().collector.clone());
            early
                .log()
                .write(Level::Error, "app.start", "first step", vec![], None);
            assert!(early.is_empty(), "{stored:?}");
            assert!(!cx.update(|cx| cx.global::<ConsoleHandle>().0.enabled()));
        }
    }

    #[test]
    fn clear_empties_the_buffer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let console = console(&dir, true);
        console.clear();
        assert!(console.collector.records().is_empty());
    }
}
