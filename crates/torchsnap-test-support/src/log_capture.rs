// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A capturing logger for tests.
//!
//! Tests run in parallel threads of one process and a process has one
//! logger, so every test that reads records installs the same logger
//! and then reads only the records of the thread that ran the code
//! under test. The logger keeps the records of the Torchsnap crates
//! (targets that start with `torchsnap_`) and nothing else: wasmtime and
//! cranelift emit trace records by the million while a wasm test
//! compiles a component, and capturing those stalls the whole suite.

use std::sync::{Mutex, Once};
use std::thread::{self, ThreadId};

/// One record the logger saw.
#[derive(Debug, Clone)]
pub struct Captured {
    pub level: log::Level,
    pub target: String,
    pub message: String,
    /// The `gadget` key-value of the record, the one the console shows
    /// the record at its gadget by.
    pub gadget: Option<String>,
    thread: ThreadId,
}

static CAPTURED: Mutex<Vec<Captured>> = Mutex::new(Vec::new());

struct CapturingLogger;

/// Reads the `gadget` key-value, the key
/// `torchsnap_console::GADGET_KEY` names.
struct GadgetKey(Option<String>);

impl<'kvs> log::kv::VisitSource<'kvs> for GadgetKey {
    fn visit_pair(
        &mut self,
        key: log::kv::Key<'kvs>,
        value: log::kv::Value<'kvs>,
    ) -> Result<(), log::kv::Error> {
        if key.as_str() == "gadget" {
            self.0 = Some(value.to_string());
        }
        Ok(())
    }
}

fn gadget_of(record: &log::Record) -> Option<String> {
    let mut found = GadgetKey(None);
    record
        .key_values()
        .visit(&mut found)
        .expect("the key-values of a record in a test visit without error");
    found.0
}

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("torchsnap_")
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
                gadget: gadget_of(record),
                thread: thread::current().id(),
            });
    }

    fn flush(&self) {}
}

/// Installs the logger once per test binary. The level stops at `Debug`
/// so the best-effort steps that log there are visible.
pub fn install() {
    static LOGGER: CapturingLogger = CapturingLogger;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&LOGGER).expect("no other logger in the test binary");
        log::set_max_level(log::LevelFilter::Debug);
    });
}

/// The records `thread` logged so far, in order.
pub fn records_of(thread: ThreadId) -> Vec<Captured> {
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
pub fn capture(body: impl FnOnce()) -> Vec<Captured> {
    install();
    let thread = thread::current().id();
    let before = records_of(thread).len();
    body();
    records_of(thread).split_off(before)
}
