// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Paths host import
//
// Resolves `${...}` substitution variables at runtime
// through `PathResolverCap`, which wraps the shared
// `PathResolver` trait impl. The same trait is used at
// manifest-validation time so the two cannot drift apart.
// =========================================================

use crate::paths::ResolveError;
use crate::wasm::bindings;

use super::super::GadgetState;

impl From<ResolveError> for bindings::torchsnap::gadget::path_resolver::ResolveError {
    fn from(e: ResolveError) -> Self {
        match e {
            ResolveError::UnknownVariable(name) => Self::UnknownVariable(name),
            ResolveError::Unterminated(rest) => Self::Unterminated(rest),
        }
    }
}

impl bindings::torchsnap::gadget::path_resolver::Host for GadgetState {
    fn resolve(
        &mut self,
        template: String,
    ) -> Result<String, bindings::torchsnap::gadget::path_resolver::ResolveError> {
        let resolved = self.caps().path_resolver().substitute_variables(&template);
        self.logged("gadget.cap.path-resolver", "resolve", resolved)
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::gadget::path_resolver::{Host, ResolveError as Wit};

    use super::super::test_support::{OP, failures, state_with_console};
    use super::*;
    use crate::console::Collector;

    #[test]
    fn an_unknown_variable_reaches_the_gadget_as_before_and_is_recorded() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        let error = state
            .resolve("${nope}/x".into())
            .expect_err("the variable is unknown");

        assert!(
            matches!(&error, Wit::UnknownVariable(name) if name == "nope"),
            "{error:?}"
        );
        let records = failures(&collector, "gadget.cap.path-resolver");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "resolve failed: unknown variable `${nope}`"
        );
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn an_unterminated_reference_is_recorded() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        state
            .resolve("${home".into())
            .expect_err("the reference is not closed");

        let records = failures(&collector, "gadget.cap.path-resolver");
        assert_eq!(records.len(), 1);
        assert!(
            records[0]
                .message
                .starts_with("resolve failed: unterminated"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_template_that_resolves_leaves_no_failure_record() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        state
            .resolve("${home}/x".into())
            .expect("the template resolves");

        assert!(failures(&collector, "gadget.cap.path-resolver").is_empty());
    }
}
