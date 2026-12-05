// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn only_the_runtimes_workers_and_the_image_pool_count_as_runtime_threads() {
    assert!(is_runtime_thread(Some("torchsnap-core")));
    assert!(is_runtime_thread(Some("torchsnap-default-runtime")));
    assert!(is_runtime_thread(Some(IMAGE_DECODE_THREAD)));
    for other in [Some("main"), Some("settings-dispatch"), Some(""), None] {
        assert!(!is_runtime_thread(other), "{other:?}");
    }
}

#[test]
fn the_default_runtime_names_its_threads_as_the_constant_says() {
    // `block_on` runs on this thread; a spawned task runs on a worker.
    let worker = block_on(async {
        spawn(async { std::thread::current().name().map(str::to_owned) })
            .await
            .expect("the task does not panic")
    });
    assert!(is_runtime_thread(worker.as_deref()), "{worker:?}");
}

#[test]
fn a_spawned_task_is_polled_inside_a_recovery_scope_across_an_await() {
    let in_scope = block_on(async {
        spawn(async {
            let before = crate::panics::is_recovering();
            tokio::task::yield_now().await;
            (before, crate::panics::is_recovering())
        })
        .await
        .expect("the task does not panic")
    });
    assert_eq!(in_scope, (true, true));
    assert!(
        !crate::panics::is_recovering(),
        "the scope ended with the poll"
    );
}

#[test]
fn a_blocking_job_runs_inside_a_recovery_scope() {
    let in_scope = block_on(async {
        spawn_blocking(crate::panics::is_recovering)
            .await
            .expect("the job does not panic")
    });
    assert!(in_scope);
}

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
