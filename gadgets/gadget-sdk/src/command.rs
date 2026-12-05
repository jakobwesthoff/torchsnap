// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ergonomic builder for starting a command through the `command` import.
//!
//! Gadget code typically looks like:
//!
//! ```ignore
//! use std::time::Duration;
//! use torchsnap_gadget_sdk::command;
//!
//! let result = command::run("mdfind")
//!     .arg("kMDItemContentType == 'com.apple.application-bundle'")
//!     .timeout(Duration::from_secs(5))
//!     .output()
//!     .await?;
//!
//! let stdout = String::from_utf8_lossy(&result.stdout);
//! ```
//!
//! Every command must match exactly one
//! `[[permissions.command]]` rule in the gadget's
//! `manifest.toml`. A refused start is a [`RequestError::Rejected`]
//! holding a [`StartError`](crate::StartError);
//! see ADR 0040 for the trust model and constraint vocabulary.

use std::time::Duration;

use crate::executor::{RequestError, awaited, settled};
use crate::imports::command;
use crate::torchsnap::host::command as wit;

/// What a finished command wrote and how it ended.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// The exit code, `None` when a signal ended the process.
    pub exit_code: Option<i32>,
    /// The name of the signal that ended the process, such as `TERM`.
    pub signal: Option<String>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// A process the command started still held the pipes when the host
    /// stopped waiting for them: `stdout` and `stderr` hold what was read
    /// until then.
    pub output_incomplete: bool,
}

impl CommandResult {
    /// The result of a command that exited with `exit_code` (`None` for a
    /// signal) after writing `stdout` and `stderr`, for a test that answers
    /// a command.
    pub fn new(
        exit_code: Option<i32>,
        stdout: impl Into<Vec<u8>>,
        stderr: impl Into<Vec<u8>>,
    ) -> Self {
        Self {
            exit_code,
            signal: None,
            stdout: stdout.into(),
            stderr: stderr.into(),
            output_incomplete: false,
        }
    }
}

impl From<wit::CommandResult> for CommandResult {
    fn from(result: wit::CommandResult) -> Self {
        Self {
            exit_code: result.exit_code,
            signal: result.signal,
            stdout: result.stdout,
            stderr: result.stderr,
            output_incomplete: result.output_incomplete,
        }
    }
}

impl From<CommandResult> for wit::CommandResult {
    fn from(result: CommandResult) -> Self {
        Self {
            exit_code: result.exit_code,
            signal: result.signal,
            stdout: result.stdout,
            stderr: result.stderr,
            output_incomplete: result.output_incomplete,
            props: Vec::new(),
        }
    }
}

/// Why a started command did not finish with a result.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// The process could not be spawned: no such binary, or the system
    /// refused.
    SpawnFailed(String),
    /// The timeout fired and the host killed the process.
    Timeout,
    /// An output stream reached its cap and the host killed the process.
    /// The bytes captured up to the cap are `(stdout, stderr)`.
    OutputTooLarge(Vec<u8>, Vec<u8>),
    /// A failure no case above names.
    Other(String),
}

impl From<wit::CommandError> for CommandError {
    fn from(error: wit::CommandError) -> Self {
        match error {
            wit::CommandError::SpawnFailed(why) => Self::SpawnFailed(why),
            wit::CommandError::Timeout => Self::Timeout,
            wit::CommandError::OutputTooLarge((stdout, stderr)) => {
                Self::OutputTooLarge(stdout, stderr)
            }
            wit::CommandError::Other(why) => Self::Other(why),
        }
    }
}

