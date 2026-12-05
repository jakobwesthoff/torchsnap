// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A capturing logger for the tests of this crate.
//!
//! Tests run in parallel threads of one process and a process has one
//! logger, so every test that reads records installs the same logger
//! and then reads only the records of the thread that ran the code
//! under test. The logger keeps the records of this crate and nothing
//! else: wasmtime and cranelift emit trace records by the million while
//! a wasm test compiles a component, and capturing those stalls the
//! whole suite.

use std::sync::{Mutex, Once};
use std::thread::{self, ThreadId};

/// One record the logger saw.
#[derive(Debug, Clone)]
pub(crate) struct Captured {
    pub level: log::Level,
    pub target: String,
    pub message: String,
    thread: ThreadId,
}

static CAPTURED: Mutex<Vec<Captured>> = Mutex::new(Vec::new());

struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("torchsnap_core")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        CAPTURED
            .lock()
            .expect("capture list not poisoned")
            .push(Captured {
                level: record.level(),
                target: record.target().to_owned(),
                message: record.args().to_string(),
                thread: thread::current().id(),
            });
    }

    fn flush(&self) {}
}

/// Installs the logger once per test binary. The level stops at `Debug`
/// so the best-effort steps that log there are visible.
pub(crate) fn install() {
    static LOGGER: CapturingLogger = CapturingLogger;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&LOGGER).expect("no other logger in the core test binary");
        log::set_max_level(log::LevelFilter::Debug);
    });
}

/// The records `thread` logged so far, in order.
pub(crate) fn records_of(thread: ThreadId) -> Vec<Captured> {
    CAPTURED
        .lock()
        .expect("capture list not poisoned")
        .iter()
        .filter(|record| record.thread == thread)
        .cloned()
        .collect()
}

/// Runs `body` and returns the records the calling thread logged
/// while it ran.
pub(crate) fn capture(body: impl FnOnce()) -> Vec<Captured> {
    install();
    let thread = thread::current().id();
    let before = records_of(thread).len();
    body();
    records_of(thread).split_off(before)
}
