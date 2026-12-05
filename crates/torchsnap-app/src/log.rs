// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's logger: the one `log` implementation of the process, for the
//! app, ui, platform and core crates and for GPUI.
//!
//! A record goes to up to three places, each with its own rule:
//! - stderr, in debug builds only. Torchsnap's own crates log from `info`
//!   up, dependencies from `warn` up.
//! - the console's collector, while the console setting is on: Torchsnap's
//!   own crates at every level, dependencies from `warn` up (LG1 design
//!   4.3), so GPUI's or wasmtime's debug output does not fill the ring.
//! - the log file, in release builds: `warn` and `error` of every target,
//!   whether the console is on or not (ADR 0091, [`crate::file_log`]).
//!
//! The collector lives in core and belongs to the console package. This
//! module only knows [`RecordSink`], which the console adapter implements
//! over `Collector::record_log`, and the two switches it flips:
//! [`attach_sink`] once the collector exists and [`set_collecting`] with
//! the `devConsole.enabled` value. The logger is installed before either,
//! so the start can log from its first step on; a record written before
//! [`attach_sink`] reaches stderr only.
//!
//! With the console off and no log file, a release build logs nothing: the
//! maximum level is `Off`, so the `log` macros do not even format their
//! arguments. With the file attached it is `Warn`.

use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

use torchsnap_core::console::{
    CaptureBudget, FileRecord, Level as ConsoleLevel, MAX_MESSAGE_BYTES, Origin, Stack, Value,
    file_fields, file_text, record_key_values,
};

use crate::file_log::{FILE_NAME, FileSink, LogFile, MAX_BYTES, StackKind, stderr_report};

