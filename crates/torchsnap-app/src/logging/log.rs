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
//!   own crates at every level, dependencies from `warn` up, so
//!   GPUI's or wasmtime's debug output does not fill the ring.
//! - the log file, in release builds: the records of every target from the
//!   level of `log_file.level` up, by default `warn`, whether the console
//!   is on or not (ADR 98, [`crate::logging::file_log`]).
//!
//! The collector lives in core. This module only knows [`RecordSink`],
//! which the console adapter implements
//! over `Collector::record_log`, and the two switches it flips:
//! [`attach_sink`] once the collector exists and [`set_collecting`] with
//! the `dev_console.enabled` value. The logger is installed before either,
//! so the start can log from its first step on; a record written before
//! [`attach_sink`] does not reach the console.
//!
//! With the console off and no log file, a release build logs nothing: the
//! maximum level is `Off`, so the `log` macros do not even format their
//! arguments. With the file attached it is at least the file's level.

use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

use torchsnap_base::console::{
    CaptureBudget, FileRecord, KeyValues, LOG_STACK_ANCHOR, Level as ConsoleLevel,
    MAX_MESSAGE_BYTES, Origin, Stack, file_fields, file_text, file_threads, record_key_values,
};

use crate::logging::file_log::{FILE_NAME, FileSink, LogFile, MAX_BYTES, StackKind, stderr_report};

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

/// One line of the log file for key-values that the caller has read
/// already: the logger reads them once per record. The time is a parameter
/// so a test can pin it. A `stack` (already one escaped line, see
/// [`file_stack`]) is the last field, so a reader that splits on
/// ` key=value` takes the rest of the line as the stack: its frames
/// contain `=`.
fn file_line_of(
    time: &str,
    record: &Record,
    KeyValues {
        gadget,
        threads,
        fields: key_values,
    }: &KeyValues,
    stack: Option<&str>,
) -> String {
    let target = file_text(record.target(), MAX_FILE_TARGET_BYTES);
    let source = match gadget {
        Some(gadget) => format!(
            "{target} [gadget:{}]",
            file_text(gadget, MAX_FILE_TARGET_BYTES)
        ),
        None => target,
    };
    let mut line = format!(
        "{time} {} {source}: {}",
        record.level(),
        file_text(&record.args().to_string(), MAX_MESSAGE_BYTES)
    );
    let threads = file_threads(threads);
    for (key, value) in file_fields(Origin::Host, key_values)
        .into_iter()
        .chain(threads)
    {
        line.push_str(&format!(" {key}={value}"));
    }
    if let Some(stack) = stack {
        line.push_str(" stack=");
        line.push_str(stack);
    }
    line
}

/// The most frames of a stack that a file line takes.
const MAX_STACK_FRAMES: usize = 40;

/// The most bytes of a stack on a file line, after escaping.
const MAX_STACK_BYTES: usize = 8 * 1024;

/// The separator between two frames on a file line.
const FRAME_SEPARATOR: &str = " | ";

/// Substrings of a frame that mark the panic and logging machinery. A frame
/// is the symbol and, in a build with line tables, its source position, and
/// the two read differently: a build with debug info prints a bare function
/// name and a position, a build with only a symbol table prints the full
/// path. So the list holds symbol paths and source paths.
///
/// A record written through `torchsnap_base::console::Log` is captured in a
/// function named [`LOG_STACK_ANCHOR`], which [`ANCHORS`] lists, so the
/// frames above it need no entry here. The capture names
/// (`capture_stack`, `capture_within`, `capture_unbudgeted`, `capture_for`)
/// and `torchsnap-base/src/console/stack.rs` stay for a capture with no anchor
/// below it, such as a direct `Stack::capture_unbudgeted`. The `console/log.rs`
/// of `torchsnap-base` holds the logging API only, so its frames are
/// machinery too: by source path in a build with line tables, by symbol
/// path in a build with only a symbol table.
///
/// `core::ops::function` marks the shims through which std calls closures
/// and function pointers. A shim whose type is one of ours is not machinery
/// on that account, see [`is_machinery`].
///
/// The path entries start at the crate's directory name so that the path
/// matches whether std prints it absolute, remapped or relative to the
/// working directory.
const MACHINERY: [&str; 24] = [
    "std::backtrace",
    "std::panicking",
    "core::panicking",
    "std::sys::backtrace",
    "rust_begin_unwind",
    "core::ops::function",
    "alloc::boxed",
    "torchsnap_base::console::stack::",
    "torchsnap_base::console::log::",
    "torchsnap_app::logging::crash::install",
    "torchsnap_app::logging::log::Logger",
    "<torchsnap_app::logging::log::Logger",
    "log::__private_api",
    "/library/std/",
    "/library/core/",
    "/library/alloc/",
    "capture_stack",
    "capture_within",
    "capture_unbudgeted",
    "capture_for",
    "torchsnap-base/src/console/log.rs",
    "torchsnap-base/src/console/stack.rs",
    "torchsnap-app/src/logging/crash.rs",
    "torchsnap-app/src/logging/log.rs",
];

