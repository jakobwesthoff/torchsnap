// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::SystemTime;

use super::*;
use crate::wasm::logging::{LogItemKind, LogLevel, LogSource};

fn test_item() -> LogItem {
    LogItem {
        seq: 0, // assigned by the logging task
        timestamp: SystemTime::now(),
        source: LogSource::Host,
        kind: LogItemKind::Message {
            level: LogLevel::Info,
            message: "test message".to_string(),
            metadata: vec![],
            span_id: None,
        },
    }
}

#[tokio::test]
async fn send_and_receive() {
    let system = LoggingSystem::start();
    let sender = system.sender();

    sender.send(test_item());
    sender.send(test_item());

    // Give the logging task time to process.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let storage = system.storage().lock().expect("lock");
    assert_eq!(storage.len(), 2);

    let items = storage.tail(10);
    assert_eq!(items[0].seq, 1);
    assert_eq!(items[1].seq, 2);
}

#[tokio::test]
async fn broadcast_delivers_to_subscriber() {
    let system = LoggingSystem::start();
    let sender = system.sender();
    let mut subscriber = system.subscribe();

    sender.send(test_item());

    let received = tokio::time::timeout(std::time::Duration::from_millis(100), subscriber.recv())
        .await
        .expect("timeout waiting for broadcast")
        .expect("broadcast recv error");

    assert_eq!(received.seq, 1);
    match &received.kind {
        LogItemKind::Message { message, .. } => assert_eq!(message, "test message"),
        other => panic!("expected Message, got {other:?}"),
    }
}

// ---------------------------------------------------------
// LogContext + LoggingSystem::context()
// ---------------------------------------------------------

#[tokio::test]
async fn log_context_logger_emits_with_provided_source() {
    let system = LoggingSystem::start();
    let ctx = system.context();

    // The logger built from a context binds to the source
    // we pass in, regardless of any other source already
    // in use elsewhere.
    let logger = ctx.logger(LogSource::Gadget("test-gadget".to_string()));
    logger.log(LogLevel::Info, "hello");

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let storage = system.storage().lock().expect("lock");
    let items = storage.tail(10);
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].source,
        LogSource::Gadget("test-gadget".to_string())
    );
    match &items[0].kind {
        LogItemKind::Message { message, level, .. } => {
            assert_eq!(message, "hello");
            assert_eq!(*level, LogLevel::Info);
        }
        other => panic!("expected Message, got {other:?}"),
    }
}

#[tokio::test]
async fn logging_system_context_shares_sender_and_registry() {
    let system = LoggingSystem::start();
    let ctx = system.context();

    // The registry handed out by `context()` must be the
    // same `Arc` the system holds — span ids would
    // otherwise collide between code paths that started
    // spans through different registries.
    assert!(Arc::ptr_eq(&ctx.span_registry, system.span_registry()));

    // Items sent through the context's sender must land
    // in the system's storage (proves the sender is wired
    // to the same logging task, not a fresh one).
    ctx.sender.send(test_item());
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    assert_eq!(system.storage().lock().expect("lock").len(), 1);
}

#[test]
fn log_context_clone_shares_underlying_state() {
    // `LogContext` is `Clone` and clones must share the
    // underlying sender + registry. This is what makes it
    // safe to thread copies through every constructor that
    // touches logging.
    let ctx = LogContext::test_context();
    let cloned = ctx.clone();

    assert!(Arc::ptr_eq(&ctx.span_registry, &cloned.span_registry));
}

#[tokio::test]
async fn dropped_count_increments() {
    // Create a system with a tiny channel to force drops.
    let (tx, rx) = mpsc::channel::<LogItem>(1);
    let dropped = Arc::new(AtomicU64::new(0));
    let storage: Arc<Mutex<Box<dyn LogStorage>>> =
        Arc::new(Mutex::new(Box::new(RingBufferStorage::new(100))));
    let (broadcast_tx, _) = broadcast::channel::<LogItem>(16);

    // Don't spawn the logging task — items stay in the
    // channel and it fills up immediately.
    let _rx = rx; // keep receiver alive

    let sender = LogSender {
        tx,
        dropped: Arc::clone(&dropped),
    };

    // Fill the channel (capacity = 1).
    sender.send(test_item());
    // This one should be dropped.
    sender.send(test_item());

    assert_eq!(sender.dropped_count(), 1);

    // Suppress unused variable warnings.
    let _ = storage;
    let _ = broadcast_tx;
}
