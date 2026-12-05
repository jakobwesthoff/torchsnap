// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Async Logging Channel
//
// Non-blocking log transport from producers to the logging
// task. Producers (gadget host imports, bridge, runtime) send
// log items via `LogSender::send()` which never blocks —
// if the bounded channel is full, the item is dropped and a
// counter is incremented.
//
// The logging task is a single async task that:
//   1. Receives items from the mpsc channel
//   2. Assigns monotonic sequence numbers
//   3. Pushes into the ring buffer storage
//   4. Broadcasts to live subscribers (devtools console)
//
// Architecture:
//   LogSender (cloneable, any thread)
//     │ try_send (bounded mpsc)
//     ▼
//   Logging Task (single async task)
//     ├── seq assignment
//     ├── RingBufferStorage::push
//     └── broadcast::Sender::send
// =========================================================

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{broadcast, mpsc};

use super::spans::SpanRegistry;
use super::storage::{LogStorage, RingBufferStorage};
use super::{BROADCAST_CAPACITY, CHANNEL_CAPACITY, DEFAULT_RING_BUFFER_CAPACITY, LogItem};

// =========================================================
// LogSender
// =========================================================

/// Cheaply cloneable handle for sending log items without
/// blocking. Held inside `LogContext`, `Logger`, and any
/// host code that needs to emit log items directly.
///
/// If the bounded channel is full, `send()` drops the item
/// and increments a counter. A consumer can query the
/// dropped count to display a warning.
#[derive(Clone)]
pub struct LogSender {
    tx: mpsc::Sender<LogItem>,
    dropped: Arc<AtomicU64>,
}

impl LogSender {
    /// Send a log item to the logging task. Never blocks.
    ///
    /// If the channel is full the item is silently dropped
    /// and the dropped counter is incremented.
    pub fn send(&self, item: LogItem) {
        if self.tx.try_send(item).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Number of items dropped due to channel backpressure
    /// since the logging system was started.
    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Discarding `LogSender` for tests. The receiver is
    /// leaked so the channel stays open for the test's
    /// lifetime — closing it would make every `send` fail
    /// and pollute the dropped counter.
    #[cfg(test)]
    pub fn test_sender() -> Self {
        let (tx, rx) = mpsc::channel::<LogItem>(CHANNEL_CAPACITY);
        Box::leak(Box::new(rx));
        Self {
            tx,
            dropped: Arc::new(AtomicU64::new(0)),
        }
    }
}

// =========================================================
// LogContext — producer-side handle
// =========================================================

/// Producer-side handle to the logging system.
///
/// Bundles exactly what a code path needs in order to emit
/// log items and start spans — `LogSender` plus the shared
/// `SpanRegistry`. Cheap to clone (each field is itself an
/// `Arc`-backed handle); pass by value at constructor
/// boundaries and store directly.
///
/// Consumers that need storage queries or broadcast
/// subscriptions (the devtools log commands) keep using
/// `Arc<LoggingSystem>` directly. Those are receiver-side
/// concerns and intentionally not part of this handle, so
/// producer code cannot reach for them by accident.
#[derive(Clone)]
pub struct LogContext {
    pub sender: LogSender,
    pub span_registry: Arc<SpanRegistry>,
    /// The console collector's handle, which the gadget runtime
    /// writes its records through. The old sender and registry stay
    /// for the Tauri host's console until it is removed.
    pub console: crate::console::Log,
}

impl LogContext {
    /// The same context writing its console records through `console`.
    #[must_use]
    pub fn with_console(self, console: crate::console::Log) -> Self {
        Self { console, ..self }
    }

    /// Build a `Logger` bound to a specific `LogSource`.
    /// Convenience over calling `Logger::new` with the three
    /// parts inline at every call site.
    pub fn logger(&self, source: super::LogSource) -> super::spans::Logger {
        super::spans::Logger::new(self.sender.clone(), Arc::clone(&self.span_registry), source)
    }

    /// Build a `LogContext` with a discarding sender and a
    /// fresh registry. For tests that don't read the log
    /// stream back.
    #[cfg(test)]
    pub fn test_context() -> Self {
        Self {
            sender: LogSender::test_sender(),
            span_registry: Arc::new(SpanRegistry::new()),
            console: crate::console::Collector::new(false).log(),
        }
    }

