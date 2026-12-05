// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's logger: every `log` record of the app, ui, platform and core
//! crates and of GPUI goes to stderr. Torchsnap's own crates log from
//! `info` up, dependencies from `warn` up.
//!
//! TODO: forward records to core's console collection while the console
//! setting is on, and write `crash.log` from a panic hook (F11).

use std::io::Write as _;

use log::{Level, LevelFilter, Log, Metadata, Record};

struct StderrLogger;

static LOGGER: StderrLogger = StderrLogger;

/// The most verbose level a record from `target` is written at.
fn threshold(target: &str) -> Level {
    if target.starts_with("torchsnap") {
        Level::Info
    } else {
        Level::Warn
    }
}

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= threshold(metadata.target())
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        // A failed write to stderr has nowhere left to be reported.
        writeln!(
            std::io::stderr().lock(),
            "torchsnap {} {}: {}",
            record.level(),
            record.target(),
            record.args()
        )
        .ok();
    }

    fn flush(&self) {
        std::io::stderr().flush().ok();
    }
}

/// Installs the logger. A second call keeps the first logger.
pub fn init() {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torchsnap_crates_log_from_info_and_dependencies_from_warn() {
        assert_eq!(threshold("torchsnap_app::windows::launcher"), Level::Info);
        assert_eq!(threshold("torchsnap_core::gadget_host"), Level::Info);
        assert_eq!(threshold("gpui::window"), Level::Warn);
        assert_eq!(threshold("wasmtime"), Level::Warn);
    }
}
