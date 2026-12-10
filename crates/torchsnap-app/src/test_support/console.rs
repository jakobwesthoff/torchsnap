// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `ConsolePort` that tests feed by hand.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::channel::mpsc;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use torchsnap_base::console::{Batch, Level, Origin, Record};

use crate::ports::console::{ConsolePort, CrashNote};

#[derive(Default)]
struct State {
    enabled: bool,
    senders: Vec<mpsc::UnboundedSender<Batch>>,
    /// Sent first to every new stream, as the collector's history is.
    history: Vec<Arc<Record>>,
    crash_note: Option<CrashNote>,
    taken_notes: usize,
    seen: Vec<CrashNote>,
    clears: usize,
    /// While set, `copy_text` waits for it.
    copy_gate: Option<futures::future::Shared<futures::channel::oneshot::Receiver<()>>>,
}

pub struct FakeConsole {
    state: Mutex<State>,
    /// Streams that were handed out and not dropped yet.
    open_streams: Arc<AtomicUsize>,
}

/// Counts a stream as open for as long as it lives.
struct OpenStream(Arc<AtomicUsize>);

impl Drop for OpenStream {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FakeConsole {
    /// A console that is on.
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                enabled: true,
                ..State::default()
            }),
            open_streams: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// A console whose setting is off: no stream, no note.
    pub fn off() -> Arc<Self> {
        let fake = Self::new();
        fake.state().enabled = false;
        fake
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("no test thread panics while holding the lock")
    }

    /// A record as the collector would hold it.
    pub fn record(level: Level, gadget: Option<&str>, message: &str) -> Arc<Record> {
        let mut record = Record::new(level, Origin::Host, "test", message);
        record.gadget = gadget.map(str::to_owned);
        Arc::new(record)
    }

    /// Records every stream opened later starts with.
    pub fn hold(&self, records: Vec<Arc<Record>>) {
        self.state().history = records;
    }

    /// Sends one batch to every open stream.
    pub fn send(&self, records: Vec<Arc<Record>>, missed: u64) {
        let state = self.state();
        for sender in &state.senders {
            torchsnap_base::best_effort::discard(
                sender.unbounded_send(Batch {
                    records: records.clone(),
                    missed,
                }),
                "the receiver may be gone",
            );
        }
    }

    /// Ends every open stream, as turning the setting off does.
    pub fn stop_collecting(&self) {
        let mut state = self.state();
        state.enabled = false;
        state.senders.clear();
    }

    pub fn open_streams(&self) -> usize {
        self.open_streams.load(Ordering::SeqCst)
    }

    pub fn clears(&self) -> usize {
        self.state().clears
    }

    /// The note `take_crash_note` hands out once.
    pub fn set_crash_note(&self, note: CrashNote) {
        self.state().crash_note = Some(note);
    }

    pub fn taken_notes(&self) -> usize {
        self.state().taken_notes
    }

    pub fn seen(&self) -> Vec<CrashNote> {
        self.state().seen.clone()
    }
}

impl FakeConsole {
    /// Makes every `copy_text` and `detail_texts` wait until the returned sender fires, so a
    /// test can leave a copy pending and start another.
    pub fn hold_copies(&self) -> futures::channel::oneshot::Sender<()> {
        let (release, released) = futures::channel::oneshot::channel();
        self.state().copy_gate = Some(released.shared());
        release
    }
}

impl ConsolePort for FakeConsole {
    fn enabled(&self) -> bool {
        self.state().enabled
    }

    fn stream(&self) -> Option<BoxStream<'static, Batch>> {
        let mut state = self.state();
        if !state.enabled {
            return None;
        }
        let (sender, receiver) = mpsc::unbounded();
        if !state.history.is_empty() {
            torchsnap_base::best_effort::discard(
                sender.unbounded_send(Batch {
                    records: state.history.clone(),
                    missed: 0,
                }),
                "the receiver may be gone",
            );
        }
        state.senders.push(sender);
        self.open_streams.fetch_add(1, Ordering::SeqCst);
        let guard = OpenStream(self.open_streams.clone());
        Some(
            receiver
                .map(move |batch| {
                    let _open = &guard;
                    batch
                })
                .boxed(),
        )
    }

    fn clear(&self) {
        self.state().clears += 1;
    }

    fn take_crash_note(&self) -> BoxFuture<'static, Option<CrashNote>> {
        let mut state = self.state();
        let note = if state.enabled {
            state.crash_note.take()
        } else {
            None
        };
        if note.is_some() {
            state.taken_notes += 1;
        }
        futures::future::ready(note).boxed()
    }

    fn copy_text(&self, record: Arc<Record>) -> BoxFuture<'static, String> {
        let gate = self.state().copy_gate.clone();
        async move {
            if let Some(gate) = gate {
                // A dropped sender releases the gate as well.
                torchsnap_base::best_effort::discard(gate.await, "a dropped sender releases");
            }
            torchsnap_base::console::View::copy_record(&record)
        }
        .boxed()
    }

    fn detail_texts(&self, record: Arc<Record>) -> BoxFuture<'static, Vec<Arc<str>>> {
        let gate = self.state().copy_gate.clone();
        async move {
            if let Some(gate) = gate {
                torchsnap_base::best_effort::discard(gate.await, "a dropped sender releases");
            }
            record.details.iter().map(|detail| detail.text()).collect()
        }
        .boxed()
    }

    fn mark_crash_seen(&self, note: CrashNote) -> BoxFuture<'static, ()> {
        self.state().seen.push(note);
        futures::future::ready(()).boxed()
    }
}
