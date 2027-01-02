// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::{Duration, Instant};

use bindings::torchsnap::host::opener::{Host, OpenerError as Wit};

use super::super::test_support::{
    OP, assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_services::caps::OpenerCap;
use torchsnap_gadget_services::host_api::host::HostError;

fn state_with_opener(collector: &Collector, schemes: &[&str]) -> GadgetState {
    let mut state = state_with_console(collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    edit_caps(&mut state, |caps| {
        caps.opener = Some(std::sync::Arc::new(OpenerCap::from_closures(
            OpenerPermissionsDef {
                schemes: schemes.iter().map(|s| (*s).to_owned()).collect(),
                open_path: true,
                reveal_path: true,
            },
            Box::new(|_, _| Err(HostError::OpenUrl("no handler".into()))),
            Box::new(|_, _| Err(HostError::OpenPath("path refused".into()))),
            Box::new(|_, _| Err(HostError::RevealPath("reveal refused".into()))),
        )));
    });
    state
}

const CALL_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn a_failing_backend_reaches_the_gadget_as_before_and_the_host_keeps_the_chain() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &["https"]);

    let error = state
        .open_url("https://example.com".into())
        .expect("the call goes on")
        .expect_err("the backend fails");

    assert!(
        matches!(&error, Wit::Other(m) if m == "no handler"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Could not complete opener open_url: backend failure: no handler"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_path_the_backend_refuses_names_its_call() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &[]);

    state
        .open_path("/x".into())
        .expect("the call goes on")
        .expect_err("the backend fails");

    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(
        records[0].message,
        "Could not complete opener open_path: backend failure: path refused"
    );
}

#[test]
fn a_scheme_the_manifest_does_not_allow_is_denied_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &["https"]);

    let error = state
        .open_url("ftp://example.com".into())
        .expect("the call goes on")
        .expect_err("the scheme is not allowed");

    let Wit::Denied(message) = error else {
        panic!("expected Denied, got {error:?}");
    };
    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(
        records[0].message,
        format!("Could not complete opener open_url: permission denied: {message}")
    );
}

#[test]
fn a_url_that_does_not_parse_records_the_parse_error() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &["https"]);

    let error = state
        .open_url("not a url".into())
        .expect("the call goes on")
        .expect_err("the URL does not parse");

    assert!(
        matches!(&error, Wit::InvalidUrl(url) if url == "not a url"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(
        records[0].message,
        "Could not complete opener open_url: invalid URL: relative URL without a base"
    );
}

#[test]
fn a_reveal_the_backend_refuses_names_its_call() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &[]);

    state
        .reveal_path("/x".into())
        .expect("the call goes on")
        .expect_err("the backend fails");

    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(
        records[0].message,
        "Could not complete opener reveal_path: backend failure: reveal refused"
    );
}

#[test]
fn a_relative_path_reaches_the_gadget_as_a_backend_failure_without_the_path() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &[]);

    let open = state
        .open_path("SECRET/x".into())
        .expect("the call goes on")
        .expect_err("relative");
    let reveal = state
        .reveal_path("SECRET/x".into())
        .expect("the call goes on")
        .expect_err("relative");

    assert!(
        matches!(&open, Wit::InvalidPath(m) if m == "relative path"),
        "{open:?}"
    );
    assert!(
        matches!(&reveal, Wit::InvalidPath(m) if m == "relative path"),
        "{reveal:?}"
    );
    let records = failures(&collector, "gadget.cap.opener");
    assert_eq!(
        records[0].message,
        "Could not complete opener open_path: relative path"
    );
    assert_eq!(
        records[1].message,
        "Could not complete opener reveal_path: relative path"
    );
}

// =========================================================
// The limit of the wait: the call's deadline and its abort flag
// =========================================================

/// The limits the backend of `state_with_recording_opener` was given.
type Seen = std::sync::Arc<std::sync::Mutex<Vec<OpenLimit>>>;

type Backend = Box<dyn Fn(&str, &OpenLimit) -> Result<(), HostError> + Send + Sync>;

