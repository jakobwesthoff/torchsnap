// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener host import
//
// Thin bridge layer converting between WIT types and the
// native `OpenerCap` capability, which checks the permissions.
// Each call blocks until the platform opener exits, at most until
// the call's ceiling or the gadget's turn-off. The guest computes
// nothing meanwhile, so the wait is credited to the call's budget
// as time in the host.
// =========================================================

use std::time::Instant;

use crate::caps::OpenerError;
use crate::host::OpenLimit;
use crate::wasm::bindings;

use super::super::GadgetState;

impl From<OpenerError> for bindings::torchsnap::host::opener::OpenerError {
    fn from(e: OpenerError) -> Self {
        match e {
            OpenerError::PermissionDenied(_) => Self::PermissionDenied(e.guest_message()),
            OpenerError::InvalidUrl { .. } => Self::InvalidUrl(e.guest_message()),
            // A refused relative path reuses this case so the WIT interface stays
            // as installed gadgets import it.
            OpenerError::RelativePath | OpenerError::BackendFailure(_) => {
                Self::BackendFailure(e.guest_message())
            }
        }
    }
}

type GuestOpenerError = bindings::torchsnap::host::opener::OpenerError;

impl GadgetState {
    /// How long an opener call may wait for the system: until the ceiling
    /// of the running call, or until the gadget is turned off.
    fn open_limit(&self) -> OpenLimit {
        OpenLimit {
            deadline: self.budget.ceiling_deadline(),
            cancel: self.budget.abort_flag(),
        }
    }

    /// Hands the outcome of an opener call to the guest, or stops the call
    /// when a failed open was cut: by the gadget's turn-off or at the call's
    /// ceiling. Those stops trap like a WASI wait that is cut. An open that
    /// succeeded stands even then; the epoch callback stops the guest at
    /// its next look.
    fn opened(
        &mut self,
        operation: &'static str,
        limit: &OpenLimit,
        opened: Result<(), OpenerError>,
    ) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        if opened.is_err() {
            if self.budget.aborted() {
                return Err(wasmtime::Trap::Interrupt.into());
            }
            if limit
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                self.budget.mark_ceiling_reached();
                return Err(wasmtime::Trap::Interrupt.into());
            }
        }
        Ok(self
            .logged("gadget.cap.opener", operation, opened)
            .map_err(Into::into))
    }
}

