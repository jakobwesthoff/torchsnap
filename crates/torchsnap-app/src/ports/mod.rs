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

/// What a view may show of a failed port call. `message` is user-facing
/// text; `detail` is for a copy button or the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError {
    pub message: String,
    pub detail: Option<String>,
}

impl PortError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: None,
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
