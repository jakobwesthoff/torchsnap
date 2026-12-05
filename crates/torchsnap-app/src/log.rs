// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's logger: the one `log` implementation of the process, for the
//! app, ui, platform and core crates and for GPUI.
//!
//! A record goes to two places, each with its own rule:
//! - stderr, in debug builds only. Torchsnap's own crates log from `info`
//!   up, dependencies from `warn` up.
//! - the console's collector, while the console setting is on: Torchsnap's
//!   own crates at every level, dependencies from `warn` up (LG1 design
//!   4.3), so GPUI's or wasmtime's debug output does not fill the ring.
//!
//! The collector lives in core and belongs to the console package. This
//! module only knows [`RecordSink`], which the console adapter implements
//! over `Collector::record_log`, and the two switches it flips:
//! [`attach_sink`] once the collector exists and [`set_collecting`] with
//! the `devConsole.enabled` value. The logger is installed before either,
//! so the start can log from its first step on; a record written before
//! [`attach_sink`] reaches stderr only.
//!
//! With the console off, a release build logs nothing: the maximum level
//! is `Off`, so the `log` macros do not even format their arguments.

use std::io::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// Where records go while the console collects them. Implemented by the
/// console adapter over core's collector; the collector decides what to
/// keep and never blocks.
pub trait RecordSink: Send + Sync {
    fn record_log(&self, record: &Record);
}

/// The most verbose level written to stderr for `target`.
fn stderr_threshold(target: &str) -> Level {
    if target.starts_with("torchsnap") {
        Level::Info
    } else {
        Level::Warn
    }
}

/// The most verbose level handed to the collector for `target`.
fn sink_threshold(target: &str) -> Level {
    if target.starts_with("torchsnap") {
        Level::Trace
    } else {
        Level::Warn
    }
}

/// The level the `log` macros check before they format anything.
fn max_level(stderr: bool, collecting: bool) -> LevelFilter {
    match (collecting, stderr) {
        (true, _) => LevelFilter::Trace,
        (false, true) => LevelFilter::Info,
        (false, false) => LevelFilter::Off,
    }
}

/// One stderr line.
fn format_line(record: &Record) -> String {
    format!(
        "torchsnap {} {}: {}",
        record.level(),
        record.target(),
        record.args()
    )
}

struct Logger {
    /// Whether this build writes to stderr (debug builds).
    stderr: bool,
    sink: OnceLock<Arc<dyn RecordSink>>,
    collecting: AtomicBool,
}

impl Logger {
    const fn new(stderr: bool) -> Self {
        Self {
            stderr,
            sink: OnceLock::new(),
            collecting: AtomicBool::new(false),
        }
    }

    fn collecting(&self) -> bool {
        self.collecting.load(Ordering::Relaxed) && self.sink.get().is_some()
    }

    fn writes_stderr(&self, metadata: &Metadata) -> bool {
        self.stderr && metadata.level() <= stderr_threshold(metadata.target())
    }

    fn feeds_sink(&self, metadata: &Metadata) -> bool {
        self.collecting() && metadata.level() <= sink_threshold(metadata.target())
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.writes_stderr(metadata) || self.feeds_sink(metadata)
    }

    fn log(&self, record: &Record) {
        if self.writes_stderr(record.metadata()) {
            // A failed write to stderr has nowhere left to be reported.
            writeln!(std::io::stderr().lock(), "{}", format_line(record)).ok();
        }
        if self.feeds_sink(record.metadata())
            && let Some(sink) = self.sink.get()
        {
            sink.record_log(record);
        }
    }

    fn flush(&self) {
        std::io::stderr().flush().ok();
    }
}

static LOGGER: Logger = Logger::new(cfg!(debug_assertions));

/// Installs the logger. A second call keeps the first logger.
pub fn init() {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(max_level(LOGGER.stderr, LOGGER.collecting()));
    }
}

/// Hands the console's collector to the logger. Only the first sink
/// counts. Records are forwarded once [`set_collecting`] is on.
pub fn attach_sink(sink: Arc<dyn RecordSink>) {
    if LOGGER.sink.set(sink).is_ok() {
        log::set_max_level(max_level(LOGGER.stderr, LOGGER.collecting()));
    }
}