/// A state whose opener allows everything and whose every backend call
/// records the limit it got and answers `outcome` at once.
fn state_with_recording_opener(
    collector: &Collector,
    outcome: fn() -> Result<(), HostError>,
) -> (GadgetState, Seen) {
    let mut state = state_with_console(collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    let seen = Seen::default();
    let recording = |seen: &Seen| -> Backend {
        let seen = std::sync::Arc::clone(seen);
        Box::new(move |_, limit| {
            seen.lock()
                .expect("a test thread never panics holding the lock")
                .push(limit.clone());
            outcome()
        })
    };
    edit_caps(&mut state, |caps| {
        caps.opener = Some(std::sync::Arc::new(OpenerCap::from_closures(
            OpenerPermissionsDef {
                schemes: vec!["https".to_owned()],
                open_path: true,
                reveal_path: true,
            },
            recording(&seen),
            recording(&seen),
            recording(&seen),
        )));
    });
    (state, seen)
}

fn only_limit(seen: &Seen) -> OpenLimit {
    let seen = seen.lock().expect("the backend has returned");
    assert_eq!(seen.len(), 1, "the backend ran {} times", seen.len());
    seen[0].clone()
}

#[derive(Debug, Clone, Copy)]
enum Call {
    OpenUrl,
    OpenPath,
    RevealPath,
}

const CALLS: [Call; 3] = [Call::OpenUrl, Call::OpenPath, Call::RevealPath];

fn call(state: &mut GadgetState, which: Call) -> wasmtime::Result<Result<(), Wit>> {
    match which {
        Call::OpenUrl => state.open_url("https://example.com".into()),
        Call::OpenPath => state.open_path("/x".into()),
        Call::RevealPath => state.reveal_path("/x".into()),
    }
}

fn is_interrupt(error: &wasmtime::Error) -> bool {
    error.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::Interrupt)
}

#[test]
fn an_open_without_a_recent_user_action_is_denied_and_opens_nothing() {
    for which in CALLS {
        let collector = Collector::new(true);
        let (state, seen) = state_with_recording_opener(&collector, || Ok(()));

        assert_needs_a_recent_user_action(state, |state| {
            match call(state, which).expect("the call goes on") {
                Ok(()) => false,
                Err(Wit::Denied(why)) if why == "needs a user action" => true,
                Err(error) => panic!("{which:?}: {error:?}"),
            }
        });

        let opened = seen.lock().expect("the backend has returned").len();
        assert_eq!(opened, 2, "{which:?}: only the two that passed");
        assert_eq!(failures(&collector, "gadget.cap.opener").len(), 2);
    }
}

#[test]
fn a_refused_open_is_recorded_with_its_reason() {
    let collector = Collector::new(true);
    let mut state = state_with_opener(&collector, &["https"]);
    state.call_stamp = None;

    state
        .open_url("https://example.com".into())
        .expect("the call goes on")
        .expect_err("no user action");

    assert_eq!(
        failures(&collector, "gadget.cap.opener")[0].message,
        "Could not complete opener open_url: permission denied: needs a user action"
    );
}

#[test]
fn an_open_waits_until_the_deadline_of_its_call() {
    for which in CALLS {
        let collector = Collector::new(true);
        let (mut state, seen) = state_with_recording_opener(&collector, || Ok(()));
        let started = Instant::now();
        state.budget.start(started, CALL_TIMEOUT);

        call(&mut state, which)
            .expect("the call goes on")
            .expect("the fake opens");

        assert_eq!(
            only_limit(&seen).deadline,
            Some(started + CALL_TIMEOUT),
            "{which:?}"
        );
    }
}

#[test]
fn an_open_is_cancelled_by_the_abort_flag_of_its_call() {
    for which in CALLS {
        let collector = Collector::new(true);
        let (mut state, seen) = state_with_recording_opener(&collector, || Ok(()));
        state.budget.start(Instant::now(), CALL_TIMEOUT);
        let _abort = state.budget.abort_handle();

        call(&mut state, which)
            .expect("the call goes on")
            .expect("the fake opens");

        let cancel = only_limit(&seen).cancel.expect("the open can be cancelled");
        let flag = state.budget.abort_flag().expect("the call can be aborted");
        assert!(std::sync::Arc::ptr_eq(&cancel, &flag), "{which:?}");
    }
}

#[test]
fn an_open_before_the_first_call_has_no_limit() {
    let collector = Collector::new(true);
    let (mut state, seen) = state_with_recording_opener(&collector, || Ok(()));

    call(&mut state, Call::OpenUrl)
        .expect("the call goes on")
        .expect("the fake opens");

    let limit = only_limit(&seen);
    assert_eq!(limit.deadline, None);
    assert!(limit.cancel.is_none());
}