/// Where records go while the console collects them. Implemented by the
/// console adapter over core's collector; the collector decides what to
/// keep and never blocks.
pub trait RecordSink: Send + Sync {
    /// `stack` is where the record was written from, for the errors and
    /// warnings the logger captured one for.
    fn record_log(&self, record: &Record, stack: Option<Stack>);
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

/// Whether the log file takes a record of `level` from `target` when the
/// user chose `chosen` as its most verbose level. Torchsnap's own crates
/// follow the choice. A dependency never goes below warn, whatever the
/// choice, so GPUI's or wasmtime's debug output does not fill the files,
/// and a choice of error limits it to errors too.
fn file_takes(chosen: Level, level: Level, target: &str) -> bool {
    let most_verbose = if target.starts_with("torchsnap") {
        chosen
    } else {
        chosen.min(Level::Warn)
    };
    level <= most_verbose
}

/// The level the `log` macros check before they format anything.
fn max_level(stderr: bool, collecting: bool, file: Option<Level>) -> LevelFilter {
    if collecting {
        return LevelFilter::Trace;
    }
    let to_stderr = if stderr {
        LevelFilter::Info
    } else {
        LevelFilter::Off
    };
    let to_file = file.map_or(LevelFilter::Off, |chosen| chosen.to_level_filter());
    to_stderr.max(to_file)
}

/// One line of the log file. The time is a parameter so a test can pin it.
/// A `stack` (already one escaped line, see [`file_stack`]) is the last
/// field, so a reader that splits on ` key=value` takes the rest of the
/// line as the stack: its frames contain `=`.
#[cfg(test)]
fn file_line(time: &str, record: &Record, stack: Option<&str>) -> String {
    file_line_of(time, record, &record_key_values(record), stack)
}

/// [`file_line`] for key-values that the caller has read already: the
/// logger reads them once per record.
fn file_line_of(
    time: &str,
    record: &Record,
    (gadget, key_values): &(Option<String>, Vec<(String, Value)>),
    stack: Option<&str>,
) -> String {
    let target = file_text(record.target(), FILE_TARGET_BYTES);
    let source = match gadget {
        Some(gadget) => format!("{target} [gadget:{}]", file_text(gadget, FILE_TARGET_BYTES)),
        None => target,
    };
    let mut line = format!(
        "{time} {} {source}: {}",
        record.level(),
        file_text(&record.args().to_string(), MAX_MESSAGE_BYTES)
    );
    for (key, value) in file_fields(Origin::Host, key_values) {
        line.push_str(&format!(" {key}={value}"));
    }
    if let Some(stack) = stack {
        line.push_str(" stack=");
        line.push_str(stack);
    }
    line
}

/// The most frames of a stack that a file line takes.
const STACK_FRAMES: usize = 40;

/// The most bytes of a stack on a file line, after escaping.
const STACK_BYTES: usize = 8 * 1024;

/// The separator between two frames on a file line.
const FRAME_SEPARATOR: &str = " | ";

/// Substrings of a frame that mark the panic and logging machinery. A frame
/// is the symbol and, in a build with line tables, its source position, and
/// the two read differently: a build with debug info prints a bare function
/// name and a position, a build with only a symbol table prints the full
/// path. So the list holds symbol paths and source paths.
const MACHINERY: [&str; 18] = [
    "std::backtrace",
    "std::panicking",
    "core::panicking",
    "std::sys::backtrace",
    "rust_begin_unwind",
    "core::ops::function",
    "alloc::boxed",
    "torchsnap_core::console::stack::",
    "torchsnap_app::crash::install",
    "torchsnap_app::log::Logger",
    "<torchsnap_app::log::Logger",
    "log::__private_api",
    "/library/std/",
    "/library/core/",
    "/library/alloc/",
    "torchsnap-core/src/console/stack.rs",
    "torchsnap-app/src/crash.rs",
    "torchsnap-app/src/log.rs",
];

/// The frames of a `Backtrace` in its `Display` form: the symbol, with the
/// source position appended in parentheses when the next line has one.
pub(crate) fn frames_of(backtrace: &str) -> Vec<String> {
    let mut frames: Vec<String> = Vec::new();
    for line in backtrace.lines() {
        let trimmed = line.trim_start();
        if let Some(position) = trimmed.strip_prefix("at ") {
            if let Some(frame) = frames.last_mut() {
                frame.push_str(&format!(" ({position})"));
            }
            continue;
        }
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        if digits > 0
            && let Some(symbol) = trimmed[digits..].strip_prefix(": ")
        {
            frames.push(symbol.to_owned());
        }
    }
    frames
}

/// A stack as the one escaped piece of text that closes a file line: the
/// frames of the panic machinery left out, at most [`STACK_FRAMES`] frames
/// joined by [`FRAME_SEPARATOR`], whole frames dropped from the tail until
/// the escaped text fits [`STACK_BYTES`].
pub fn file_stack(backtrace: &str) -> String {
    let frames = frames_of(backtrace);
    // The machinery sits on top of the code that captured or panicked: the
    // capture, the hook or logger, the panic runtime. The stack starts at
    // the first frame after that run, so the machinery that lies further
    // down (a `catch_unwind`, the test harness) stays.
    let first = frames
        .iter()
        .position(|frame| !MACHINERY.iter().any(|marker| frame.contains(marker)))
        .unwrap_or(frames.len());
    let mut text = String::new();
    for frame in frames[first..].iter().take(STACK_FRAMES) {
        let escaped = file_text(frame, STACK_BYTES);
        let extra = if text.is_empty() {
            0
        } else {
            FRAME_SEPARATOR.len()
        };
        if text.len() + extra + escaped.len() > STACK_BYTES {
            break;
        }
        if extra > 0 {
            text.push_str(FRAME_SEPARATOR);
        }
        text.push_str(&escaped);
    }
    text
}

/// The longest target on a file line.
const FILE_TARGET_BYTES: usize = 128;

/// One file line of a record the collector handed over: the source is
/// `gadget:<id>` for what a gadget logged, the target for what the host
/// logged, followed by `[gadget:<id>]` when it is about a gadget.
fn record_line(time: &str, record: &FileRecord) -> String {
    let mut line = format!("{time} {} ", record.level.label());
    match (record.origin, &record.gadget) {
        (Origin::Guest, gadget) => {
            line.push_str("gadget:");
            line.push_str(gadget.as_deref().unwrap_or_default());
        }
        (Origin::Host, Some(gadget)) => {
            line.push_str(&format!("{} [gadget:{gadget}]", record.target));
        }
        (Origin::Host, None) => line.push_str(&record.target),
    }
    line.push_str(": ");
    line.push_str(&record.message);
    for (key, value) in &record.fields {
        line.push_str(&format!(" {key}={value}"));
    }
    if let Some(duration) = &record.duration {
        line.push_str(&format!(" duration={duration}"));
    }
    line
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

/// The setter of the process's `log` level. A test never writes it: tests
/// run in one process, and a level that one of them sets filters the records
/// of the others.
#[cfg(not(test))]
const DEFAULT_MAX_SETTER: fn(LevelFilter) = log::set_max_level;
#[cfg(test)]
const DEFAULT_MAX_SETTER: fn(LevelFilter) = |_| {};

struct Logger {
    /// Whether this build writes to stderr (debug builds).
    stderr: bool,
    sink: OnceLock<Arc<dyn RecordSink>>,
    collecting: AtomicBool,
    file: OnceLock<FileSink>,
    /// The most verbose level the file takes, as `Level as usize`.
    file_level: AtomicUsize,
    /// How many stacks the records of the `log` crate may capture per
    /// second.
    capture: CaptureBudget,
    /// Sets the level the `log` macros format down to. The `log` crate has
    /// one such level for the process, so a test hands a logger a setter of
    /// its own.
    set_max: fn(LevelFilter),
}

impl Logger {
    const fn new(stderr: bool) -> Self {
        Self::with_max_setter(stderr, DEFAULT_MAX_SETTER)
    }

    const fn with_max_setter(stderr: bool, set_max: fn(LevelFilter)) -> Self {
        Self {
            set_max,
            stderr,
            sink: OnceLock::new(),
            collecting: AtomicBool::new(false),
            file: OnceLock::new(),
            file_level: AtomicUsize::new(Level::Warn as usize),
            capture: CaptureBudget::new(),
        }
    }

    /// Only the first file counts.
    fn attach_file(&self, file: FileSink) -> bool {
        self.file.set(file).is_ok()
    }

    fn has_file(&self) -> bool {
        self.file.get().is_some()
    }

    /// The most verbose level the user chose for the file.
    fn chosen_file_level(&self) -> Level {
        match self.file_level.load(Ordering::Relaxed) {
            1 => Level::Error,
            2 => Level::Warn,
            3 => Level::Info,
            4 => Level::Debug,
            _ => Level::Trace,
        }
    }

    /// The level the `log` macros format down to, from the state of the
    /// logger. The state moves from several threads (the settings
    /// followers, the start), and each change recomputes and stores the
    /// level, so the two steps run under one lock: without it a change
    /// that computed from the older state could store last and leave the
    /// macros at a level nobody chose.
    fn refresh_max_level(&self) {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _held = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (self.set_max)(max_level(
            self.stderr,
            self.collecting(),
            self.has_file().then(|| self.chosen_file_level()),
        ));
    }

    fn set_file_level(&self, level: Level) {
        self.file_level.store(level as usize, Ordering::Relaxed);
        self.refresh_max_level();
    }

    /// A warn or error record of the gadget runtime or of a gadget as one
    /// file line. The collector has already filtered by level and made
    /// every piece of text one line.
    fn write_record(&self, time: &str, record: &FileRecord) {
        if let Some(file) = self.file.get() {
            let line = record_line(time, record);
            match &record.stack {
                Some(stack) => file.write_with_stack(line, stack.clone(), stack_kind(record.level)),
                None => file.write(line),
            }
        }
    }

    /// The stack to capture for `record`, if somebody takes it: the console
    /// takes the stack of errors and warnings, the log file the ones that
    /// [`Self::file_takes_stack`] names. Info and below never capture.
    fn capture_for(&self, record: &Record, about_gadget: bool) -> Option<Stack> {
        let level = match record.level() {
            Level::Error => ConsoleLevel::Error,
            Level::Warn => ConsoleLevel::Warn,
            _ => return None,
        };
        let taken =
            self.feeds_sink(record.metadata()) || self.file_takes_stack(record, about_gadget);
        if !taken {
            return None;
        }
        Stack::capture_for(level, &self.capture)
    }

    /// Whether the line of `record` in the log file ends with a stack: for
    /// errors and for warnings of Torchsnap's own crates, since a warning
    /// of a dependency is not ours to place. What is about a gadget carries
    /// none, as it is what a gadget can provoke.
    fn file_takes_stack(&self, record: &Record, about_gadget: bool) -> bool {
        let wanted = match record.level() {
            Level::Error => true,
            Level::Warn => record.target().starts_with("torchsnap"),
            _ => false,
        };
        wanted && self.feeds_file(record.metadata()) && !about_gadget
    }

    fn feeds_file(&self, metadata: &Metadata) -> bool {
        self.has_file()
            && file_takes(
                self.chosen_file_level(),
                metadata.level(),
                metadata.target(),
            )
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

    /// Writes `record` to every place that takes it. The `stack` the
    /// record was written from is captured here unless the caller has one
    /// (the panic hook). The console gets it for errors and warnings, the
    /// log file for errors: the line ends with it (see [`file_stack`]).
    fn emit(&self, record: &Record, given: Option<&Stack>) {
        // The key-values are read once: for what the file shows and for
        // whether the record is about a gadget.
        let pairs = self
            .feeds_file(record.metadata())
            .then(|| record_key_values(record));
        let about_gadget = pairs.as_ref().is_some_and(|(gadget, _)| gadget.is_some());
        let stack = match given {
            Some(stack) => Some(stack.clone()),
            None => self.capture_for(record, about_gadget),
        };
        if self.writes_stderr(record.metadata()) {
            // A failed write to stderr has nowhere left to be reported.
            torchsnap_core::best_effort::discard(
                writeln!(std::io::stderr().lock(), "{}", format_line(record)),
                "a failed write has nowhere left to be reported",
            );
        }
        if self.feeds_sink(record.metadata())
            && let Some(sink) = self.sink.get()
        {
            sink.record_log(record, stack.clone());
        }
        if self.feeds_file(record.metadata())
            && let Some(file) = self.file.get()
        {
            let time = crate::file_log::timestamp();
            let line = file_line_of(&time, record, &pairs.unwrap_or_default(), None);
            match stack {
                Some(stack) if self.file_takes_stack(record, about_gadget) => {
                    file.write_with_stack(
                        line,
                        stack,
                        if record.level() == Level::Error {
                            StackKind::Error
                        } else {
                            StackKind::Warn
                        },
                    );
                }
                _ => file.write(line),
            }
        }
    }

    /// The error record of a panic, with the stack of the panicking thread
    /// on its file line. The message is the first line of the record's
    /// text, so the console shows the panic and not its stack.
    fn panic_record(&self, message: &str, location: &str, stack: Option<&Stack>) {
        self.emit(
            &Record::builder()
                .level(Level::Error)
                .target(PANIC_TARGET)
                .args(format_args!("panic: {message} ({location})"))
                .build(),
            stack,
        );
    }
}

/// The share of the stack budget a record of `level` counts against.
fn stack_kind(level: ConsoleLevel) -> StackKind {
    if level == ConsoleLevel::Error {
        StackKind::Error
    } else {
        StackKind::Warn
    }
}

/// The target of the record the panic hook writes.
const PANIC_TARGET: &str = "torchsnap_app::crash";

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.writes_stderr(metadata) || self.feeds_sink(metadata) || self.feeds_file(metadata)
    }

    fn log(&self, record: &Record) {
        self.emit(record, None);
    }

    /// Waits for the log file's writer, so quitting loses no record that
    /// was already logged.
    fn flush(&self) {
        torchsnap_core::best_effort::discard(
            std::io::stderr().flush(),
            "a failed write has nowhere left to be reported",
        );
        if let Some(file) = self.file.get() {
            file.flush();
        }
    }
}

static LOGGER: Logger = Logger::new(cfg!(debug_assertions));

/// Installs the logger. A second call keeps the first logger.
pub fn init() {
    if log::set_logger(&LOGGER).is_ok() {
        LOGGER.refresh_max_level();
    }
}

/// Hands the console's collector to the logger. Only the first sink
/// counts. Records are forwarded once [`set_collecting`] is on.
pub fn attach_sink(sink: Arc<dyn RecordSink>) {
    if LOGGER.sink.set(sink).is_ok() {
        LOGGER.refresh_max_level();
    }
}

/// Follows the `devConsole.enabled` setting: with `true` the sink gets
/// records and the macros format at every level.
pub fn set_collecting(on: bool) {
    LOGGER.collecting.store(on, Ordering::Relaxed);
    LOGGER.refresh_max_level();
}

/// Follows the `logFile.level` setting: the most verbose level the log
/// file takes.
pub fn set_file_level(level: Level) {
    LOGGER.set_file_level(level);
}

/// [`set_file_level`] for the console's level type, which core uses.
pub fn set_file_level_of_console(level: ConsoleLevel) {
    set_file_level(match level {
        ConsoleLevel::Error => Level::Error,
        ConsoleLevel::Warn => Level::Warn,
        ConsoleLevel::Info => Level::Info,
        ConsoleLevel::Debug => Level::Debug,
        ConsoleLevel::Trace => Level::Trace,
    });
}

/// Logs a panic as an error with its stack. The panic hook calls this for
/// every panic, recovered or not.
pub fn panic_record(message: &str, location: &str, stack: Option<&Stack>) {
    LOGGER.panic_record(message, location, stack);
}

/// Writes what is queued for the log file before a panic ends the process,
/// waiting for a stalled disk for at most half a second.
pub fn flush_for_crash() {
    if let Some(file) = LOGGER.file.get() {
        file.flush_bounded(std::time::Duration::from_millis(500));
    }
}

/// Starts the log file `<dir>/torchsnap.log`: nothing is created until
/// the first `warn` or `error`. A writer thread that cannot start is
/// logged and leaves the process without a file.
pub fn attach_file(dir: &Path) {
    let file = LogFile::new(dir.join(FILE_NAME), MAX_BYTES, stderr_report());
    match FileSink::start(file) {
        Ok(sink) => {
            if LOGGER.attach_file(sink) {
                LOGGER.refresh_max_level();
            }
        }
        Err(error) => log::warn!("the log file cannot be started: {error}"),
    }
}

/// Sends the warn and error records of gadgets to the log file as well.
/// Gadgets log through core's collector, not through the `log` crate, so
/// the collector needs a mirror of its own. Without a log file there is
/// nothing to mirror into, and the collector keeps asking gadgets to log
/// only for the console.
pub fn mirror_records(collector: &torchsnap_core::console::Collector) {
    mirror_into(&LOGGER, collector);
}

fn mirror_into(logger: &'static Logger, collector: &torchsnap_core::console::Collector) {
    if !logger.has_file() {
        return;
    }
    collector.set_file_mirror(|record| {
        let time = crate::file_log::timestamp();
        logger.write_record(&time, record);
    });
}

/// [`attach_file`] for the app's log directory, in release builds only:
/// debug builds log to stderr and keep the user's Logs folder clean.
pub fn attach_file_in_app_logs(identifier: &str) {
    if cfg!(debug_assertions) {
        return;
    }
    match torchsnap_core::app_dirs::AppDirs::resolve(identifier) {
        Ok(dirs) => attach_file(&dirs.log_dir),
        Err(error) => log::warn!("the log file cannot be placed: {error:#}"),
    }
}

/// Where a release build writes its log file, for a message that sends
/// the user there. `None` in a debug build, which logs to stderr only
/// (see [`attach_file_in_app_logs`]).
pub fn app_log_file(identifier: &str) -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    let dirs = torchsnap_core::app_dirs::AppDirs::resolve(identifier).ok()?;
    Some(dirs.log_dir.join(crate::file_log::FILE_NAME))
}

