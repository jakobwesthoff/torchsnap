// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use crate::testing::{self, Fakes};
use crate::torchsnap::host::http::{HttpMethod, HttpRequest};

use super::*;

fn get() -> HttpRequest {
    HttpRequest {
        url: "https://a.test/".to_owned(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_bytes: None,
        insecure_tls: false,
        props: Vec::new(),
    }
}

fn start() -> RequestId {
    http::start(&get()).expect("the fake starts it")
}

#[test]
fn dropping_a_request_future_that_waits_cancels_the_request_once() {
    testing::fakes();
    let id = start();
    let future = Request::<Result<HttpResponse, HttpError>>::started(id);

    drop(future);

    assert_eq!(Fakes::current().cancelled_requests(), [id]);
}

#[test]
fn a_request_future_that_delivered_its_outcome_cancels_nothing() {
    testing::fakes();
    let id = start();
    let mut future = Box::pin(Request::<Result<HttpResponse, HttpError>>::started(id));
    Fakes::current().finish_http(id, Err(HttpError::Timeout));
    deliver(id);
    let mut cx = Context::from_waker(Waker::noop());

    let polled = future.as_mut().poll(&mut cx);

    assert!(matches!(polled, Poll::Ready(Some(Err(HttpError::Timeout)))));
    drop(future);
    assert!(Fakes::current().cancelled_requests().is_empty());
}

#[test]
fn a_completion_nobody_waits_for_is_ignored() {
    testing::fakes();

    deliver(4711);

    assert!(Fakes::current().cancelled_requests().is_empty());
}

#[test]
fn a_completion_the_host_holds_no_outcome_for_resolves_to_none() {
    testing::fakes();
    let id = start();
    let mut future = Box::pin(Request::<Result<HttpResponse, HttpError>>::started(id));

    deliver(id);

    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(future.as_mut().poll(&mut cx), Poll::Ready(None)));
}

#[test]
fn a_task_waits_until_its_completion_is_delivered() {
    testing::fakes();
    let id = start();
    let seen = Rc::new(Cell::new(false));
    let flag = Rc::clone(&seen);
    spawn(Owner::Gadget, "wait".to_owned(), async move {
        let outcome = Request::<Result<HttpResponse, HttpError>>::started(id).await;
        flag.set(outcome.is_some());
        None
    });

    assert!(
        !run(Owner::Gadget, |_| {}),
        "nothing is ready after the wait began"
    );
    assert!(!seen.get());
    Fakes::current().finish_http(id, Err(HttpError::Timeout));
    deliver(id);
    run(Owner::Gadget, |_| {});

    assert!(seen.get());
}

#[test]
fn dropping_an_owner_cancels_what_its_tasks_wait_on() {
    testing::fakes();
    let id = start();
    spawn(Owner::Gadget, "wait".to_owned(), async move {
        let _ = Request::<Result<HttpResponse, HttpError>>::started(id).await;
        None
    });
    run(Owner::Gadget, |_| {});

    drop_owner(Owner::Gadget);

    assert_eq!(Fakes::current().cancelled_requests(), [id]);
}

#[test]
fn the_round_bound_leaves_ready_tasks_and_says_so() {
    testing::fakes();
    // A task that wakes itself every poll stays ready for ever.
    spawn(Owner::Gadget, "spin".to_owned(), async {
        std::future::poll_fn(|cx| {
            cx.waker().wake_by_ref();
            Poll::<()>::Pending
        })
        .await;
        None
    });

    let more = run(Owner::Gadget, |_| {});

    assert!(more);
    drop_owner(Owner::Gadget);
    assert!(!run(Owner::Gadget, |_| {}));
}

fn waiting_task(owner: Owner, key: &str, id: RequestId) {
    spawn(owner, key.to_owned(), async move {
        let _ = Request::<Result<HttpResponse, HttpError>>::started(id).await;
        None
    });
}

