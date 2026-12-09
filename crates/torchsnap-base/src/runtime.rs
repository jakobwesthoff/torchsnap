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

/// The thread name the app gives the workers and the blocking pool of the
/// runtime it installs with [`init`].
pub const APP_RUNTIME_THREAD: &str = "torchsnap-core";

/// The thread name of the workers of the runtime that [`handle`] starts
/// when none was installed.
pub const DEFAULT_RUNTIME_THREAD: &str = "torchsnap-default-runtime";

/// The thread name of the workers of the image pool in
/// `torchsnap-gadget-services`.
pub const IMAGE_DECODE_THREAD: &str = "torchsnap-image-decode";

/// Whether a thread of this name belongs to one of the runtimes or the
/// image pool.
/// Tokio catches the panics of the tasks on these threads, so the panic
/// hook treats them as recovered.
pub fn is_runtime_thread(name: Option<&str>) -> bool {
    matches!(
        name,
        Some(APP_RUNTIME_THREAD | DEFAULT_RUNTIME_THREAD | IMAGE_DECODE_THREAD)
    )
}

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
                .thread_name(DEFAULT_RUNTIME_THREAD)
                .build()
                .expect("a default tokio runtime can be built")
        })
        .handle()
        .clone()
}

/// Spawn a future on the runtime. A panic of the task is caught by tokio and
/// counts as recovered for the panic hook.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(recovering_future(future))
}

/// `future`, each poll of which runs inside a recovery scope. Tokio catches
/// the panic of a task, so the panic hook must count it as recovered; a
/// destructor that panics while the task's panic unwinds ends the process,
/// which only the scope can tell from the thread's name (see
/// [`crate::panics`]).
async fn recovering_future<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| crate::panics::recovering(|| future.as_mut().poll(cx))).await
}

/// Run blocking work on the runtime's blocking pool.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(move || crate::panics::recovering(work))
}

/// Run a future to completion from synchronous code. Must not be
/// called from inside an async task, where tokio panics.
pub fn block_on<F: Future>(future: F) -> F::Output {
    handle().block_on(future)
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