/// Frames that only the panic and logging machinery sits on top of: the
/// panic runtime that calls the hook, and the `log` crate's entry functions
/// that call the logger. They are std and `log` code, so unlike the frames
/// of this workspace they print a symbol path or a registry path in every
/// build, whatever the working directory (std prints a path below the
/// working directory as `./...`, which no marker of this workspace's own
/// files can follow). Every frame above the topmost one belongs to the
/// machinery that captured the stack, whatever it prints; the frames below
/// are still told apart by [`MACHINERY`].
///
/// Each entry also counts as machinery itself, so a frame that carries one
/// is skipped even when no [`MACHINERY`] marker matches it (a `log_impl`
/// instantiated with a logger of its own prints no `log::__private_api`).
///
/// The app captures in the panic hook, through the `log` macros and through
/// core's `console::Log`, whose capture function [`LOG_STACK_ANCHOR`] names.
///
/// A record that a `Drop` writes while a panic unwinds, in a scope below a
/// `catch_unwind`, carries none of the panic runtime's frames on macOS
/// aarch64 (rustc 1.98.1): its stack starts at the logging code and the
/// scopes that own the guard follow, so it needs no entry here. The
/// integration test `tests/unwind_log_stack.rs` pins that for both writers.
const ANCHORS: [&str; 7] = [
    LOG_STACK_ANCHOR,
    "std::panicking::panic_with_hook",
    "std::panicking::panic_handler",
    "rust_begin_unwind",
    "core::panicking::",
    "log::__private_api",
    "/__private_api.rs",
];

/// Whether a frame belongs to the panic and logging machinery.
///
/// The shims of `core::ops::function` (`call_once`, `call_mut`, `call`) are
/// machinery, since std and the panic runtime call everything through them.
/// An optimised build can also put the body of a closure of ours inside its
/// shim, so that the shim is the closure's only frame. A frame of the form
/// `<torchsnap_... as core::ops::function::...>` is therefore judged by the
/// type before the `as` alone: the shim and its std position do not count,
/// and the shim of a closure of the machinery itself (the panic hook) stays
/// machinery through its type.
fn is_machinery(frame: &str) -> bool {
    let judged = match frame.split_once(SHIM_SEPARATOR) {
        Some((own_type, _)) if own_type.starts_with("<torchsnap") => own_type,
        _ => frame,
    };
    MACHINERY
        .iter()
        .chain(&ANCHORS)
        .any(|marker| judged.contains(marker))
}

/// What separates the type from the trait in the symbol of a shim.
const SHIM_SEPARATOR: &str = " as core::ops::function::";

/// One frame of a `Backtrace` in its `Display` form.
struct Frame {
    symbol: String,
    /// The source position, when the build has line tables and the debug
    /// info knows the line.
    position: Option<String>,
}

impl Frame {
    /// The symbol, with the position appended in parentheses when there is
    /// one.
    fn text(&self) -> String {
        match &self.position {
            Some(position) => format!("{} ({position})", self.symbol),
            None => self.symbol.clone(),
        }
    }

    /// Whether this is a frame of core's log API that lost its position:
    /// `write`, `fail<&str>` and the like. Only the bare name a build with
    /// line tables prints counts. A symbol path (`a::b::write`) is marked
    /// by [`MACHINERY`], and a caller's function that merely starts like an
    /// API name is not one.
    fn is_positionless_log_api(&self) -> bool {
        let name = self.symbol.split('<').next().unwrap_or_default();
        self.position.is_none() && LOG_API_FRAMES.contains(&name)
    }
}

/// The functions of the `console/log.rs` of `torchsnap-base` that lie between the capture
/// and the caller's code: the record paths of [`Log`](torchsnap_base::console::Log)
/// and the end of an `Operation`. Their names are too common to be
/// machinery anywhere but directly below the log anchor.
const LOG_API_FRAMES: [&str; 7] = [
    "write",
    "write_to_file",
    "write_end",
    "fail",
    "finish",
    "finish_at",
    "drop",
];

/// The frames of a `Backtrace` in its `Display` form, in order, top first.
fn parse_frames(backtrace: &str) -> Vec<Frame> {
    let mut frames: Vec<Frame> = Vec::new();
    for line in backtrace.lines() {
        let trimmed = line.trim_start();
        if let Some(position) = trimmed.strip_prefix("at ") {
            if let Some(frame) = frames.last_mut() {
                frame.position = Some(position.to_owned());
            }
            continue;
        }
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        if digits > 0
            && let Some(symbol) = trimmed[digits..].strip_prefix(": ")
        {
            frames.push(Frame {
                symbol: symbol.to_owned(),
                position: None,
            });
        }
    }
    frames
}