#[test]
fn woken_names_the_other_owners_with_ready_tasks_and_never_the_current_one() {
    testing::fakes();
    waiting_task(Owner::Session(2), "a", start());
    waiting_task(Owner::Session(1), "b", start());
    waiting_task(Owner::Gadget, "c", start());

    assert_eq!(woken(Owner::Session(3)), (vec![1, 2], true));
    assert_eq!(woken(Owner::Gadget), (vec![1, 2], false));
    assert_eq!(woken(Owner::Session(1)), (vec![2], true));

    run(Owner::Session(1), |_| {});
    assert_eq!(
        woken(Owner::Gadget),
        (vec![2], false),
        "its queue is empty now"
    );
    drop_all_owners();
}

#[test]
fn a_task_is_ready_while_its_queue_holds_it_and_not_after_the_owner_ran() {
    testing::fakes();
    waiting_task(Owner::Session(1), "a", start());
    assert!(has_ready(Owner::Session(1)));
    assert!(!has_ready(Owner::Session(2)));
    assert!(!has_ready(Owner::Gadget));

    run(Owner::Session(1), |_| {});

    assert!(!has_ready(Owner::Session(1)));
    drop_all_owners();
}

#[test]
fn the_same_key_in_two_sessions_is_two_tasks() {
    testing::fakes();
    let (first, second) = (start(), start());
    waiting_task(Owner::Session(1), "fetch", first);
    waiting_task(Owner::Session(2), "fetch", second);
    run(Owner::Session(1), |_| {});
    run(Owner::Session(2), |_| {});

    let third = start();
    waiting_task(Owner::Session(1), "fetch", third);

    assert_eq!(
        Fakes::current().cancelled_requests(),
        [first],
        "a replace in session 1 cancels only session 1's request"
    );
    drop_all_owners();
}

#[test]
fn dropping_a_session_cancels_only_its_requests() {
    testing::fakes();
    let (mine, theirs, gadgets) = (start(), start(), start());
    waiting_task(Owner::Session(1), "a", mine);
    waiting_task(Owner::Session(2), "a", theirs);
    waiting_task(Owner::Gadget, "a", gadgets);
    for owner in [Owner::Session(1), Owner::Session(2), Owner::Gadget] {
        run(owner, |_| {});
    }

    drop_owner(Owner::Session(1));

    assert_eq!(Fakes::current().cancelled_requests(), [mine]);
    drop_all_owners();
}

#[test]
fn dropping_every_owner_cancels_what_all_of_them_wait_on() {
    testing::fakes();
    let (a, b, c) = (start(), start(), start());
    waiting_task(Owner::Session(1), "a", a);
    waiting_task(Owner::Session(2), "a", b);
    waiting_task(Owner::Gadget, "a", c);
    for owner in [Owner::Session(1), Owner::Session(2), Owner::Gadget] {
        run(owner, |_| {});
    }

    drop_all_owners();

    let mut cancelled = Fakes::current().cancelled_requests();
    cancelled.sort_unstable();
    assert_eq!(cancelled, [a, b, c]);
    assert!(!has_ready(Owner::Gadget) && !has_ready(Owner::Session(1)));
}

#[test]
fn a_task_woken_from_another_owner_waits_for_its_own_call() {
    testing::fakes();
    let ran = Rc::new(Cell::new(false));
    let gate = Rc::new(Cell::new(None::<Waker>));
    let (flag, parked) = (Rc::clone(&ran), Rc::clone(&gate));
    spawn(Owner::Session(1), "waits".to_owned(), async move {
        std::future::poll_fn(|cx| {
            if flag.get() {
                return Poll::Ready(());
            }
            parked.set(Some(cx.waker().clone()));
            Poll::Pending
        })
        .await;
        None
    });
    run(Owner::Session(1), |_| {});
    let waker = gate.take().expect("the task parked its waker");
    ran.set(true);

    // A task of the gadget scope wakes it.
    spawn(Owner::Gadget, "wakes".to_owned(), async move {
        waker.wake();
        None
    });
    run(Owner::Gadget, |_| {});

    assert_eq!(woken(Owner::Gadget), (vec![1], false));
    let mut finished = 0;
    run(Owner::Session(1), |_| finished += 1);
    assert_eq!(finished, 1, "it ran in a call for its own owner");
    drop_all_owners();
}

