// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::AtomicUsize;

use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn posted_closures_run_on_the_foreground_in_order(cx: &mut TestAppContext) {
    let main_thread = cx.update(MainThread::start);
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    for index in 0..3 {
        let order = order.clone();
        main_thread.post(move |_| {
            order.lock().expect("no panics while held").push(index);
        });
    }
    cx.run_until_parked();
    assert_eq!(*order.lock().expect("no panics while held"), [0, 1, 2]);
}

#[gpui::test]
fn ask_off_the_main_thread_returns_the_closures_answer(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let asker = std::thread::spawn(move || main_thread.ask(|_| 42));
    assert!(cx.update(|cx| recorder.run_next(cx)));
    assert_eq!(asker.join().expect("the asker did not panic"), Ok(42));
}

/// Whether `main_thread` counts the calling thread as its foreground,
/// asked from another thread. The scope lends the queue instead of
/// moving a clone there: dropping the last sender on a foreign thread
/// would wake the foreground's drain task from it, which the test
/// scheduler rejects.
fn is_current_elsewhere(main_thread: &MainThread) -> bool {
    std::thread::scope(|scope| {
        scope
            .spawn(|| main_thread.is_current())
            .join()
            .expect("the probe did not panic")
    })
}

#[gpui::test]
fn a_queue_started_on_the_foreground_reports_it_as_current(cx: &mut TestAppContext) {
    let main_thread = cx.update(MainThread::start);
    assert!(main_thread.is_current());
    assert!(!is_current_elsewhere(&main_thread));

    let from_a_foreground_task = Arc::new(AtomicBool::new(false));
    let seen = from_a_foreground_task.clone();
    let probe = main_thread.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| seen.store(probe.is_current(), Ordering::SeqCst))
            .detach();
    });
    cx.run_until_parked();
    assert!(from_a_foreground_task.load(Ordering::SeqCst));
}

#[gpui::test]
fn ask_on_the_foreground_fails_at_once_instead_of_waiting_for_itself(cx: &mut TestAppContext) {
    let main_thread = cx
        .update(MainThread::start)
        .with_timeout(Duration::from_millis(500));
    assert_eq!(main_thread.ask(|_| ()), Err(BridgeError::OnMainThread));
}

#[gpui::test]
fn each_queue_knows_the_thread_it_was_created_on(_cx: &mut TestAppContext) {
    let (here, _recorder_here) = MainThread::recording();
    let (there, creator_sees_it) = std::thread::spawn(|| {
        let (there, _recorder) = MainThread::recording();
        let creator_sees_it = there.is_current();
        (there, creator_sees_it)
    })
    .join()
    .expect("the creator did not panic");

    assert!(here.is_current());
    assert!(!there.is_current());
    assert!(creator_sees_it);
    assert!(!is_current_elsewhere(&here));
}

#[gpui::test]
fn ask_on_the_main_thread_is_refused_without_queueing(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    assert_eq!(main_thread.ask(|_| ()), Err(BridgeError::OnMainThread));
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
}

#[gpui::test]
fn a_timed_out_ask_cancels_its_closure(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let main_thread = main_thread.with_timeout(Duration::from_millis(20));
    let ran = Arc::new(AtomicUsize::new(0));
    let counted = ran.clone();
    let answer = std::thread::spawn(move || {
        main_thread.ask(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        })
    })
    .join()
    .expect("the asker did not panic");
    assert_eq!(answer, Err(BridgeError::TimedOut));

    // The foreground reaches the closure only after the timeout.
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    assert_eq!(ran.load(Ordering::SeqCst), 0, "the closure was skipped");
}

/// The outcome of an `ask` that timed out is unknown to its caller: a
/// closure the foreground had already started runs to its end.
///
/// The closure runs on the test's thread and waits for a release that
/// only the asker sends, after its `ask` has given up, so the order of
/// the steps comes from the channels. What stays is the start of the
/// closure before the timeout; the timeout is long against the
/// microseconds the foreground needs, and a closure that was skipped
/// instead fails the test at the assertion on `finished`.
#[gpui::test]
fn a_closure_that_started_before_the_timeout_runs_to_its_end(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let main_thread = main_thread.with_timeout(Duration::from_millis(500));
    let (release, released) = std_mpsc::channel::<()>();
    let finished = Arc::new(AtomicBool::new(false));
    let done = finished.clone();
    let asker = std::thread::spawn(move || {
        let answer = main_thread.ask(move |_| {
            // Holds the closure open until the asker has given up.
            #[expect(
                clippy::disallowed_methods,
                reason = "the closure waits for the asker to time out; the bound only stops a broken test"
            )]
            let released = released.recv_timeout(Duration::from_secs(10));
            released.expect("the asker released the closure");
            done.store(true, Ordering::SeqCst);
        });
        release.send(()).expect("the closure waits");
        answer
    });

    assert!(cx.update(|cx| recorder.run_next(cx)));

    assert_eq!(
        asker.join().expect("the asker did not panic"),
        Err(BridgeError::TimedOut)
    );
    assert!(
        finished.load(Ordering::SeqCst),
        "the closure ran to its end"
    );
}