impl bindings::torchsnap::host::opener::Host for GadgetState {
    fn open_url(&mut self, url: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_url(&url, &limit)
        };
        self.opened("open_url", &limit, opened)
    }

    fn open_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_path(&path, &limit)
        };
        self.opened("open_path", &limit, opened)
    }

    fn reveal_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().reveal_path(&path, &limit)
        };
        self.opened("reveal_path", &limit, opened)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bindings::torchsnap::host::opener::{Host, OpenerError as Wit};

    use super::super::test_support::{OP, edit_caps, failures, state_with_console};
    use super::*;
    use crate::caps::{OpenerCap, OpenerPermissions};
    use crate::console::Collector;
    use crate::host::HostError;

    fn state_with_opener(collector: &Collector, schemes: &[&str]) -> GadgetState {
        let mut state = state_with_console(collector);
        edit_caps(&mut state, |caps| {
            caps.opener = Some(std::sync::Arc::new(OpenerCap::from_closures(
                OpenerPermissions {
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

    // =========================================================
    // Time spent waiting on the opener
    // =========================================================

    const LIMIT: Duration = Duration::from_secs(10);
    /// How long the fake opener waits. The wait itself is what the tests
    /// measure, so it is a real sleep.
    const OPENER_WAIT: Duration = Duration::from_millis(30);

    /// A state whose opener allows everything and whose every backend call
    /// waits `OPENER_WAIT` and then answers `outcome`.
    fn state_with_slow_opener(
        collector: &Collector,
        outcome: fn() -> Result<(), HostError>,
    ) -> GadgetState {
        let mut state = state_with_console(collector);
        let slow = move |_: &str, _: &OpenLimit| {
            std::thread::sleep(OPENER_WAIT);
            outcome()
        };
        edit_caps(&mut state, |caps| {
            caps.opener = Some(std::sync::Arc::new(OpenerCap::from_closures(
                OpenerPermissions {
                    schemes: vec!["*".to_owned()],
                    open_path: true,
                    reveal_path: true,
                },
                Box::new(slow),
                Box::new(slow),
                Box::new(slow),
            )));
        });
        state
    }

    /// Runs `call` in a started budget and checks that the opener's wait
    /// was not charged to the guest: the guest has at least `OPENER_WAIT`
    /// more left than if the whole call had counted as guest time.
    fn assert_the_wait_is_credited(mut state: GadgetState, call: impl FnOnce(&mut GadgetState)) {
        let started = Instant::now();
        state.budget.start(started, LIMIT, LIMIT);

        call(&mut state);

        let ended = Instant::now();
        let left = state
            .budget
            .guest_time_left(ended)
            .expect("the call's budget is started");
        let left_if_charged = LIMIT - ended.duration_since(started);
        assert!(
            left >= left_if_charged + OPENER_WAIT,
            "{left:?} of guest time left: the {OPENER_WAIT:?} wait on the opener was charged"
        );
    }

    #[test]
    fn the_wait_of_open_url_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state = state_with_slow_opener(&collector, || Ok(()));

        assert_the_wait_is_credited(state, |state| {
            state
                .open_url("https://example.com".into())
                .expect("the call goes on")
                .expect("the fake opens");
        });
    }

    #[test]
    fn the_wait_of_open_path_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state = state_with_slow_opener(&collector, || Ok(()));

        assert_the_wait_is_credited(state, |state| {
            state
                .open_path("/x".into())
                .expect("the call goes on")
                .expect("the fake opens");
        });
    }

    #[test]
    fn the_wait_of_reveal_path_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state = state_with_slow_opener(&collector, || Ok(()));

        assert_the_wait_is_credited(state, |state| {
            state
                .reveal_path("/x".into())
                .expect("the call goes on")
                .expect("the fake reveals");
        });
    }

    #[test]
    fn the_wait_of_an_opener_that_fails_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state =
            state_with_slow_opener(&collector, || Err(HostError::OpenUrl("no handler".into())));

        assert_the_wait_is_credited(state, |state| {
            state
                .open_url("https://example.com".into())
                .expect("the call goes on")
                .expect_err("the fake fails");
        });
    }

    #[test]
    fn a_failing_backend_reaches_the_gadget_as_before_and_the_host_keeps_the_chain() {
        let collector = Collector::new(true);
        let mut state = state_with_opener(&collector, &["https"]);

        let error = state
            .open_url("https://example.com".into())
            .expect("the call goes on")
            .expect_err("the backend fails");

        assert!(
            matches!(&error, Wit::BackendFailure(m) if m == "no handler"),
            "{error:?}"
        );
        let records = failures(&collector, "gadget.cap.opener");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "open_url failed: backend failure: no handler"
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
            "open_path failed: backend failure: path refused"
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

        let Wit::PermissionDenied(message) = error else {
            panic!("expected PermissionDenied, got {error:?}");
        };
        let records = failures(&collector, "gadget.cap.opener");
        assert_eq!(
            records[0].message,
            format!("open_url failed: permission denied: {message}")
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
            "open_url failed: invalid URL: relative URL without a base"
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
            "reveal_path failed: backend failure: reveal refused"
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
            matches!(&open, Wit::BackendFailure(m) if m == "relative path"),
            "{open:?}"
        );
        assert!(
            matches!(&reveal, Wit::BackendFailure(m) if m == "relative path"),
            "{reveal:?}"
        );
        let records = failures(&collector, "gadget.cap.opener");
        assert_eq!(records[0].message, "open_path failed: relative path");
        assert_eq!(records[1].message, "reveal_path failed: relative path");
    }

    // =========================================================
    // The limit of the wait: the call's ceiling and its abort flag
    // =========================================================

    const ALLOWANCE: Duration = Duration::from_secs(30);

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
                OpenerPermissions {
                    schemes: vec!["*".to_owned()],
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
    fn an_open_waits_until_the_ceiling_of_its_call() {
        for which in CALLS {
            let collector = Collector::new(true);
            let (mut state, seen) = state_with_recording_opener(&collector, || Ok(()));
            let started = Instant::now();
            state.budget.start(started, LIMIT, ALLOWANCE);

            call(&mut state, which)
                .expect("the call goes on")
                .expect("the fake opens");

            assert_eq!(
                only_limit(&seen).deadline,
                Some(started + LIMIT + ALLOWANCE),
                "{which:?}"
            );
        }
    }

    #[test]
    fn an_open_is_cancelled_by_the_abort_flag_of_its_call() {
        for which in CALLS {
            let collector = Collector::new(true);
            let (mut state, seen) = state_with_recording_opener(&collector, || Ok(()));
            state.budget.start(Instant::now(), LIMIT, ALLOWANCE);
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
        state.budget.start(Instant::now(), LIMIT, ALLOWANCE);
        state.budget.abort_handle().set();

        let error = call(&mut state, which).expect_err("the call stops");

        assert!(is_interrupt(&error), "{which:?}: {error:?}");
        assert!(state.budget.aborted());
        assert!(!state.budget.stopped_at_ceiling());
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
    fn an_open_at_the_ceiling_stops_the_call_at_the_ceiling() {
        for which in CALLS {
            let collector = Collector::new(true);
            let (mut state, _seen) = state_with_recording_opener(&collector, || {
                Err(HostError::OpenUrl(
                    "open did not finish in time and was stopped".into(),
                ))
            });
            state
                .budget
                .start(Instant::now(), Duration::ZERO, Duration::ZERO);

            let error = call(&mut state, which).expect_err("the call stops");

            assert!(is_interrupt(&error), "{which:?}: {error:?}");
            assert!(state.budget.stopped_at_ceiling(), "{which:?}");
        }
    }

    /// An open that succeeded stands, even when the call is past its
    /// ceiling or cut by then: the guest's next look at the epoch stops it.
    #[test]
    fn an_open_that_succeeds_at_the_ceiling_or_after_the_cut_reaches_the_gadget() {
        let collector = Collector::new(true);
        let (mut past_ceiling, _seen) = state_with_recording_opener(&collector, || Ok(()));
        past_ceiling
            .budget
            .start(Instant::now(), Duration::ZERO, Duration::ZERO);
        let (mut cut, _seen) = state_with_recording_opener(&collector, || Ok(()));
        cut.budget.start(Instant::now(), LIMIT, ALLOWANCE);
        cut.budget.abort_handle().set();

        for state in [&mut past_ceiling, &mut cut] {
            call(state, Call::OpenUrl)
                .expect("the call goes on")
                .expect("the open stands");
            assert!(!state.budget.stopped_at_ceiling());
        }
    }

    #[test]
    fn a_failing_open_within_the_ceiling_reaches_the_gadget() {
        let collector = Collector::new(true);
        let (mut state, _seen) = state_with_recording_opener(&collector, || {
            Err(HostError::OpenUrl("no handler".into()))
        });
        state.budget.start(Instant::now(), LIMIT, ALLOWANCE);
        let _abort = state.budget.abort_handle();

        let error = call(&mut state, Call::OpenUrl)
            .expect("the call goes on")
            .expect_err("the backend fails");

        assert!(
            matches!(&error, Wit::BackendFailure(m) if m == "no handler"),
            "{error:?}"
        );
        assert!(!state.budget.stopped_at_ceiling());
    }
}