/// A stack as the one escaped piece of text that closes a file line: the
/// frames of the panic machinery left out, at most [`MAX_STACK_FRAMES`] frames
/// joined by [`FRAME_SEPARATOR`], whole frames dropped from the tail until
/// the escaped text fits [`MAX_STACK_BYTES`].
pub fn file_stack(backtrace: &str) -> String {
    let frames = parse_frames(backtrace);
    let texts: Vec<String> = frames.iter().map(Frame::text).collect();
    // The machinery sits on top of the code that captured or panicked: the
    // capture, the hook or logger, the panic runtime. The stack starts at
    // the first frame after that run, so the machinery that lies further
    // down (a `catch_unwind`, the test harness) stays. The run begins at
    // the topmost anchor when there is one: the frames above it are the
    // machinery's own, which print a path that depends on where the process
    // runs.
    let run_start = texts
        .iter()
        .position(|frame| ANCHORS.iter().any(|anchor| frame.contains(anchor)))
        .unwrap_or(0);
    // Directly below core's log anchor come the frames of its log API. A
    // frame that lost its position there is told apart by its name.
    let mut below_log_anchor = false;
    let first = frames
        .iter()
        .zip(&texts)
        .enumerate()
        .skip(run_start)
        .find(|(_, (frame, text))| {
            below_log_anchor |= text.contains(LOG_STACK_ANCHOR);
            !(is_machinery(text) || (below_log_anchor && frame.is_positionless_log_api()))
        })
        .map_or(frames.len(), |(index, _)| index);
    let mut text = String::new();
    for frame in texts[first..].iter().take(MAX_STACK_FRAMES) {
        let escaped = file_text(frame, MAX_STACK_BYTES);
        let extra = if text.is_empty() {
            0
        } else {
            FRAME_SEPARATOR.len()
        };
        if text.len() + extra + escaped.len() > MAX_STACK_BYTES {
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
const MAX_FILE_TARGET_BYTES: usize = 128;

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

/// The value of [`Logger::file_level`] while the log file is off. The
/// levels are 1 (error) to 5 (trace).
const FILE_OFF: usize = 0;

struct Logger {
    /// Whether this build writes to stderr (debug builds).
    stderr: bool,
    sink: OnceLock<Arc<dyn RecordSink>>,
    collecting: AtomicBool,
    file: OnceLock<FileSink>,
    /// The most verbose level the file takes, as `Level as usize`, or
    /// [`FILE_OFF`].
    file_level: AtomicUsize,
    /// How many stacks the records of the `log` crate may capture per
    /// second.
    capture: CaptureBudget,
    /// Sets the level the `log` macros format down to. The `log` crate has
    /// one such level for the process, so only the logger that [`init`]
    /// installs writes it: `init` fills this cell, and a logger whose cell
    /// stays empty leaves the level alone. A test that observes the level
    /// fills the cell with a setter of its own.
    set_max: OnceLock<fn(LevelFilter)>,
}

impl Logger {
    const fn new(stderr: bool) -> Self {
        Self {
            set_max: OnceLock::new(),
            stderr,
            sink: OnceLock::new(),
            collecting: AtomicBool::new(false),
            file: OnceLock::new(),
            file_level: AtomicUsize::new(Level::Warn as usize),
            capture: CaptureBudget::new(),
        }
    }

    /// A logger that sets the `log` level through `set_max`.
    #[cfg(test)]
    fn with_setter(stderr: bool, set_max: fn(LevelFilter)) -> Self {
        let logger = Self::new(stderr);
        logger
            .set_max
            .set(set_max)
            .expect("the cell of a new logger is empty");
        logger
    }

    /// Only the first file counts.
    fn attach_file(&self, file: FileSink) -> bool {
        self.file.set(file).is_ok()
    }

    fn has_file(&self) -> bool {
        self.file.get().is_some()
    }

    /// The most verbose level the user chose for the file, `None` while it
    /// is off.
    fn chosen_file_level(&self) -> Option<Level> {
        match self.file_level.load(Ordering::Relaxed) {
            1 => Some(Level::Error),
            2 => Some(Level::Warn),
            3 => Some(Level::Info),
            4 => Some(Level::Debug),
            5 => Some(Level::Trace),
            _ => None,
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
        if let Some(set_max) = self.set_max.get() {
            set_max(max_level(
                self.stderr,
                self.collecting(),
                self.has_file().then(|| self.chosen_file_level()).flatten(),
            ));
        }
    }

    fn set_file_level(&self, level: impl Into<Option<Level>>) {
        let stored = level.into().map_or(FILE_OFF, |level| level as usize);
        self.file_level.store(stored, Ordering::Relaxed);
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
            && self.chosen_file_level().is_some_and(|chosen| {
                metadata.target() == START_TARGET
                    || file_takes(chosen, metadata.level(), metadata.target())
            })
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
        let about_gadget = pairs.as_ref().is_some_and(|pairs| pairs.gadget.is_some());
        let stack = match given {
            Some(stack) => Some(stack.clone()),
            None => self.capture_for(record, about_gadget),
        };
        if self.writes_stderr(record.metadata()) {
            // A failed write to stderr has nowhere left to be reported.
            torchsnap_base::best_effort::discard(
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
            let time = crate::logging::file_log::timestamp();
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

    /// The record of a start. It bypasses the `log` macros, as their level
    /// would drop it before the logger sees it.
    fn start_record(&self, version: &str) {
        self.emit(
            &Record::builder()
                .level(Level::Info)
                .target(START_TARGET)
                .key_values(&[
                    ("version", version),
                    ("os", std::env::consts::OS),
                    ("arch", std::env::consts::ARCH),
                ])
                .args(format_args!("Started Torchsnap {version}"))
                .build(),
            None,
        );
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

/// The target of the record of a start. The log file takes it at every
/// level but off, so the file names the version it was written by.
const START_TARGET: &str = "torchsnap_app::app::start";

/// The target of the record the panic hook writes.
const PANIC_TARGET: &str = "torchsnap_app::logging::crash";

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
        torchsnap_base::best_effort::discard(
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
        // Only the logger that is installed owns the process's level. A
        // second `init`, or a test binary with a logger of its own, fails
        // `set_logger` and leaves the cell empty.
        LOGGER
            .set_max
            .set(log::set_max_level)
            .expect("only the call that installed the logger fills the cell");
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

/// Follows the `dev_console.enabled` setting: with `true` the sink gets
/// records and the macros format at every level.
pub fn set_collecting(on: bool) {
    LOGGER.collecting.store(on, Ordering::Relaxed);
    LOGGER.refresh_max_level();
}

/// Follows the `log_file.level` setting: the most verbose level the log
/// file takes, `None` while it is off.
pub fn set_file_level(level: Option<Level>) {
    LOGGER.set_file_level(level);
}

/// [`set_file_level`] for the console's level type, which core uses.
pub fn set_file_level_of_console(level: Option<ConsoleLevel>) {
    set_file_level(level.map(|level| match level {
        ConsoleLevel::Error => Level::Error,
        ConsoleLevel::Warn => Level::Warn,
        ConsoleLevel::Info => Level::Info,
        ConsoleLevel::Debug => Level::Debug,
        ConsoleLevel::Trace => Level::Trace,
    }));
}

/// Writes the record of a start. Call it once the file level is set.
pub fn record_start(version: &str) {
    LOGGER.start_record(version);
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
        Err(error) => log::warn!(reason:% = error; "Could not start the log file: {error}"),
    }
}

/// Sends the warn and error records of gadgets to the log file as well.
/// Gadgets log through core's collector, not through the `log` crate, so
/// the collector needs a mirror of its own. Without a log file there is
/// nothing to mirror into, and the collector keeps asking gadgets to log
/// only for the console.
pub fn mirror_records(collector: &torchsnap_base::console::Collector) {
    mirror_into(&LOGGER, collector);
}

fn mirror_into(logger: &'static Logger, collector: &torchsnap_base::console::Collector) {
    if !logger.has_file() {
        return;
    }
    collector.set_file_mirror(|record| {
        let time = crate::logging::file_log::timestamp();
        logger.write_record(&time, record);
    });
}

/// [`attach_file`] for the app's log directory, in release builds only:
/// debug builds log to stderr and write no log file there. The panic hook
/// writes `crash.log` into the same directory in every build.
pub fn attach_file_in_app_logs(identifier: &str) {
    if cfg!(debug_assertions) {
        return;
    }
    match torchsnap_base::app_dirs::AppDirs::resolve(identifier) {
        Ok(dirs) => attach_file(&dirs.log_dir),
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not place the log file: {error:#}")
        }
    }
}

/// Where a release build writes its log file, for a message that sends
/// the user there. `None` in a debug build, which logs to stderr only
/// (see [`attach_file_in_app_logs`]).
pub fn app_log_file(identifier: &str) -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    let dirs = torchsnap_base::app_dirs::AppDirs::resolve(identifier).ok()?;
    Some(dirs.log_dir.join(crate::logging::file_log::FILE_NAME))
}

/// [`app_log_file`] for the running app, so a window does not need the
/// identifier of the app.
pub fn log_file_of_the_app() -> Option<std::path::PathBuf> {
    app_log_file(crate::adapters::core::APP_IDENTIFIER)
}

#[cfg(test)]
#[path = "log_tests.rs"]
mod tests;
