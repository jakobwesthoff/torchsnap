// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;

#[test]
fn the_pool_of_the_app_is_core_s() {
    assert!(matches!(AppPool::core().0, BlockingPool::Core));
}

#[gpui::test]
async fn the_installed_pool_is_the_one_read(cx: &mut TestAppContext) {
    // A job on GPUI's test executor waits for the executor, and a job on a
    // pool that loses jobs or holds them never runs by itself.
    cx.update(|cx| cx.set_global(AppPool::test_executor()));
    let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    let task = cx.update(|cx| {
        AppPool::of(cx).run(cx, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
    });
    assert!(
        !ran.load(std::sync::atomic::Ordering::SeqCst),
        "the executor has not run it yet"
    );

    assert_eq!(task.await, Ok(()));
    assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
}

#[gpui::test]
#[should_panic(expected = "AppPool")]
fn reading_the_pool_before_it_is_installed_fails(cx: &mut TestAppContext) {
    cx.update(|cx| AppPool::of(cx));
}