#[gpui::test]
fn while_closing_ask_fails_at_once_and_post_drops_its_closure(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    main_thread.clone().begin_closing();
    assert!(main_thread.is_closing());

    main_thread.post(|_| {});
    let asker = main_thread.clone();
    let answer = std::thread::spawn(move || asker.ask(|_| ()))
        .join()
        .expect("the asker did not panic");

    assert_eq!(answer, Err(BridgeError::ShuttingDown));
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    assert_eq!(recorder.received(), 0);
}

#[gpui::test]
fn ask_after_the_foreground_is_gone_reports_shutting_down(cx: &mut TestAppContext) {
    let (main_thread, recorder) = MainThread::recording();
    drop(recorder);
    let answer = std::thread::spawn(move || main_thread.ask(|_| ()))
        .join()
        .expect("the asker did not panic");
    assert_eq!(answer, Err(BridgeError::ShuttingDown));
    cx.run_until_parked();
}

#[gpui::test]
fn a_deferred_ask_answers_with_a_reply_sent_on_a_later_turn(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let asker = std::thread::spawn(move || {
        main_thread.ask_deferred(|cx, reply| {
            cx.spawn(async move |_| reply.send(42)).detach();
        })
    });
    assert!(cx.update(|cx| recorder.run_next(cx)));
    cx.run_until_parked();
    assert_eq!(asker.join().expect("the asker did not panic"), Ok(42));
}

/// Takes the reply out of the closure and keeps it for the test, which
/// decides when, or whether, it is sent.
type KeptReply = Arc<std::sync::Mutex<Option<Reply<i32>>>>;

#[gpui::test]
fn a_deferred_ask_whose_reply_comes_after_the_timeout_times_out(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let main_thread = main_thread.with_timeout(Duration::from_millis(20));
    let kept = KeptReply::default();
    let keep = kept.clone();
    let asker = std::thread::spawn(move || {
        main_thread.ask_deferred(move |_, reply| {
            *keep.lock().expect("no panics while held") = Some(reply);
        })
    });
    assert!(cx.update(|cx| recorder.run_next(cx)));
    assert_eq!(
        asker.join().expect("the asker did not panic"),
        Err(BridgeError::TimedOut)
    );

    // A late reply finds nobody waiting and goes nowhere.
    let reply = kept.lock().expect("no panics while held").take();
    reply.expect("the closure kept its reply").send(42);
}

#[gpui::test]
fn an_ask_with_a_limit_of_its_own_outlasts_the_queues_timeout(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    // With no time at all every ask by the queue's own timeout fails.
    let main_thread = main_thread.with_timeout(Duration::ZERO);
    let asker = std::thread::spawn(move || {
        main_thread.ask_deferred_within(Duration::from_secs(10), |cx, reply| {
            cx.spawn(async move |_| reply.send(42)).detach();
        })
    });
    assert!(cx.update(|cx| recorder.run_next(cx)));
    cx.run_until_parked();
    assert_eq!(asker.join().expect("the asker did not panic"), Ok(42));
}

#[gpui::test]
fn an_ask_with_a_limit_of_its_own_gives_up_at_it(_cx: &mut TestAppContext) {
    let (main_thread, _recorder) = MainThread::recording();
    let asker = std::thread::spawn(move || {
        main_thread.ask_deferred_within(Duration::from_millis(20), |_, reply| reply.send(42))
    });
    assert_eq!(
        asker.join().expect("the asker did not panic"),
        Err(BridgeError::TimedOut)
    );
}

#[gpui::test]
fn a_deferred_ask_whose_reply_is_dropped_unsent_reports_shutting_down(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let asker =
        std::thread::spawn(move || main_thread.ask_deferred(|_, reply: Reply<i32>| drop(reply)));
    assert!(cx.update(|cx| recorder.run_next(cx)));
    assert_eq!(
        asker.join().expect("the asker did not panic"),
        Err(BridgeError::ShuttingDown)
    );
}

#[gpui::test]
fn the_recorder_counts_what_reached_it(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    main_thread.post(|_| {});
    main_thread.post(|_| {});
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 2);
    assert_eq!(recorder.received(), 2);
}
