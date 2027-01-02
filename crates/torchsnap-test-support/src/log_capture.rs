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
    /// The `thread` key-values of the record, the console threads it
    /// belongs to.
    pub threads: Vec<String>,
    /// Every other key-value of the record, in the order it was written.
    pub fields: Vec<(String, String)>,
    thread: ThreadId,
}

static CAPTURED: Mutex<Vec<Captured>> = Mutex::new(Vec::new());

struct CapturingLogger;

/// Reads the `gadget` key-value, the key `torchsnap_base::console::GADGET_KEY`
/// names, and the `thread` key-values, the key `THREAD_KEY` names.
#[derive(Default)]
struct Keys {
    gadget: Option<String>,
    threads: Vec<String>,
    fields: Vec<(String, String)>,
}

impl<'kvs> log::kv::VisitSource<'kvs> for Keys {
    fn visit_pair(
        &mut self,
        key: log::kv::Key<'kvs>,
        value: log::kv::Value<'kvs>,
    ) -> Result<(), log::kv::Error> {
        match key.as_str() {
            "gadget" => self.gadget = Some(value.to_string()),
            "thread" => self.threads.push(value.to_string()),
            name => self.fields.push((name.to_owned(), value.to_string())),
        }
        Ok(())
    }
}

fn keys_of(record: &log::Record) -> Keys {
    let mut found = Keys::default();
    record
        .key_values()
        .visit(&mut found)
        .expect("the key-values of a record in a test visit without error");
    found
}

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("torchsnap_")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let keys = keys_of(record);
        CAPTURED
            .lock()
            .expect("capture list not poisoned")
            .push(Captured {
                level: record.level(),
                target: record.target().to_owned(),
                message: record.args().to_string(),
                gadget: keys.gadget,
                threads: keys.threads,
                fields: keys.fields,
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