impl From<CommandError> for wit::CommandError {
    fn from(error: CommandError) -> Self {
        match error {
            CommandError::SpawnFailed(why) => Self::SpawnFailed(why),
            CommandError::Timeout => Self::Timeout,
            CommandError::OutputTooLarge(stdout, stderr) => Self::OutputTooLarge((stdout, stderr)),
            CommandError::Other(why) => Self::Other(why),
        }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SpawnFailed(why) => write!(f, "could not spawn the process: {why}"),
            Self::Timeout => f.write_str("the command timed out"),
            Self::OutputTooLarge(..) => f.write_str("the command wrote more than the output cap"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CommandError {}

/// The options of one command start, as the host reads them.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOptions {
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub stdin: Option<Vec<u8>>,
    pub timeout_ms: Option<u32>,
    pub max_output_bytes: Option<u64>,
}

impl From<CommandOptions> for wit::CommandOptions {
    fn from(options: CommandOptions) -> Self {
        Self {
            args: options.args,
            cwd: options.cwd,
            env: options.env,
            stdin: options.stdin,
            timeout_ms: options.timeout_ms,
            max_output_bytes: options.max_output_bytes,
            props: Vec::new(),
        }
    }
}

impl From<wit::CommandOptions> for CommandOptions {
    fn from(options: wit::CommandOptions) -> Self {
        Self {
            args: options.args,
            cwd: options.cwd,
            env: options.env,
            stdin: options.stdin,
            timeout_ms: options.timeout_ms,
            max_output_bytes: options.max_output_bytes,
        }
    }
}

/// Start building a command invocation against `binary`. The returned
/// [`CommandBuilder`] owns its argv/cwd/env/stdin/timeout state until
/// [`output`] is called; the builder methods consume `self` and return
/// `Self` so calls chain.
///
/// [`output`]: CommandBuilder::output
pub fn run(binary: impl Into<String>) -> CommandBuilder {
    CommandBuilder {
        binary: binary.into(),
        args: Vec::new(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: None,
        max_output_bytes: None,
    }
}

/// Run `binary` with `options` and wait for the result inside a task.
/// The host checks the manifest's command rules when the command starts,
/// so a refused call is a [`RequestError::Rejected`]. Dropping the future
/// first stops the process.
async fn run_with(
    binary: &str,
    options: CommandOptions,
) -> Result<CommandResult, RequestError<CommandError>> {
    let started = command::start(binary, &options.into());
    settled(awaited::<Result<CommandResult, CommandError>>(started).await)
}

/// Builder for a single command invocation. Matches
/// the WIT `command-options` record one-for-one, with
/// argument-style ergonomics so callers don't have to
/// hand-construct the raw record.
pub struct CommandBuilder {
    binary: String,
    args: Vec<String>,
    cwd: Option<String>,
    env: Vec<(String, String)>,
    stdin: Option<Vec<u8>>,
    timeout_ms: Option<u32>,
    max_output_bytes: Option<u64>,
}

impl CommandBuilder {
    /// Append one argv element.
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Append every element of an iterable to argv.
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Set the child's working directory: an absolute path
    /// without `..` at or below the matching rule's `cwd` root
    /// that neither lies in nor contains the host's data
    /// directory.
    /// A rule without `cwd` rejects every working directory with
    /// [`StartError::PermissionDenied`](crate::StartError::PermissionDenied). When omitted, the
    /// program runs in the rule's `cwd` root, or without one in
    /// an empty directory the host creates for this one call.
    pub fn cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Add or override one environment variable on top of the
    /// minimal environment the host gives every program (locale
    /// settings, `TZ`, a fixed `PATH`, and empty `HOME` and
    /// `TMPDIR` directories of this call). The matching rule must
    /// declare `key` in `[permissions.command.env]` and `value`
    /// must meet the declared constraint; otherwise the call fails
    /// with [`StartError::PermissionDenied`](crate::StartError::PermissionDenied). Repeated calls with
    /// the same key keep all entries; the last one wins.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Provide stdin bytes for the child. The handle is
    /// closed after the bytes are written so the child sees
    /// EOF; a command has no streaming stdin.
    pub fn stdin(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.stdin = Some(bytes.into());
        self
    }

    /// Wall-clock timeout for the call. Capped by the rule's
    /// `timeout-ms-max` and the host's ceiling of 30 minutes.
    pub fn timeout(mut self, duration: Duration) -> Self {
        let millis = duration.as_millis().min(u32::MAX as u128) as u32;
        self.timeout_ms = Some(millis);
        self
    }

    /// Per-stream output cap (applies to both stdout and
    /// stderr). When the cap is exceeded the host kills the
    /// child and returns
    /// [`CommandError::OutputTooLarge`] carrying the bytes
    /// captured up to the cap. Capped by the rule's
    /// `max-output-bytes` and the host's ceiling of 64 MiB.
    pub fn max_output_bytes(mut self, max: u64) -> Self {
        self.max_output_bytes = Some(max);
        self
    }

    /// Run the command inside a task and wait for its result. The host
    /// checks the manifest's command rules when the command starts, so a
    /// refused call is a [`RequestError::Rejected`]. Dropping the future
    /// first stops the process.
    pub async fn output(self) -> Result<CommandResult, RequestError<CommandError>> {
        let (binary, options) = self.into_parts();
        run_with(&binary, options).await
    }

    fn into_parts(self) -> (String, CommandOptions) {
        let options = CommandOptions {
            args: self.args,
            cwd: self.cwd,
            env: self.env,
            stdin: self.stdin,
            timeout_ms: self.timeout_ms,
            max_output_bytes: self.max_output_bytes,
        };
        (self.binary, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_for_a_test_is_built_from_an_exit_code_and_the_output() {
        let result = CommandResult::new(Some(0), "out", "err");
        assert_eq!(result.exit_code, Some(0));
        assert_eq!(
            (result.stdout.as_slice(), result.stderr.as_slice()),
            (&b"out"[..], &b"err"[..])
        );
        assert_eq!(result.signal, None);
        assert!(!result.output_incomplete);
        let wit = wit::CommandResult::from(result);
        assert!(
            wit.props.is_empty(),
            "the host record carries no properties"
        );
    }

    #[test]
    fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
        let cases = [
            (
                wit::CommandError::SpawnFailed("a".into()),
                CommandError::SpawnFailed("a".into()),
            ),
            (wit::CommandError::Timeout, CommandError::Timeout),
            (
                wit::CommandError::OutputTooLarge((vec![1], vec![2])),
                CommandError::OutputTooLarge(vec![1], vec![2]),
            ),
            (
                wit::CommandError::Other("b".into()),
                CommandError::Other("b".into()),
            ),
        ];
        for (host, ours) in cases {
            assert_eq!(CommandError::from(host), ours.clone());
            assert_eq!(
                CommandError::from(wit::CommandError::from(ours.clone())),
                ours
            );
        }
    }

    #[test]
    fn the_options_of_a_start_read_back_from_the_host_record() {
        let (binary, options) = run("osascript")
            .arg("-e")
            .cwd("/tmp")
            .env("K", "v")
            .stdin("in")
            .timeout(Duration::from_millis(1500))
            .max_output_bytes(9)
            .into_parts();
        assert_eq!(binary, "osascript");
        let wit = wit::CommandOptions::from(options.clone());
        assert!(wit.props.is_empty());
        assert_eq!(CommandOptions::from(wit), options);
    }

    #[test]
    fn a_failure_says_what_went_wrong() {
        assert_eq!(CommandError::Timeout.to_string(), "the command timed out");
    }
}