/// A gadget turned off while `which` waits: the backend returns the
/// error of an open that was cut.
fn assert_a_cut_open_stops_the_call(which: Call) {
    let collector = Collector::new(true);
    let (mut state, _seen) = state_with_recording_opener(&collector, || {
        Err(HostError::OpenUrl("open was cancelled and stopped".into()))
    });
    state.budget.start(Instant::now(), CALL_TIMEOUT);
    state.budget.abort_handle().set();

    let error = call(&mut state, which).expect_err("the call stops");

    assert!(is_interrupt(&error), "{which:?}: {error:?}");
    assert!(state.budget.aborted());
}

#[test]
fn an_open_url_of_a_gadget_turned_off_stops_the_call() {
    assert_a_cut_open_stops_the_call(Call::OpenUrl);
}

#[test]
fn an_open_path_of_a_gadget_turned_off_stops_the_call() {
    assert_a_cut_open_stops_the_call(Call::OpenPath);
}

#[test]
fn a_reveal_path_of_a_gadget_turned_off_stops_the_call() {
    assert_a_cut_open_stops_the_call(Call::RevealPath);
}

#[test]
fn an_open_at_the_deadline_stops_the_call_without_a_turn_off() {
    for which in CALLS {
        let collector = Collector::new(true);
        let (mut state, _seen) = state_with_recording_opener(&collector, || {
            Err(HostError::OpenUrl(
                "open did not finish in time and was stopped".into(),
            ))
        });
        state.budget.start(Instant::now(), Duration::ZERO);

        let error = call(&mut state, which).expect_err("the call stops");

        assert!(is_interrupt(&error), "{which:?}: {error:?}");
        assert!(
            !state.budget.aborted(),
            "{which:?}: a call out of time is not a turn-off"
        );
    }
}

/// An open that succeeded stands, even when the call is past its
/// deadline or cut by then: the guest's next look at the epoch stops it.
#[test]
fn an_open_that_succeeds_at_the_deadline_or_after_the_cut_reaches_the_gadget() {
    let collector = Collector::new(true);
    let (mut past_deadline, _seen) = state_with_recording_opener(&collector, || Ok(()));
    past_deadline.budget.start(Instant::now(), Duration::ZERO);
    let (mut cut, _seen) = state_with_recording_opener(&collector, || Ok(()));
    cut.budget.start(Instant::now(), CALL_TIMEOUT);
    cut.budget.abort_handle().set();

    for state in [&mut past_deadline, &mut cut] {
        call(state, Call::OpenUrl)
            .expect("the call goes on")
            .expect("the open stands");
    }
}

#[test]
fn a_failing_open_within_the_limit_reaches_the_gadget() {
    let collector = Collector::new(true);
    let (mut state, _seen) =
        state_with_recording_opener(&collector, || Err(HostError::OpenUrl("no handler".into())));
    state.budget.start(Instant::now(), CALL_TIMEOUT);
    let _abort = state.budget.abort_handle();

    let error = call(&mut state, Call::OpenUrl)
        .expect("the call goes on")
        .expect_err("the backend fails");

    assert!(
        matches!(&error, Wit::Other(m) if m == "no handler"),
        "{error:?}"
    );
}

#[test]
fn an_opener_error_reaches_the_guest_in_its_own_case_with_its_guest_message() {
    let denied = OpenerCapError::Denied("scheme".into());
    let denied_message = denied.guest_message();
    assert!(matches!(Wit::from(denied), Wit::Denied(text) if text == denied_message));

    let unparseable = OpenerCapError::InvalidUrl {
        url: "not a url".into(),
        source: url::ParseError::RelativeUrlWithoutBase,
    };
    assert!(matches!(
        Wit::from(unparseable),
        Wit::InvalidUrl(text) if text == "not a url"
    ));

    let relative = OpenerCapError::RelativePath;
    let relative_message = relative.guest_message();
    assert!(matches!(Wit::from(relative), Wit::InvalidPath(text) if text == relative_message));

    let failed = OpenerCapError::BackendFailure("no handler".into());
    let failed_message = failed.guest_message();
    assert!(matches!(Wit::from(failed), Wit::Other(text) if text == failed_message));
    assert_eq!(failed_message, "no handler");
}
