// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener host import
//
// Thin bridge layer converting between WIT types and the
// native `OpenerCap` capability, which checks the permissions.
// Each call blocks until the platform opener exits. The guest
// computes nothing meanwhile, so the wait is credited to the
// call's budget as time in the host.
// =========================================================

use crate::caps::OpenerError;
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

impl bindings::torchsnap::host::opener::Host for GadgetState {
    fn open_url(
        &mut self,
        url: String,
    ) -> Result<(), bindings::torchsnap::host::opener::OpenerError> {
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_url(&url)
        };
        self.logged("gadget.cap.opener", "open_url", opened)
            .map_err(Into::into)
    }

    fn open_path(
        &mut self,
        path: String,
    ) -> Result<(), bindings::torchsnap::host::opener::OpenerError> {
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_path(&path)
        };
        self.logged("gadget.cap.opener", "open_path", opened)
            .map_err(Into::into)
    }

    fn reveal_path(
        &mut self,
        path: String,
    ) -> Result<(), bindings::torchsnap::host::opener::OpenerError> {
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().reveal_path(&path)
        };
        self.logged("gadget.cap.opener", "reveal_path", opened)
            .map_err(Into::into)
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
                Box::new(|_| Err(HostError::OpenUrl("no handler".into()))),
                Box::new(|_| Err(HostError::OpenPath("path refused".into()))),
                Box::new(|_| Err(HostError::RevealPath("reveal refused".into()))),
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
        let slow = move |_: &str| {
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
                .expect("the fake opens");
        });
    }

    #[test]
    fn the_wait_of_open_path_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state = state_with_slow_opener(&collector, || Ok(()));

        assert_the_wait_is_credited(state, |state| {
            state.open_path("/x".into()).expect("the fake opens");
        });
    }

    #[test]
    fn the_wait_of_reveal_path_is_not_charged_to_the_guest() {
        let collector = Collector::new(true);
        let state = state_with_slow_opener(&collector, || Ok(()));

        assert_the_wait_is_credited(state, |state| {
            state.reveal_path("/x".into()).expect("the fake reveals");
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
                .expect_err("the fake fails");
        });
    }

    #[test]
    fn a_failing_backend_reaches_the_gadget_as_before_and_the_host_keeps_the_chain() {
        let collector = Collector::new(true);
        let mut state = state_with_opener(&collector, &["https"]);

        let error = state
            .open_url("https://example.com".into())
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

        state.open_path("/x".into()).expect_err("the backend fails");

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

        let open = state.open_path("SECRET/x".into()).expect_err("relative");
        let reveal = state.reveal_path("SECRET/x".into()).expect_err("relative");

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
}