#[test]
fn current_owner_is_the_owner_whose_tasks_run_and_none_outside() {
    testing::fakes();
    let seen = Rc::new(Cell::new(None));
    let sink = Rc::clone(&seen);
    spawn(Owner::Session(5), "look".to_owned(), async move {
        sink.set(Some(current_owner()));
        None
    });
    assert_eq!(current_owner(), None);

    run(Owner::Session(5), |_| {});

    assert_eq!(seen.take(), Some(Some(Owner::Session(5))));
    assert_eq!(current_owner(), None);
}

#[test]
fn a_rejected_start_keeps_the_error_the_host_gave() {
    let cases = [
        (
            StartError::PermissionDenied("no grant".to_owned()),
            "request not started: not permitted: no grant",
        ),
        (
            StartError::InvalidArgument("bad url".to_owned()),
            "request not started: invalid: bad url",
        ),
        (
            StartError::Busy("too many".to_owned()),
            "request not started: the host is busy: too many",
        ),
        (
            StartError::NotInCall,
            "request not started: a request can only start from a call made for the gadget",
        ),
        (
            StartError::Other("spawn failed".to_owned()),
            "request not started: spawn failed",
        ),
    ];
    for (error, text) in cases {
        let settled: Result<u8, RequestError<String>> =
            settled(Err(Unfinished::Rejected(error.clone())));

        assert_eq!(settled, Err(RequestError::Rejected(error)));
        assert_eq!(settled.expect_err("rejected").to_string(), text);
    }
}

#[test]
fn an_outcome_the_host_kept_none_of_is_lost() {
    let lost: Result<u8, RequestError<String>> = settled(Err(Unfinished::Lost));

    assert_eq!(lost, Err(RequestError::Lost));
    assert_eq!(
        lost.expect_err("lost").to_string(),
        "the host kept no outcome for this request"
    );
}

#[test]
fn a_started_request_the_host_holds_no_outcome_for_is_lost() {
    testing::fakes();
    let id = start();
    let mut future = Box::pin(awaited::<Result<HttpResponse, HttpError>>(Ok(id)));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(
        future.as_mut().poll(&mut cx).is_pending(),
        "waits for the host"
    );
    deliver(id);

    let polled = future.as_mut().poll(&mut cx);

    assert!(
        matches!(polled, Poll::Ready(Err(Unfinished::Lost))),
        "the completion arrived and the host held nothing"
    );
}

#[test]
fn a_wire_start_error_becomes_the_sdk_error_of_the_same_case() {
    use crate::torchsnap::host::requests::StartError as Wit;
    assert_eq!(
        StartError::from(Wit::PermissionDenied("a".into())),
        StartError::PermissionDenied("a".into())
    );
    assert_eq!(
        StartError::from(Wit::InvalidArgument("b".into())),
        StartError::InvalidArgument("b".into())
    );
    assert_eq!(
        StartError::from(Wit::Busy("c".into())),
        StartError::Busy("c".into())
    );
    assert_eq!(StartError::from(Wit::NotInCall), StartError::NotInCall);
    assert_eq!(
        StartError::from(Wit::Other("d".into())),
        StartError::Other("d".into())
    );
}

#[test]
fn a_capability_error_stays_the_capability_error() {
    let failed: Result<u8, RequestError<String>> = settled(Ok(Err("boom".to_owned())));

    assert_eq!(failed, Err(RequestError::Failed("boom".to_owned())));
    assert_eq!(failed.expect_err("failed").to_string(), "boom");
}

#[test]
fn a_refused_start_never_reaches_the_executor() {
    testing::fakes();
    let mut future = Box::pin(async {
        awaited::<Slept>(Err(crate::torchsnap::host::requests::StartError::Busy(
            "too many".to_owned(),
        )))
        .await
        .map(|_| ())
    });
    let mut cx = Context::from_waker(Waker::noop());

    let polled = future.as_mut().poll(&mut cx);

    assert!(matches!(
        polled,
        Poll::Ready(Err(Unfinished::Rejected(StartError::Busy(ref why)))) if why == "too many"
    ));
}
