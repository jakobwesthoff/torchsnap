// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panic hook and `crash.log`.
//!
//! A panic that counts as a crash writes `<log dir>/crash.log`, next to the
//! log file, one report for the last crash. It is a plain text file that a person can
//! attach to a bug report. The console shows a note about it the next
//! time it opens, and only
//! while the console setting is on: the file itself is written regardless,
//! as it never leaves the machine. It is not the log file: the `Off` level
//! of `log_file.level` leaves it alone, and the panic's own error record
//! stays out of the log file while that is off.
//!
//! The hook runs before a panic unwinds, so it cannot see whether a
//! `catch_unwind` further up turns the panic into a log record. It sorts
//! panics into three classes:
//!
//! - Recovered inside a core scope: code that catches panics on purpose
//!   runs its work inside [`torchsnap_base::panics::recovering`]. A second
//!   panic on that thread while the first one unwinds (a destructor that
//!   panics) ends the process, so it counts as a crash.
//! - Recovered by tokio: a panic on a thread of core's runtime, which
//!   catches the panics of its tasks. The tasks and blocking jobs that
//!   core's `runtime::spawn` and `spawn_blocking` start run in a scope, with
//!   the rule above. Any other work on these threads is known by name
//!   ([`torchsnap_base::runtime::is_runtime_thread`]). A panic that aborts
//!   the process anyway (it cannot unwind out of an `extern "C"` frame, for
//!   example) is reported as recovered too, as the hook cannot tell it apart:
//!   its message and stack are in the log file, and `crash.log` is not
//!   written.
//! - Everything else is a crash: the main thread, GPUI's executor threads
//!   (their trampoline does not catch) and every thread the hook does not
//!   know, also when the panic ends only that thread.
//!
//! A recovered panic leaves a log record with its stack and no `crash.log`,
//! so it neither reports "Torchsnap crashed" nor replaces the report of a
//! crash that ended an earlier run. The hook remembers the last three
//! panics of the process, recovered or not, and a crash report lists them
//! under `panics before this one:`, as a recovered panic is often the root
//! cause of the crash that follows.
//!
//! Format, one `key: value` per line, then the backtrace:
//!
//! ```text
//! Torchsnap 0.16.0 crashed
//! time: 2026-11-15T23:10:04+01:00
//! thread: main
//! location: crates/torchsnap-app/src/app/start.rs:97:9
//! message: first line of the panic message
//! more lines of the message, if any
//!
//! backtrace:
//! ...
//!
//! panics before this one:
//! - 2026-11-15T23:09:58+01:00 recovered thread torchsnap-core at src/x.rs:1:1: message
//! ```
//!
//! The last section appears only when there were earlier panics. The
//! console adapter reads the `message:` line for its note, so the keys
//! keep their names.

use std::collections::VecDeque;
use std::io::Write as _;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use torchsnap_base::console::{Stack, file_text};
use torchsnap_base::panics::{self, ScopeVerdict};
use torchsnap_base::runtime;

/// The crash report of the last panic: `<dir>/crash.log`.
pub fn crash_file(dir: &Path) -> PathBuf {
    dir.join("crash.log")
}

/// What a report says when the panic came from inside the backtrace code.
const BACKTRACE_UNAVAILABLE: &str = "unavailable (panic inside backtrace code)";

/// How many earlier panics a report lists.
const MAX_EARLIER_PANICS: usize = 3;

/// The longest message kept for an earlier panic.
const MAX_EARLIER_MESSAGE_BYTES: usize = 2 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Nothing is known to catch it, so it counts as a crash.
    Crash,
    /// Something up the stack catches it.
    Recovered,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Crash => "crash",
            Kind::Recovered => "recovered",
        }
    }
}

/// One panic as the hook saw it.
#[derive(Debug, Clone)]
struct PanicEntry {
    time: String,
    thread: String,
    location: String,
    message: String,
    kind: Kind,
}

/// The last [`MAX_EARLIER_PANICS`] panics of the process.
#[derive(Default)]
struct Earlier(VecDeque<PanicEntry>);

impl Earlier {
    /// Adds `entry` and returns the panics that came before it, oldest
    /// first. The message is cut to [`MAX_EARLIER_MESSAGE_BYTES`].
    fn push(&mut self, mut entry: PanicEntry) -> Vec<PanicEntry> {
        let before = self.0.iter().cloned().collect();
        entry.message =
            torchsnap_base::console::cut_middle(entry.message, MAX_EARLIER_MESSAGE_BYTES);
        if self.0.len() == MAX_EARLIER_PANICS {
            self.0.pop_front();
        }
        self.0.push_back(entry);
        before
    }
}

/// The hook runs on any thread, also while another thread panics. A
/// poisoned lock is recovered: a panic hook that panics aborts.
static EARLIER: Mutex<Earlier> = Mutex::new(Earlier(VecDeque::new()));

/// Notes `entry` among the panics of the process and returns those that
/// came before it. A poisoned lock is recovered: the hook must not panic.
fn remember(entry: PanicEntry) -> Vec<PanicEntry> {
    EARLIER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(entry)
}

/// The longest thread name or location of an earlier panic in a report.
const MAX_EARLIER_LABEL_BYTES: usize = 256;

/// The earlier panics as lines for a report, one per panic. A panic's
/// message and its thread name can carry what a gadget or a file path put
/// into them, so every text goes through the rule of the log file (ADR 100):
/// one line with its control characters escaped. URLs stay as they are.
fn render_recovered(entries: &[PanicEntry]) -> String {
    let mut text = String::new();
    for entry in entries {
        text.push_str(&format!(
            "- {} {} thread {} at {}: {}\n",
            file_text(&entry.time, MAX_EARLIER_LABEL_BYTES),
            entry.kind.label(),
            file_text(&entry.thread, MAX_EARLIER_LABEL_BYTES),
            file_text(&entry.location, MAX_EARLIER_LABEL_BYTES),
            file_text(&entry.message, MAX_EARLIER_MESSAGE_BYTES),
        ));
    }
    text
}

