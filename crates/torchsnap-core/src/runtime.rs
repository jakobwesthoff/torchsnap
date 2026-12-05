// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Process-wide tokio runtime handle
//
// Host code reaches the async runtime from places that have no
// runtime context: synchronous constructors, the main thread, plain
// threads. A handle installed once per process serves all of them,
// so no constructor has to carry one.
//
// A binary that owns a runtime installs its handle with `init`. When
// none was installed, the first use builds a default multi-thread
// runtime, which is what tests and tools without a runtime of their
// own get.
// =========================================================

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::{Builder, Handle, Runtime};
use tokio::task::JoinHandle;

static INSTALLED: OnceLock<Handle> = OnceLock::new();
static DEFAULT: OnceLock<Runtime> = OnceLock::new();

/// Install the runtime every later call of this module uses. Only the
/// first call has an effect, and it has to come before the first use,
/// since a use without an installed handle starts the default runtime.
pub fn init(handle: Handle) {
    crate::best_effort::discard(INSTALLED.set(handle), "only the first value is kept");
}

/// The installed handle, or the default runtime's.
pub fn handle() -> Handle {
    if let Some(handle) = INSTALLED.get() {
        return handle.clone();
    }
    DEFAULT
        .get_or_init(|| {
            Builder::new_multi_thread()
                .enable_all()
                .thread_name("torchsnap-default-runtime")
                .build()
                .expect("a default tokio runtime can be built")
        })
        .handle()
        .clone()
}

/// Spawn a future on the runtime.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(future)
}

/// Run blocking work on the runtime's blocking pool.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(work)
}

/// Run a future to completion from synchronous code. Must not be
/// called from inside an async task, where tokio panics.
pub fn block_on<F: Future>(future: F) -> F::Output {
    handle().block_on(future)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_on_works_without_an_installed_runtime() {
        assert_eq!(block_on(async { 21 * 2 }), 42);
    }

    #[test]
    fn spawn_runs_the_future_on_the_runtime() {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(async move {
            tx.send("ran").expect("receiver is waiting");
        });
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(5)),
            Ok("ran")
        );
    }

    #[test]
    fn spawn_blocking_returns_the_result_through_the_join_handle() {
        let result = block_on(async { spawn_blocking(|| 7).await.expect("task not panicked") });
        assert_eq!(result, 7);
    }

    #[test]
    fn handle_is_usable_from_a_plain_thread() {
        let joined = std::thread::spawn(|| block_on(async { "from a thread" }))
            .join()
            .expect("thread not panicked");
        assert_eq!(joined, "from a thread");
    }
}
