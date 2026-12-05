// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener host import
//
// Thin bridge layer converting between WIT types and the
// native `OpenerCap` capability. Permission checking
// happens inside `OpenerCap` — this module only handles
// type conversion and the enable-lifetime guard.
// =========================================================

use crate::caps::OpenerError;
use crate::wasm::bindings;

use super::super::GadgetState;

impl From<OpenerError> for bindings::torchsnap::gadget::opener::OpenerError {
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

impl bindings::torchsnap::gadget::opener::Host for GadgetState {
    fn open_url(
        &mut self,
        url: String,
    ) -> Result<(), bindings::torchsnap::gadget::opener::OpenerError> {
        let opened = self.caps().opener().open_url(&url);
        self.logged("gadget.cap.opener", "open_url", opened)
            .map_err(Into::into)
    }

    fn open_path(
        &mut self,
        path: String,
    ) -> Result<(), bindings::torchsnap::gadget::opener::OpenerError> {
        let opened = self.caps().opener().open_path(&path);
        self.logged("gadget.cap.opener", "open_path", opened)
            .map_err(Into::into)
    }

    fn reveal_path(
        &mut self,
        path: String,
    ) -> Result<(), bindings::torchsnap::gadget::opener::OpenerError> {
        let opened = self.caps().opener().reveal_path(&path);
        self.logged("gadget.cap.opener", "reveal_path", opened)
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::gadget::opener::{Host, OpenerError as Wit};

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