/// Follows the `devConsole.enabled` setting: with `true` the sink gets
/// records and the macros format at every level.
pub fn set_collecting(on: bool) {
    LOGGER.collecting.store(on, Ordering::Relaxed);
    log::set_max_level(max_level(LOGGER.stderr, LOGGER.collecting()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recording(Mutex<Vec<(Level, String, String)>>);

    impl RecordSink for Recording {
        fn record_log(&self, record: &Record) {
            self.0.lock().expect("a test sink is never poisoned").push((
                record.level(),
                record.target().to_owned(),
                record.args().to_string(),
            ));
        }
    }

    impl Recording {
        fn seen(&self) -> Vec<(Level, String, String)> {
            self.0
                .lock()
                .expect("a test sink is never poisoned")
                .clone()
        }
    }

    fn write(logger: &Logger, level: Level, target: &str, message: &str) {
        logger.log(
            &Record::builder()
                .level(level)
                .target(target)
                .args(format_args!("{message}"))
                .build(),
        );
    }

    fn collecting_logger() -> (Logger, Arc<Recording>) {
        let logger = Logger::new(false);
        let sink = Arc::new(Recording::default());
        logger
            .sink
            .set(sink.clone())
            .unwrap_or_else(|_| unreachable!("a new logger has no sink"));
        logger.collecting.store(true, Ordering::Relaxed);
        (logger, sink)
    }

    #[test]
    fn stderr_takes_torchsnap_from_info_and_dependencies_from_warn() {
        assert_eq!(
            stderr_threshold("torchsnap_app::windows::launcher"),
            Level::Info
        );
        assert_eq!(stderr_threshold("torchsnap_core::gadget_host"), Level::Info);
        assert_eq!(stderr_threshold("gpui::window"), Level::Warn);
        assert_eq!(stderr_threshold("wasmtime"), Level::Warn);
    }

    #[test]
    fn the_collector_takes_torchsnap_at_every_level_and_dependencies_from_warn() {
        assert_eq!(sink_threshold("torchsnap_core::icons"), Level::Trace);
        assert_eq!(sink_threshold("gpui::window"), Level::Warn);
    }

    #[test]
    fn a_collecting_logger_forwards_by_the_collector_rule() {
        let (logger, sink) = collecting_logger();

        write(&logger, Level::Trace, "torchsnap_core::icons", "own trace");
        write(&logger, Level::Debug, "wasmtime", "dependency debug");
        write(&logger, Level::Warn, "wasmtime", "dependency warn");

        assert_eq!(
            sink.seen(),
            [
                (
                    Level::Trace,
                    "torchsnap_core::icons".into(),
                    "own trace".into()
                ),
                (Level::Warn, "wasmtime".into(), "dependency warn".into()),
            ]
        );
    }

    #[test]
    fn a_logger_with_collection_off_forwards_nothing() {
        let (logger, sink) = collecting_logger();
        logger.collecting.store(false, Ordering::Relaxed);

        write(&logger, Level::Error, "torchsnap_app::tray", "ignored");

        assert!(sink.seen().is_empty());
    }

    #[test]
    fn a_logger_without_a_sink_neither_collects_nor_panics() {
        let logger = Logger::new(false);
        logger.collecting.store(true, Ordering::Relaxed);

        write(&logger, Level::Error, "torchsnap_app::tray", "early record");

        assert!(!logger.collecting());
        assert!(
            !logger.enabled(
                &Metadata::builder()
                    .level(Level::Error)
                    .target("torchsnap")
                    .build()
            )
        );
    }

    #[test]
    fn a_release_logger_without_collection_enables_no_record() {
        let logger = Logger::new(false);
        let error = Metadata::builder()
            .level(Level::Error)
            .target("torchsnap")
            .build();

        assert!(!logger.enabled(&error));
    }

    #[test]
    fn a_debug_logger_enables_stderr_records_by_the_stderr_rule() {
        let logger = Logger::new(true);
        let own_info = Metadata::builder()
            .level(Level::Info)
            .target("torchsnap_app")
            .build();
        let own_debug = Metadata::builder()
            .level(Level::Debug)
            .target("torchsnap_app")
            .build();
        let dependency_info = Metadata::builder()
            .level(Level::Info)
            .target("gpui")
            .build();

        assert!(logger.enabled(&own_info));
        assert!(!logger.enabled(&own_debug));
        assert!(!logger.enabled(&dependency_info));
    }

    #[test]
    fn the_macro_level_follows_build_and_collection() {
        assert_eq!(max_level(false, false), LevelFilter::Off);
        assert_eq!(max_level(true, false), LevelFilter::Info);
        assert_eq!(max_level(false, true), LevelFilter::Trace);
        assert_eq!(max_level(true, true), LevelFilter::Trace);
    }

    #[test]
    fn a_stderr_line_names_level_target_and_message() {
        let record = Record::builder()
            .level(Level::Warn)
            .target("torchsnap_app::tray")
            .args(format_args!("the tray cannot start"))
            .build();

        assert_eq!(
            format_line(&record),
            "torchsnap WARN torchsnap_app::tray: the tray cannot start"
        );
    }
}