    /// A test context whose console collector is on, and the
    /// collector to read the records back from.
    #[cfg(test)]
    pub fn test_context_collecting() -> (Self, crate::console::Collector) {
        let collector = crate::console::Collector::new(true);
        (
            Self::test_context().with_console(collector.log()),
            collector,
        )
    }
}

// =========================================================
// LoggingSystem
// =========================================================

/// Central logging coordinator. Created once during app
/// `setup()`, before any gadgets are loaded.
///
/// Owns the ring buffer storage (behind a Mutex for Tauri
/// command access), the broadcast sender for live
/// subscribers, and the shared `SpanRegistry`. The async
/// logging task runs for the lifetime of the app.
///
/// Producer-side code does not consume `LoggingSystem`
/// directly — see `LogContext` for the producer-side handle.
pub struct LoggingSystem {
    sender: LogSender,
    storage: Arc<Mutex<Box<dyn LogStorage>>>,
    broadcast_tx: broadcast::Sender<LogItem>,
    span_registry: Arc<SpanRegistry>,
}

impl LoggingSystem {
    /// Start the logging system, spawning the background
    /// logging task onto the tokio runtime.
    ///
    /// The logging task runs until the sender side of the mpsc
    /// channel is dropped (i.e., all `LogSender` clones are
    /// gone), which happens naturally at app shutdown.
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<LogItem>(CHANNEL_CAPACITY);
        let dropped = Arc::new(AtomicU64::new(0));
        let storage: Arc<Mutex<Box<dyn LogStorage>>> = Arc::new(Mutex::new(Box::new(
            RingBufferStorage::new(DEFAULT_RING_BUFFER_CAPACITY),
        )));
        let (broadcast_tx, _) = broadcast::channel::<LogItem>(BROADCAST_CAPACITY);

        let task_storage = Arc::clone(&storage);
        let task_broadcast = broadcast_tx.clone();

        // Spawn through the host runtime rather than `tokio::spawn`,
        // because the logging system starts before any tokio runtime
        // context exists on the current thread.
        crate::runtime::spawn(logging_task(rx, task_storage, task_broadcast));

        Self {
            sender: LogSender { tx, dropped },
            storage,
            broadcast_tx,
            span_registry: Arc::new(SpanRegistry::new()),
        }
    }

    /// Get a cloneable sender for producing log items.
    pub fn sender(&self) -> LogSender {
        self.sender.clone()
    }

    /// Shared span registry. The same `Arc` is handed out to
    /// every consumer so span ids are unique process-wide.
    pub fn span_registry(&self) -> &Arc<SpanRegistry> {
        &self.span_registry
    }

    /// Producer-side handle bundling `LogSender` plus the
    /// shared `SpanRegistry`. Threaded into orchestrators
    /// (`WasmGadgetBridge`, `CachedComponent`) and on into
    /// `WasmRuntime::instantiate` and `GadgetState::new`.
    pub fn context(&self) -> LogContext {
        LogContext {
            sender: self.sender.clone(),
            span_registry: Arc::clone(&self.span_registry),
            // Off: the Tauri host's console reads this system. A host
            // that collects through the new console swaps its own
            // handle in with `with_console`.
            console: crate::console::Collector::new(false).log(),
        }
    }

    /// Subscribe to live log items. Returns a broadcast
    /// receiver that yields each item as it is stored.
    ///
    /// If the subscriber falls behind by more than
    /// `BROADCAST_CAPACITY` items, it will receive
    /// `RecvError::Lagged(n)` and can catch up via
    /// `storage().entries_after()`.
    pub fn subscribe(&self) -> broadcast::Receiver<LogItem> {
        self.broadcast_tx.subscribe()
    }

    /// Access the underlying storage for queries (history,
    /// stats, clear). The caller must lock the mutex.
    pub fn storage(&self) -> &Arc<Mutex<Box<dyn LogStorage>>> {
        &self.storage
    }

    /// Number of items dropped due to channel backpressure.
    pub fn dropped_count(&self) -> u64 {
        self.sender.dropped_count()
    }
}

// =========================================================
// Logging Task
// =========================================================

/// Background task that drains the mpsc channel, assigns
/// sequence numbers, stores items, and broadcasts them.
async fn logging_task(
    mut rx: mpsc::Receiver<LogItem>,
    storage: Arc<Mutex<Box<dyn LogStorage>>>,
    broadcast_tx: broadcast::Sender<LogItem>,
) {
    let mut seq_counter: u64 = 0;

    while let Some(mut item) = rx.recv().await {
        seq_counter += 1;
        item.seq = seq_counter;

        // Store the item in the ring buffer.
        {
            let mut store = storage.lock().expect("logging storage not poisoned");
            store.push(item.clone());
        }

        // Broadcast to live subscribers. Ignore errors — they
        // occur when no subscribers are connected, which is
        // normal (devtools window may not be open).
        crate::best_effort::discard(broadcast_tx.send(item), "the receiver may be gone");
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "channel_tests.rs"]
mod tests;
