// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// CommandCap
//
// Process-spawning capability with permission checking, a
// minimal environment, timeout enforcement, and output
// capping. The gadget declares `[[permissions.command]]`
// rules in its manifest; the bridge compiles them via
// `argv_matcher` and passes them here. At runtime, `start()`
// matches the requested `(binary, argv)` against the compiled
// rules, where no match means `Denied`, and returns the future
// that runs the child and drains its output.
// =========================================================

use torchsnap_base::error::{Cause, Chain};

mod child;
mod command_cap;
mod spawn_dirs;
mod writable_areas;

pub use command_cap::{
    CommandCap, CommandOptions, check_command_rules, output_ceiling_bytes, timeout_ceiling_ms,
};

// =========================================================
// Error type
// =========================================================

/// Command capability error. Mirrors the WIT `command-error`
/// variants 1:1; the WASM bridge layer provides `From` impls
/// for the WIT type.
#[derive(Debug, thiserror::Error)]
pub enum CommandCapError {
    #[error("permission denied: {message}")]
    Denied {
        message: String,
        #[source]
        source: Option<Cause>,
    },
    #[error("spawn failed: {message}")]
    SpawnFailed {
        message: String,
        #[source]
        source: Option<Cause>,
    },
    #[error("command timed out")]
    TimedOut,
    #[error("output too large")]
    OutputTooLarge(Vec<u8>, Vec<u8>),
    /// A failure no case above names, such as output the host cannot read.
    #[error("{0}")]
    Other(String),
}

impl CommandCapError {
    /// A call the rule or the writable areas do not allow.
    fn denied(message: impl Into<String>) -> Self {
        Self::Denied {
            message: message.into(),
            source: None,
        }
    }

    /// A denial that follows from `source`, such as a path that escapes
    /// its root.
    fn denied_by(message: impl Into<String>, source: impl Into<Cause>) -> Self {
        Self::Denied {
            message: message.into(),
            source: Some(source.into()),
        }
    }

    /// A spawn that cannot start for a reason of the host's own.
    fn spawn_failed(message: impl Into<String>) -> Self {
        Self::SpawnFailed {
            message: message.into(),
            source: None,
        }
    }

    /// A spawn that cannot start because `source` failed.
    fn spawn_failed_by(message: impl Into<String>, source: impl Into<Cause>) -> Self {
        Self::SpawnFailed {
            message: message.into(),
            source: Some(source.into()),
        }
    }

    /// The text the host's audit record carries, which also reaches the log
    /// file: what `Chain` prints, without the chain of a path error, whose
    /// text names the path a gadget chose.
    pub fn log_text(&self) -> String {
        match self {
            Self::Denied { message, source } | Self::SpawnFailed { message, source } => {
                let prefix = if matches!(self, Self::Denied { .. }) {
                    "permission denied"
                } else {
                    "spawn failed"
                };
                match source {
                    Some(source)
                        if !source.is::<crate::gadget_source::path_safety::PathError>() =>
                    {
                        format!("{prefix}: {message}: {}", Chain(source.as_ref()))
                    }
                    _ => format!("{prefix}: {message}"),
                }
            }
            Self::TimedOut | Self::OutputTooLarge(..) | Self::Other(_) => self.to_string(),
        }
    }

    /// The text of the WIT variant's payload: the message and the outer
    /// message of its source, which is what a gadget saw before the
    /// source was kept. The chain below goes to the host's log only.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied { message, source } | Self::SpawnFailed { message, source } => {
                match source {
                    Some(source) => format!("{message}: {}", guest_cause(source.as_ref())),
                    None => message.clone(),
                }
            }
            Self::TimedOut | Self::OutputTooLarge(..) | Self::Other(_) => self.to_string(),
        }
    }
}

/// The text of a source as the gadget saw it.
///
/// A path error's text for the gadget carries the whole chain of the failed
/// canonicalization. Every other source is shown by its own message.
fn guest_cause(source: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    if source.is::<crate::gadget_source::path_safety::PathError>() {
        Chain(source).to_string()
    } else {
        source.to_string()
    }
}

// =========================================================
// Native types
// =========================================================

/// Result of a command that exited. The WIT `command-result` record is
/// built from every field, `output_incomplete` included, which the host
/// also keeps for its own log. A command the timeout stopped is
/// [`CommandCapError::TimedOut`], not a result.
#[derive(Debug)]
pub struct CommandResult {
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The command exited, but a process it started still held its output
    /// pipes when the drain grace ended, so `stdout` and `stderr` hold what
    /// was read until then.
    pub output_incomplete: bool,
}

#[cfg(test)]
mod test_support;