/// What one crash report says. Plain strings: the hook fills them from
/// the panic, the tests from literals.
struct Report<'a> {
    version: &'a str,
    time: &'a str,
    thread: &'a str,
    location: &'a str,
    message: &'a str,
    backtrace: &'a str,
    /// The panics before this one, oldest first.
    earlier: &'a [PanicEntry],
}

impl Report<'_> {
    fn render(&self) -> String {
        let mut report = format!(
            "Torchsnap {} crashed\ntime: {}\nthread: {}\nlocation: {}\nmessage: {}\n\nbacktrace:\n{}\n",
            self.version, self.time, self.thread, self.location, self.message, self.backtrace
        );
        if !self.earlier.is_empty() {
            report.push_str("\npanics before this one:\n");
            report.push_str(&render_recovered(self.earlier));
        }
        report
    }
}

/// The text a panic carries: `panic!` with a literal gives a `&str`, with
/// arguments a `String`. Anything else (`panic_any`) has no text.
fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a text".to_owned())
}

/// Whether a panic on this thread counts as a crash. Also notes, for a
/// panic inside a core scope, that one is now unwinding.
fn classify(thread_name: Option<&str>) -> Kind {
    match panics::classify_in_scope() {
        ScopeVerdict::Recovered => Kind::Recovered,
        ScopeVerdict::Crash => Kind::Crash,
        ScopeVerdict::NoScope if runtime::is_runtime_thread(thread_name) => Kind::Recovered,
        ScopeVerdict::NoScope => Kind::Crash,
    }
}

/// Writes the report of `entry` into `dir`. The hook cannot report a
/// failure anywhere (a panic inside a panic hook aborts), and the default
/// hook has already put the message on stderr, so errors are dropped.
fn write_report(dir: &Path, entry: &PanicEntry, backtrace: &str, earlier: &[PanicEntry]) {
    let report = Report {
        version: env!("CARGO_PKG_VERSION"),
        time: &entry.time,
        thread: &entry.thread,
        location: &entry.location,
        message: &entry.message,
        backtrace,
        earlier,
    };
    // A panic hook has nowhere to report a failed write.
    torchsnap_base::best_effort::discard(
        std::fs::create_dir_all(dir),
        "a panic hook has nowhere to report a failed write",
    );
    // A link at the file's name is refused instead of written through.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    torchsnap_base::best_effort::discard(
        options
            .open(crash_file(dir))
            .and_then(|mut file| std::io::Write::write_all(&mut file, report.render().as_bytes())),
        "a panic hook has nowhere to report a failed write",
    );
}

/// Installs the panic hook that writes the crash report into `dir`. The
/// hook that was installed before keeps running, so the message still
/// reaches stderr. Every panic is also logged as an error with its stack.
pub fn install(dir: PathBuf) {
    install_with(dir, Stack::text);
}

/// [`install`], with a report whose backtrace says it was not resolved.
/// For tests whose process crashes on purpose and that read anything of
/// the report but its frames: resolving the stack of a test binary takes
/// about half a second.
#[cfg(feature = "test-support")]
pub fn install_without_frames(dir: PathBuf) {
    install_with(dir, |_| "not resolved in this test".to_owned());
}

/// [`install`], with `stack_text` turning a crash's stack into the
/// report's backtrace.
fn install_with(dir: PathBuf, stack_text: fn(&Stack) -> String) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let kind = classify(thread.name());
        // A panic raised inside std's backtrace code holds its lock, and a
        // capture of the hook's own would wait for it forever.
        let inside_backtrace = panics::in_backtrace();
        let stack = (!inside_backtrace).then(Stack::capture_unbudgeted);
        let entry = PanicEntry {
            time: crate::logging::file_log::timestamp(),
            thread: thread.name().unwrap_or("unnamed").to_owned(),
            location: info
                .location()
                .map_or_else(|| "unknown".to_owned(), |at| at.to_string()),
            message: panic_message(info),
            kind,
        };
        let earlier = remember(entry.clone());
        if kind == Kind::Crash {
            // Only a crash is worth a symbol resolution on the panicking
            // thread: the report is the only place its stack survives. A
            // recovered panic leaves its stack to the log file's writer.
            let backtrace = stack
                .as_ref()
                .map_or_else(|| BACKTRACE_UNAVAILABLE.to_owned(), stack_text);
            write_report(&dir, &entry, &backtrace, &earlier);
        }
        if inside_backtrace {
            // The default hook prints a backtrace under the lock that this
            // thread holds, so it would wait for itself. Its message line
            // is all that is left to print.
            torchsnap_base::best_effort::discard(
                writeln!(
                    std::io::stderr().lock(),
                    "panic inside backtrace code: {} ({})",
                    entry.message,
                    entry.location
                ),
                "a panic hook has nowhere to report a failed write",
            );
        } else {
            previous(info);
        }
        crate::logging::log::panic_record(&entry.message, &entry.location, stack.as_ref());
        if kind == Kind::Crash {
            crate::logging::log::flush_for_crash();
        }
    }));
}

/// [`install`] for the app's log directory, where the console looks for
/// the report. Without a resolvable home directory there is nowhere to
/// write, which is logged and leaves the default panic behaviour.
pub fn install_in_log_dir(identifier: &str) {
    match torchsnap_base::app_dirs::AppDirs::resolve(identifier) {
        Ok(dirs) => install(dirs.log_dir),
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not set up crash.log: {error:#}")
        }
    }
}

#[cfg(test)]
#[path = "crash_tests.rs"]
mod tests;