/// [`app_log_file`] for the running app, so a window does not need the
/// identifier of the app.
pub fn log_file_of_the_app() -> Option<std::path::PathBuf> {
    app_log_file(crate::adapters::core::APP_IDENTIFIER)
}

/// Tests that capture or resolve a stack take this lock: a resolution in
/// another test makes every capture decline for as long as it runs.
#[cfg(test)]
pub(crate) fn stack_serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_log::MAX_BYTES;
    use std::sync::Mutex;
    use torchsnap_core::console::Level as ConsoleLevel;

    #[derive(Default)]
    struct Recording(Mutex<Vec<(Level, String, String)>>, Mutex<Vec<bool>>);

    impl RecordSink for Recording {
        fn record_log(&self, record: &Record, stack: Option<Stack>) {
            self.1
                .lock()
                .expect("a test sink is never poisoned")
                .push(stack.is_some());
            self.0.lock().expect("a test sink is never poisoned").push((
                record.level(),
                record.target().to_owned(),
                record.args().to_string(),
            ));
        }
    }

    impl Recording {
        /// Whether each record arrived with a stack.
        fn stacks(&self) -> Vec<bool> {
            self.1
                .lock()
                .expect("a test sink is never poisoned")
                .clone()
        }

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
        assert_eq!(max_level(false, false, None), LevelFilter::Off);
        assert_eq!(max_level(true, false, None), LevelFilter::Info);
        assert_eq!(max_level(false, true, None), LevelFilter::Trace);
        assert_eq!(max_level(true, true, None), LevelFilter::Trace);
    }

    #[test]
    fn a_log_file_keeps_the_macros_at_its_level_when_nothing_else_asks_for_more() {
        for (chosen, filter) in [
            (Level::Error, LevelFilter::Error),
            (Level::Warn, LevelFilter::Warn),
            (Level::Info, LevelFilter::Info),
            (Level::Debug, LevelFilter::Debug),
            (Level::Trace, LevelFilter::Trace),
        ] {
            assert_eq!(max_level(false, false, Some(chosen)), filter, "{chosen}");
        }
        assert_eq!(max_level(true, false, Some(Level::Warn)), LevelFilter::Info);
        assert_eq!(
            max_level(true, false, Some(Level::Debug)),
            LevelFilter::Debug
        );
        assert_eq!(
            max_level(false, true, Some(Level::Warn)),
            LevelFilter::Trace
        );
    }

    #[test]
    fn the_file_follows_the_choice_for_own_crates_and_never_goes_below_warn_for_dependencies() {
        let levels = [
            Level::Error,
            Level::Warn,
            Level::Info,
            Level::Debug,
            Level::Trace,
        ];
        for chosen in levels {
            for level in levels {
                assert_eq!(
                    file_takes(chosen, level, "torchsnap_app::tray"),
                    level <= chosen,
                    "own, chosen {chosen}, record {level}"
                );
                assert_eq!(
                    file_takes(chosen, level, "wgpu_core::device"),
                    level <= chosen.min(Level::Warn),
                    "dependency, chosen {chosen}, record {level}"
                );
            }
        }
    }

    #[test]
    fn a_debug_record_of_an_own_crate_is_written_at_level_debug_and_one_of_a_dependency_is_not() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));
        write(
            &logger,
            Level::Debug,
            "torchsnap_app::tray",
            "before the choice",
        );
        logger.set_file_level(Level::Debug);

        write(&logger, Level::Debug, "torchsnap_app::tray", "own debug");
        write(
            &logger,
            Level::Debug,
            "wgpu_core::device",
            "dependency debug",
        );
        write(&logger, Level::Warn, "wgpu_core::device", "dependency warn");
        write(&logger, Level::Trace, "torchsnap_app::tray", "own trace");

        let text = flushed_file(&logger, &path);
        assert!(
            text.contains("DEBUG torchsnap_app::tray: own debug"),
            "{text}"
        );
        assert!(
            text.contains("WARN wgpu_core::device: dependency warn"),
            "{text}"
        );
        assert!(!text.contains("before the choice"), "{text}");
        assert!(!text.contains("dependency debug"), "{text}");
        assert!(!text.contains("own trace"), "{text}");
    }

    #[test]
    fn the_logger_answers_enabled_by_the_chosen_level() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&dir.path().join("torchsnap.log")));
        let own = |level| {
            Metadata::builder()
                .level(level)
                .target("torchsnap_core::icons")
                .build()
        };

        logger.set_file_level(Level::Error);
        assert!(logger.enabled(&own(Level::Error)));
        assert!(!logger.enabled(&own(Level::Warn)));
        logger.set_file_level(Level::Info);
        assert!(logger.enabled(&own(Level::Info)));
        assert!(!logger.enabled(&own(Level::Debug)));
    }

    use std::sync::atomic::AtomicUsize as Recorded;

    static SETTER_CALLS: Recorded = Recorded::new(0);

    fn count_setter_calls(_: LevelFilter) {
        SETTER_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn a_logger_with_its_own_setter_leaves_the_global_max_level_alone() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = Logger::with_max_setter(false, count_setter_calls);
        logger.attach_file(file_sink(&dir.path().join("torchsnap.log")));
        let before = SETTER_CALLS.load(Ordering::SeqCst);

        logger.set_file_level(Level::Debug);

        assert_eq!(
            SETTER_CALLS.load(Ordering::SeqCst),
            before + 1,
            "the level went to the logger's own setter"
        );
    }

    /// Counts how often the logger asks a record for its key-values.
    struct CountingPairs(std::sync::atomic::AtomicUsize);

    impl log::kv::Source for CountingPairs {
        fn visit<'kvs>(
            &'kvs self,
            visitor: &mut dyn log::kv::VisitSource<'kvs>,
        ) -> Result<(), log::kv::Error> {
            self.0.fetch_add(1, Ordering::SeqCst);
            visitor.visit_pair("size".into(), 32_i64.into())
        }
    }

    #[test]
    fn a_record_with_key_values_is_visited_once_by_the_logger() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = Logger::with_max_setter(false, count_setter_calls);
        logger.attach_file(file_sink(&dir.path().join("torchsnap.log")));
        let pairs = CountingPairs(Recorded::new(0));

        logger.log(
            &Record::builder()
                .level(Level::Warn)
                .target("torchsnap_core::icons")
                .args(format_args!("icon extraction failed"))
                .key_values(&pairs)
                .build(),
        );

        assert_eq!(pairs.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_longest_real_line_costs_no_more_than_the_limit_charges() {
        let record = FileRecord {
            origin: Origin::Host,
            gadget: Some("g".repeat(128)),
            target: "gadget.cap.website-metadata".to_owned(),
            level: ConsoleLevel::Error,
            message: "m".to_owned(),
            fields: vec![("k".to_owned(), "v".to_owned())],
            duration: Some("12.4ms".to_owned()),
            stack: None,
        };

        let line = record_line(&crate::file_log::timestamp(), &record);

        let charged = torchsnap_core::console::line_cost(
            &record.message,
            &record.fields,
            record.duration.as_deref(),
        );
        assert!(
            line.len() <= charged,
            "a line of {} bytes is charged {charged}",
            line.len()
        );
    }

    static HAMMERED: Recorded = Recorded::new(0);

    fn record_max(filter: LevelFilter) {
        HAMMERED.store(filter as usize, Ordering::SeqCst);
    }

    #[test]
    fn the_macro_level_ends_up_matching_the_final_state_after_changes_from_many_threads() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = std::sync::Arc::new(Logger::with_max_setter(false, record_max));
        logger.attach_file(file_sink(&dir.path().join("torchsnap.log")));
        let levels = [
            Level::Error,
            Level::Warn,
            Level::Info,
            Level::Debug,
            Level::Trace,
        ];

        for round in 0..50 {
            let workers: Vec<_> = (0..4)
                .map(|worker| {
                    let logger = std::sync::Arc::clone(&logger);
                    std::thread::spawn(move || {
                        for step in 0..50 {
                            if worker % 2 == 0 {
                                logger.collecting.store(step % 2 == 0, Ordering::Relaxed);
                                logger.refresh_max_level();
                            } else {
                                logger.set_file_level(levels[(step + worker + round) % 5]);
                            }
                        }
                    })
                })
                .collect();
            for worker in workers {
                worker.join().expect("a worker ends");
            }
            assert_eq!(
                HAMMERED.load(Ordering::SeqCst),
                max_level(
                    logger.stderr,
                    logger.collecting(),
                    Some(logger.chosen_file_level())
                ) as usize,
                "round {round}"
            );
        }
    }

    #[test]
    fn a_file_line_has_time_level_target_and_message() {
        let record = Record::builder()
            .level(Level::Error)
            .target("torchsnap_app::update")
            .args(format_args!("the download failed"))
            .build();

        let line = file_line("2026-11-16T01:02:03+01:00", &record, None);

        assert_eq!(
            line,
            "2026-11-16T01:02:03+01:00 ERROR torchsnap_app::update: the download failed"
        );
    }

    #[test]
    fn a_logger_with_a_file_enables_warn_and_not_info() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&dir.path().join("torchsnap.log")));
        let warn = Metadata::builder()
            .level(Level::Warn)
            .target("torchsnap")
            .build();
        let info = Metadata::builder()
            .level(Level::Info)
            .target("torchsnap")
            .build();

        assert!(logger.enabled(&warn));
        assert!(!logger.enabled(&info));
    }

    #[test]
    fn a_logger_writes_only_warn_and_error_records_into_the_file() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("logs/torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        write(&logger, Level::Info, "torchsnap_app", "not kept");
        write(&logger, Level::Warn, "torchsnap_app", "kept warn");
        write(&logger, Level::Error, "gpui", "kept error");

        let text = flushed_file(&logger, &path);
        assert!(text.contains("WARN torchsnap_app: kept warn"), "{text}");
        assert!(text.contains("ERROR gpui: kept error"), "{text}");
        assert!(!text.contains("not kept"), "{text}");
    }

    #[test]
    fn a_guest_record_becomes_a_file_line_naming_the_gadget() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        logger.write_record(
            "2026-11-16T01:02:03+01:00",
            &FileRecord {
                origin: Origin::Guest,
                gadget: Some("hello-world".to_owned()),
                target: "gadget.log".to_owned(),
                level: ConsoleLevel::Error,
                message: "the request failed".to_owned(),
                fields: Vec::new(),
                duration: None,
                stack: None,
            },
        );

        assert_eq!(
            flushed_file(&logger, &path),
            "2026-11-16T01:02:03+01:00 ERROR gadget:hello-world: the request failed\n"
        );
    }

    #[test]
    fn a_log_crate_record_is_one_line_without_a_forged_second_line_or_a_secret() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        write(
            &logger,
            Level::Warn,
            "torchsnap_core::gadget_host",
            "fetch failed (https://h.invalid/?key=SECRET)\n2026-11-17T10:00:00+01:00 ERROR forged: boom",
        );

        let text = flushed_file(&logger, &path);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(!text.contains("SECRET"), "{text}");
        assert!(
            text.contains("\\n2026-11-17T10:00:00+01:00 ERROR forged"),
            "{text}"
        );
    }

    #[test]
    fn a_log_crate_message_of_a_megabyte_stays_within_the_cap() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        write(
            &logger,
            Level::Error,
            "torchsnap_app",
            &"x".repeat(1024 * 1024),
        );

        let text = flushed_file(&logger, &path);
        let (message, _) = text.rsplit_once(" stack=").unwrap_or((&text, ""));
        assert!(message.len() < 5 * 1024, "{}", message.len());
        assert!(text.contains("bytes left out"));
        // The message cap plus the stack's 8 KiB is the cap of the line.
        assert!(text.len() < 5 * 1024 + STACK_BYTES, "{}", text.len());
    }

    #[test]
    fn host_and_guest_records_of_the_collector_reach_the_file_as_one_line_each() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger: &'static Logger = Box::leak(Box::new(Logger::new(false)));
        logger.attach_file(file_sink(&path));
        let collector = torchsnap_core::console::Collector::new(false);
        mirror_into(logger, &collector);

        collector.log().for_gadget("zerotier").write(
            ConsoleLevel::Error,
            "gadget.execute",
            "zerotier could not run a command",
            vec![(
                "trap".to_owned(),
                torchsnap_core::console::Value::Text("wasm backtrace:\n  0: frame".to_owned()),
            )],
            None,
        );
        collector.record_guest(
            "zerotier",
            None,
            ConsoleLevel::Warn,
            "slow\nreply".into(),
            vec![],
            None,
        );

        let text = flushed_file(logger, &path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(
            lines[0].contains(" ERROR gadget.execute [gadget:zerotier]: zerotier could not run a command trap=\"wasm backtrace:\\n  0: frame\""),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].contains(" WARN gadget:zerotier: slow\\nreply"),
            "{}",
            lines[1]
        );
    }

    #[test]
    fn a_burst_of_long_lines_rotates_the_file_and_keeps_every_line_whole() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let file = LogFile::new(path.clone(), 16 * 1024, Box::new(|_| {}));
        let logger = Logger::new(false);
        logger.attach_file(FileSink::start(file).expect("the writer starts"));

        for n in 0..40 {
            write(
                &logger,
                Level::Warn,
                "torchsnap_app",
                &format!("burst {n:02} {}", "x".repeat(4000)),
            );
        }

        let current = flushed_file(&logger, &path);
        let older = std::fs::read_to_string(dir.path().join("torchsnap.log.1"))
            .expect("one older generation");
        for line in current.lines().chain(older.lines()) {
            assert!(
                line.contains(" WARN torchsnap_app: burst "),
                "{}",
                &line[..60]
            );
            assert!(line.ends_with('x'), "a line is never cut by the rotation");
        }
        assert!(
            current.contains("burst 39 "),
            "the newest line is in the file"
        );
        assert!(current.len() <= 16 * 1024 + 4200 && older.len() <= 16 * 1024 + 4200);
    }

    #[test]
    fn a_logger_without_a_file_creates_none() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logger = Logger::new(false);

        write(&logger, Level::Error, "torchsnap_app", "nowhere to go");

        assert_eq!(std::fs::read_dir(dir.path()).expect("the dir").count(), 0);
    }

    fn file_sink(path: &std::path::Path) -> FileSink {
        let file = LogFile::new(path.to_owned(), MAX_BYTES, Box::new(|_| {}));
        FileSink::start(file).expect("the writer thread starts")
    }

    /// The file's text after the logger's writer has written everything
    /// logged so far.
    fn flushed_file(logger: &Logger, path: &std::path::Path) -> String {
        logger.flush();
        std::fs::read_to_string(path).unwrap_or_default()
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

    // ---- stacks on file lines ------------------------------------

    const SAMPLE: &str = "   0: std::backtrace::Backtrace::force_capture\n\
                          at /rustc/x/library/std/src/backtrace.rs:1:1\n\
                          1: torchsnap_app::crash::install::{{closure}}\n\
                          at crates/torchsnap-app/src/crash.rs:1:1\n\
                          2: std::panicking::panic_with_hook\n\
                          3: core::panicking::panic_fmt\n\
                          4: torchsnap_core::settings::dispatch::guarded\n\
                          at crates/torchsnap-core/src/settings/dispatch.rs:103:9\n\
                          5: torchsnap_core::gadget_host::submit\n\
                          6: test::run_test\n";

    #[test]
    fn frames_carry_their_source_position() {
        let frames = frames_of(SAMPLE);
        assert_eq!(frames.len(), 7);
        assert_eq!(
            frames[4],
            "torchsnap_core::settings::dispatch::guarded (crates/torchsnap-core/src/settings/dispatch.rs:103:9)"
        );
        assert_eq!(frames[5], "torchsnap_core::gadget_host::submit");
    }

    #[test]
    fn a_file_stack_starts_at_the_panicking_code_and_is_one_line() {
        let stack = file_stack(SAMPLE);

        assert!(
            stack.starts_with("torchsnap_core::settings::dispatch::guarded (crates/"),
            "{stack}"
        );
        assert!(!stack.contains("force_capture"), "{stack}");
        assert!(!stack.contains("panic_fmt"), "{stack}");
        assert_eq!(stack.matches(" | ").count(), 2, "{stack}");
        assert!(!stack.contains('\n'));
    }

    #[test]
    fn a_stack_of_hundreds_of_frames_keeps_forty_whole_frames() {
        let backtrace: String = (0..300)
            .map(|n| format!("{n:4}: crate::function_{n}\n"))
            .collect();

        let stack = file_stack(&backtrace);

        assert_eq!(stack.split(" | ").count(), STACK_FRAMES);
        assert!(stack.starts_with("crate::function_0 | crate::function_1 | "));
        assert!(stack.ends_with("crate::function_39"), "{stack}");
    }

    #[test]
    fn a_stack_over_eight_kibibytes_drops_whole_frames_from_the_tail() {
        let long = "x".repeat(1000);
        let backtrace: String = (0..40).map(|n| format!("{n:4}: {long}{n}\n")).collect();

        let stack = file_stack(&backtrace);

        assert!(stack.len() <= STACK_BYTES, "{}", stack.len());
        assert!(stack.len() > STACK_BYTES - 1100, "{}", stack.len());
        assert!(
            !stack.contains("bytes left out"),
            "frames are dropped whole"
        );
        assert!(stack.starts_with(&format!("{long}0 | ")));
        assert!(stack.split(" | ").all(|frame| frame.starts_with(&long)));
    }

    #[test]
    fn a_hostile_symbol_cannot_break_the_line_or_leak_a_url_query() {
        let backtrace = "   0: evil https://h.invalid/?key=SECRET \u{1b}[31m and\\more\n";

        let stack = file_stack(backtrace);

        assert!(stack.starts_with("evil "), "{stack}");
        assert!(!stack.contains("SECRET"), "{stack}");
        assert!(!stack.contains('\u{1b}'), "{stack}");
        assert!(
            stack.contains("and\\\\more"),
            "the backslash is escaped: {stack}"
        );
    }

    #[test]
    fn a_file_record_line_shows_its_fields_and_duration_after_the_message() {
        let line = record_line(
            "2026-11-18T10:00:00+01:00",
            &FileRecord {
                origin: Origin::Host,
                gadget: Some("g".to_owned()),
                target: "gadget.cap.http".to_owned(),
                level: ConsoleLevel::Warn,
                message: "fetch failed".to_owned(),
                fields: vec![
                    ("count".to_owned(), "3".to_owned()),
                    ("note".to_owned(), "\"two words\"".to_owned()),
                ],
                duration: Some("12.4ms".to_owned()),
                stack: None,
            },
        );

        assert_eq!(
            line,
            "2026-11-18T10:00:00+01:00 WARN gadget.cap.http [gadget:g]: fetch failed count=3 note=\"two words\" duration=12.4ms"
        );
    }

    #[test]
    fn a_log_crate_warn_shows_its_key_values_and_hides_a_query() {
        let record = Record::builder()
            .level(Level::Warn)
            .target("torchsnap_app::search")
            .args(format_args!("search failed"))
            .key_values(&[("query", "secret"), ("domain", "example.org")])
            .build();

        let line = file_line("2026-11-18T10:00:00+01:00", &record, None);

        assert_eq!(
            line,
            "2026-11-18T10:00:00+01:00 WARN torchsnap_app::search: search failed query=<hidden> domain=example.org"
        );
        assert!(!line.contains("secret"));
    }

    #[test]
    fn a_log_crate_record_about_a_gadget_names_it_like_a_host_record_does() {
        let record = Record::builder()
            .level(Level::Warn)
            .target("torchsnap_core::icons")
            .args(format_args!("icon extraction failed"))
            .key_values(&[("gadget", "emoji"), ("size", "32")])
            .build();

        let line = file_line("2026-11-18T10:00:00+01:00", &record, None);

        assert_eq!(
            line,
            "2026-11-18T10:00:00+01:00 WARN torchsnap_core::icons [gadget:emoji]: icon extraction failed size=32"
        );
    }

    #[test]
    fn fields_come_before_the_stack_on_a_file_line() {
        let record = Record::builder()
            .level(Level::Error)
            .target("torchsnap_app::update")
            .args(format_args!("failed"))
            .key_values(&[("attempt", "2")])
            .build();

        let line = file_line("2026-11-18T10:00:00+01:00", &record, Some("a | b=c"));

        assert_eq!(
            line,
            "2026-11-18T10:00:00+01:00 ERROR torchsnap_app::update: failed attempt=2 stack=a | b=c"
        );
    }

    #[test]
    fn a_file_line_ends_with_its_stack_after_the_message() {
        let record = Record::builder()
            .level(Level::Error)
            .target("torchsnap_app::crash")
            .args(format_args!("panic: boom (src/x.rs:1:1)"))
            .build();

        let line = file_line("2026-11-17T21:00:00+01:00", &record, Some("a | b=c"));

        assert_eq!(
            line,
            "2026-11-17T21:00:00+01:00 ERROR torchsnap_app::crash: panic: boom (src/x.rs:1:1) stack=a | b=c"
        );
    }

    #[test]
    fn a_panic_record_is_one_error_line_with_its_stack_in_the_file() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        let stack = Stack::capture_unbudgeted();
        let captured = Stack::captured_by_this_thread();
        logger.panic_record("boom\nsecond line", "src/x.rs:1:1", Some(&stack));
        assert_eq!(
            Stack::captured_by_this_thread(),
            captured,
            "the record uses the stack it is given and captures none"
        );

        let text = flushed_file(&logger, &path);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.contains(
                " ERROR torchsnap_app::crash: panic: boom\\nsecond line (src/x.rs:1:1) stack="
            ),
            "{text}"
        );
        let (_, stack_text) = text.rsplit_once(" stack=").expect("a stack");
        assert!(!stack_text.trim().is_empty(), "{text}");
    }

    #[test]
    fn a_panic_record_reaches_a_collecting_console_as_a_short_error_message() {
        let (logger, sink) = collecting_logger();

        logger.panic_record("boom", "src/x.rs:1:1", None);

        assert_eq!(
            sink.seen(),
            [(
                Level::Error,
                PANIC_TARGET.to_owned(),
                "panic: boom (src/x.rs:1:1)".to_owned()
            )]
        );
    }

    // ---- which records capture a stack ----------------------------

    #[test]
    fn a_collecting_logger_captures_errors_and_warnings_and_nothing_below() {
        let _serial = stack_serial();
        let (logger, sink) = collecting_logger();

        write(&logger, Level::Trace, "torchsnap_core::icons", "trace");
        write(&logger, Level::Info, "torchsnap_core::icons", "info");
        write(&logger, Level::Warn, "wasmtime", "dependency warn");
        write(&logger, Level::Error, "torchsnap_app::tray", "error");

        assert_eq!(sink.stacks(), [false, false, true, true]);
    }

    #[test]
    fn a_logger_with_only_a_file_captures_errors_and_own_warnings_but_not_dependency_warnings() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));
        let before = Stack::captured_by_this_thread();

        write(&logger, Level::Warn, "wasmtime", "a dependency warning");
        assert_eq!(
            Stack::captured_by_this_thread(),
            before,
            "a dependency warning captures nothing"
        );
        write(&logger, Level::Warn, "torchsnap_app::tray", "a warning");
        write(&logger, Level::Error, "torchsnap_app::tray", "an error");

        let text = flushed_file(&logger, &path);
        let lines: Vec<_> = text.lines().collect();
        assert!(!lines[0].contains(" stack="), "{}", lines[0]);
        assert!(lines[1].contains(" stack="), "{}", lines[1]);
        assert!(lines[2].contains(" stack="), "{}", lines[2]);
    }

    #[test]
    fn with_the_console_on_the_file_gets_the_stacks_of_warnings_and_errors() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let (logger, sink) = collecting_logger();
        logger.attach_file(file_sink(&path));

        write(&logger, Level::Warn, "torchsnap_app::tray", "a warning");
        write(&logger, Level::Error, "torchsnap_app::tray", "an error");

        assert_eq!(sink.stacks(), [true, true]);
        let text = flushed_file(&logger, &path);
        let lines: Vec<_> = text.lines().collect();
        assert!(lines[0].contains(" stack="), "{}", lines[0]);
        assert!(lines[1].contains(" stack="), "{}", lines[1]);
    }

    #[test]
    fn a_warning_of_a_torchsnap_target_ends_with_a_stack_in_the_file_with_the_console_off() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        write(&logger, Level::Warn, "torchsnap_app::tray", "a warning");

        let text = flushed_file(&logger, &path);
        assert!(
            text.contains("WARN torchsnap_app::tray: a warning stack="),
            "{text}"
        );
    }

    #[test]
    fn a_warning_of_a_dependency_carries_no_stack() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));
        let before = Stack::captured_by_this_thread();

        write(
            &logger,
            Level::Warn,
            "wgpu_core::device",
            "a dependency warns",
        );

        let text = flushed_file(&logger, &path);
        assert!(text.contains("a dependency warns"), "{text}");
        assert!(!text.contains(" stack="), "{text}");
        assert_eq!(Stack::captured_by_this_thread(), before);
    }

    #[test]
    fn a_warning_about_a_gadget_carries_no_stack() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        logger.log(
            &Record::builder()
                .level(Level::Warn)
                .target("torchsnap_core::icons")
                .args(format_args!("icon extraction failed"))
                .key_values(&[("gadget", "emoji")])
                .build(),
        );

        let text = flushed_file(&logger, &path);
        assert!(
            text.contains("[gadget:emoji]: icon extraction failed"),
            "{text}"
        );
        assert!(!text.contains(" stack="), "{text}");
    }

    #[test]
    fn a_logger_nobody_listens_to_captures_nothing() {
        let _serial = stack_serial();
        let logger = Logger::new(false);
        let before = Stack::captured_by_this_thread();

        write(&logger, Level::Error, "torchsnap_app::tray", "unheard");

        assert_eq!(Stack::captured_by_this_thread(), before);
    }

    #[test]
    fn a_burst_of_errors_captures_its_budget_and_then_declines() {
        let _serial = stack_serial();
        let (logger, sink) = collecting_logger();

        for _ in 0..200 {
            write(&logger, Level::Error, "torchsnap_app::tray", "burst");
        }

        let stacks = sink.stacks();
        assert_eq!(stacks.len(), 200);
        assert!(stacks[..20].iter().all(|has| *has), "{stacks:?}");
        // A few milliseconds cross at most one second boundary.
        let taken = stacks.iter().filter(|has| **has).count();
        assert!(taken <= 2 * 20, "{taken} stacks of 200 errors");
    }

    #[test]
    fn a_file_record_of_the_collector_with_a_stack_ends_its_line_with_it() {
        let _serial = stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("torchsnap.log");
        let logger = Logger::new(false);
        logger.attach_file(file_sink(&path));

        logger.write_record(
            "2026-11-17T21:00:00+01:00",
            &FileRecord {
                origin: Origin::Host,
                gadget: None,
                target: "app.update".to_owned(),
                level: ConsoleLevel::Error,
                message: "failed".to_owned(),
                fields: Vec::new(),
                duration: None,
                stack: Some(Stack::capture_unbudgeted()),
            },
        );

        let text = flushed_file(&logger, &path);
        assert!(
            text.starts_with("2026-11-17T21:00:00+01:00 ERROR app.update: failed stack="),
            "{text}"
        );
    }
}
