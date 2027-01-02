// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One trait per model through which it reaches core (ADR 0033). Ports
//! take and return plain data and core data types, never a GPUI type, so
//! adapters and fakes need no `App`.
//!
//! A call that runs an action of a view or of a gadget's settings page takes
//! the proof that the user asked for it, [`activation::UserActivation`].
//!
//! A port call that takes its time blocks its caller, so the model or service
//! that makes it runs it on a `BlockingPool`.

pub mod activation;
pub mod console;
pub mod gadgets;
pub mod install;
pub mod launcher;
pub mod settings;
pub mod shortcuts;
pub mod update;

use std::fmt;

use torchsnap_base::error::SharedError;

/// What a view may show of a failed port call. `message` is the sentence
/// for the user. A failure that has a real error keeps it as `cause`, and
/// the view renders its chain with [`PortError::detail`] when it draws or
/// logs, so the producer never decides that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError {
    pub message: String,
    pub cause: Option<SharedError>,
}

impl PortError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cause: None,
        }
    }

    /// A failure `error` caused. The sentence for the user stays
    /// `message`; the error's chain is the detail.
    pub fn caused_by(message: impl Into<String>, error: impl Into<SharedError>) -> Self {
        Self {
            message: message.into(),
            cause: Some(error.into()),
        }
    }

    /// The cause with its chain on one line, for a copy button, a line
    /// under the message or the log.
    pub fn detail(&self) -> Option<String> {
        self.cause.as_ref().map(ToString::to_string)
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.detail() {
            Some(detail) => write!(f, "{}: {detail}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for PortError {}

#[cfg(test)]
mod tests;
