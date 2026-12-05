// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panic hook and `crash.log`.
//!
//! A panic writes `<app data dir>/crash.log`, one report for the last
//! crash. It is a plain text file that a person can attach to a bug
//! report. The console shows a note about it the next time it opens
//! (LG1 design 8.5, owned by the console package), and only while the
//! console setting is on: the file itself is written regardless, as it
//! never leaves the machine.
//!
//! Format, one `key: value` per line, then the backtrace:
//!
//! ```text
//! Torchsnap 0.16.0 crashed
//! time: 2026-11-15T23:10:04+01:00
//! thread: main
//! location: crates/torchsnap-app/src/start.rs:97:9
//! message: first line of the panic message
//! more lines of the message, if any
//!
//! backtrace:
//! ...
//! ```
//!
//! The console adapter reads the `message:` line for its note, so the
//! keys keep their names.

use std::backtrace::Backtrace;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};

/// The crash report of the last panic: `<dir>/crash.log`.
pub fn crash_file(dir: &Path) -> PathBuf {
    dir.join("crash.log")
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
}

impl Report<'_> {
    fn render(&self) -> String {
        format!(
            "Torchsnap {} crashed\ntime: {}\nthread: {}\nlocation: {}\nmessage: {}\n\nbacktrace:\n{}\n",
            self.version, self.time, self.thread, self.location, self.message, self.backtrace
        )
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

/// Writes the report of `info` into `dir`. The hook cannot report a
/// failure anywhere (a panic inside a panic hook aborts), and the default
/// hook has already put the message on stderr, so errors are dropped.
fn write_report(dir: &Path, info: &PanicHookInfo<'_>) {
    let thread = std::thread::current();
    let location = info
        .location()
        .map_or_else(|| "unknown".to_owned(), |at| at.to_string());
    let report = Report {
        version: env!("CARGO_PKG_VERSION"),
        time: &chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        thread: thread.name().unwrap_or("unnamed"),
        location: &location,
        message: &panic_message(info),
        // Forced: the report is the only place the stack survives, and
        // `RUST_BACKTRACE` is unset in a launched app.
        backtrace: &Backtrace::force_capture().to_string(),
    };
    // A panic hook has nowhere to report a failed write.
    torchsnap_core::best_effort::discard(
        std::fs::create_dir_all(dir),
        "a panic hook has nowhere to report a failed write",
    );
    torchsnap_core::best_effort::discard(
        std::fs::write(crash_file(dir), report.render()),
        "a panic hook has nowhere to report a failed write",
    );
}

/// Installs the panic hook that writes the crash report into `dir`. The
/// hook that was installed before keeps running, so the message still
/// reaches stderr. A panic is also logged as an error for the console.
pub fn install(dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_report(&dir, info);
        previous(info);
        log::error!(
            "panic: {} ({})",
            panic_message(info),
            info.location()
                .map_or_else(|| "unknown".to_owned(), |at| at.to_string())
        );
        crate::log::flush_for_crash();
    }));
}

/// [`install`] for the app's own data directory. Without a resolvable
/// home directory there is nowhere to write, which is logged and leaves
/// the default panic behaviour.
pub fn install_in_app_data(identifier: &str) {
    match torchsnap_core::app_dirs::AppDirs::resolve(identifier) {
        Ok(dirs) => install(dirs.app_data_dir),
        Err(error) => log::warn!("crash.log cannot be written: {error:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crash_file_is_crash_log_in_the_directory() {
        assert_eq!(
            crash_file(Path::new("/data/app.torchsnap")),
            Path::new("/data/app.torchsnap/crash.log")
        );
    }

    #[test]
    fn a_report_has_the_documented_keys_in_order() {
        let report = Report {
            version: "0.16.0",
            time: "2026-11-15T23:10:04+01:00",
            thread: "main",
            location: "src/start.rs:97:9",
            message: "first\nsecond",
            backtrace: "frame 0",
        }
        .render();

        assert_eq!(
            report,
            "Torchsnap 0.16.0 crashed\n\
             time: 2026-11-15T23:10:04+01:00\n\
             thread: main\n\
             location: src/start.rs:97:9\n\
             message: first\nsecond\n\
             \n\
             backtrace:\n\
             frame 0\n"
        );
    }
}
