// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads the records this crate logs, per test thread, so a test can
//! assert that a swallowed error left a trace.

use std::cell::RefCell;

/// A record of the `log` crate with the parts a test compares.
#[derive(Debug, Clone)]
pub(crate) struct Captured {
    pub level: log::Level,
    pub message: String,
}

thread_local! {
    static CAPTURED: RefCell<Vec<Captured>> = const { RefCell::new(Vec::new()) };
}

/// Keeps the crate's own records per thread, so parallel tests read only
/// what their own thread logged.
struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("torchsnap_platform")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        CAPTURED.with(|captured| {
            captured.borrow_mut().push(Captured {
                level: record.level(),
                message: record.args().to_string(),
            });
        });
    }

    fn flush(&self) {}
}

/// The records this thread logged while `run` ran.
pub(crate) fn logged_during(run: impl FnOnce()) -> Vec<Captured> {
    static LOGGER: CapturingLogger = CapturingLogger;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        log::set_logger(&LOGGER).expect("no other logger in the platform's test binary");
        log::set_max_level(log::LevelFilter::Debug);
    });
    CAPTURED.with(|captured| captured.borrow_mut().clear());
    run();
    CAPTURED.with(|captured| captured.borrow_mut().drain(..).collect())
}
