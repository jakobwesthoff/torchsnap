// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One trait per model through which it reaches core (ADR 0073). Ports
//! take and return plain data and core data types, never a GPUI type, so
//! adapters and fakes need no `App`.

pub mod console;
pub mod gadgets;
pub mod install;
pub mod launcher;
pub mod maintenance;
pub mod settings;
pub mod shortcuts;
pub mod update;
pub mod welcome;

use std::fmt;

use torchsnap_core::error::SharedError;

/// What a view may show of a failed port call. `message` is user-facing
/// text; `detail` is for a copy button or the log. A failure that has a
/// real error keeps it as `cause`, and `detail` is that error with its
/// chain on one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError {
    pub message: String,
    pub detail: Option<String>,
    pub cause: Option<SharedError>,
}

impl PortError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: None,
            cause: None,
        }
    }

    /// A failure `error` caused. The sentence for the user stays
    /// `message`; the error's chain is the detail.
    pub fn caused_by(message: impl Into<String>, error: impl Into<SharedError>) -> Self {
        let cause = error.into();
        Self {
            message: message.into(),
            detail: Some(cause.to_string()),
            cause: Some(cause),
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "{}: {detail}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for PortError {}

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_core::error::find_source;

    #[test]
    fn a_failure_with_a_cause_shows_the_whole_chain_and_keeps_the_typed_error() {
        let cause =
            anyhow::Error::new(std::io::Error::other("disk full")).context("write the file");

        let error = PortError::caused_by("Could not save", SharedError::from(cause));

        assert_eq!(error.message, "Could not save");
        assert_eq!(error.detail.as_deref(), Some("write the file: disk full"));
        assert_eq!(
            error.to_string(),
            "Could not save: write the file: disk full"
        );
        let kept = error.cause.as_ref().expect("the cause is kept");
        assert!(find_source::<std::io::Error>(&***kept).is_some());
    }

    #[test]
    fn a_failure_with_literal_detail_has_no_cause() {
        let error = PortError::new("Could not save").with_detail("disk full");

        assert!(error.cause.is_none());
    }

    #[test]
    fn two_failures_of_one_cause_are_equal_and_two_causes_are_not() {
        let cause = SharedError::msg("disk full");

        assert_eq!(
            PortError::caused_by("Could not save", cause.clone()),
            PortError::caused_by("Could not save", cause)
        );
        assert_ne!(
            PortError::caused_by("Could not save", SharedError::msg("disk full")),
            PortError::caused_by("Could not save", SharedError::msg("disk full"))
        );
    }

    #[test]
    fn the_detail_follows_the_message_in_the_log_form() {
        assert_eq!(
            PortError::new("Could not save").to_string(),
            "Could not save"
        );
        assert_eq!(
            PortError::new("Could not save")
                .with_detail("disk full")
                .to_string(),
            "Could not save: disk full"
        );
    }
}
