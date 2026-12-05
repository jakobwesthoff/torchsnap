// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Command host import
//
// Thin bridge layer converting between WIT types and the
// native `CommandCap` capability. Permission checking,
// environment filtering, process spawn, timeout, and output
// capping all happen inside `CommandCap`. This file handles
// WIT ↔ native type conversion and post-call audit logging.
// =========================================================

use crate::caps::{CommandCapError, CommandOptions, CommandResult};
use crate::console::{Level, Log, Value};
use crate::wasm::bindings;
use crate::wasm::bindings::torchsnap::host::command::{CommandError, Host};
use crate::wasm::bindings::torchsnap::host::requests::{RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work};
use super::requests::busy;

// =========================================================
// From impls: WIT → Cap (inputs)
// =========================================================

impl From<bindings::torchsnap::host::command::CommandOptions> for CommandOptions {
    fn from(o: bindings::torchsnap::host::command::CommandOptions) -> Self {
        CommandOptions {
            args: o.args,
            cwd: o.cwd,
            env: o.env,
            stdin: o.stdin,
            timeout_ms: o.timeout_ms,
            max_output_bytes: o.max_output_bytes,
            // A prop the host does not know is ignored.
        }
    }
}

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<CommandResult> for bindings::torchsnap::host::command::CommandResult {
    fn from(r: CommandResult) -> Self {
        Self {
            exit_code: r.exit_code,
            signal: r.signal,
            stdout: r.stdout,
            stderr: r.stderr,
            output_incomplete: r.output_incomplete,
            props: Vec::new(),
        }
    }
}

impl From<CommandCapError> for bindings::torchsnap::host::command::CommandError {
    fn from(e: CommandCapError) -> Self {
        match e {
            // A call a rule or the writable areas refuse never starts, so no
            // finished command has this error.
            CommandCapError::PermissionDenied { .. } | CommandCapError::SpawnFailed { .. } => {
                Self::SpawnFailed(e.guest_message())
            }
            CommandCapError::Timeout => Self::Timeout,
            CommandCapError::OutputTooLarge(stdout, stderr) => {
                Self::OutputTooLarge((stdout, stderr))
            }
        }
    }
}

// =========================================================
// What the requests import and the audit record share
// =========================================================

pub(super) const TARGET: &str = "gadget.cap.command";

/// Why the log calls a command's output incomplete.
const INCOMPLETE_OUTPUT: &str = "a process it started still held the output pipes";

/// What the record says when the gadget has no command rules: the gate
/// refuses the import without them, so a start without the capability does
/// not happen.
const NO_RULES: &str = "no `[[permissions.command]]` rules declared";

/// How a refusal at `start` reaches the gadget.
fn start_error(error: &CommandCapError) -> StartError {
    let message = error.guest_message();
    match error {
        CommandCapError::PermissionDenied { .. } => StartError::PermissionDenied(message),
        _ => StartError::Other(message),
    }
}

/// How a command failed, for the audit record: a start no rule accepted,
/// or an error of the finished command.
pub(super) enum Failure {
    Denied,
    Finished(CommandError),
}

impl Host for GadgetState {
    fn start(
        &mut self,
        binary: String,
        options: bindings::torchsnap::host::command::CommandOptions,
    ) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let Some(command) = self.caps.command.clone() else {
            debug_assert!(
                false,
                "the gate refuses an import of `command` without rules"
            );
            self.log_cap_error(TARGET, "start", &NO_RULES);
            return Err(StartError::Other(NO_RULES.to_owned()));
        };
        let argv = options.args.clone();
        let native: CommandOptions = options.into();
        let console = self.console.with_op(self.current_op);
        let began = std::time::Instant::now();
        // A refusal gets the audit record of a command that ran, so the log
        // file shows it with the arguments hidden.
        let (future, kill) = match command.start(&binary, native) {
            Ok(started) => started,
            Err(error) => {
                let chain = error.log_text();
                let refused = start_error(&error);
                let failure = match &error {
                    CommandCapError::PermissionDenied { .. } => Failure::Denied,
                    _ => Failure::Finished(error.into()),
                };
                emit_command_audit(
                    &console,
                    &binary,
                    &argv,
                    &Err(failure),
                    Some(chain),
                    false,
                    began,
                );
                return Err(refused);
            }
        };
        let work = Work {
            kind: Kind::Command,
            future: Box::pin(async move {
                let outcome = future.await;
                let chain = outcome.as_ref().err().map(CommandCapError::log_text);
                let output_incomplete = outcome.as_ref().is_ok_and(|done| done.output_incomplete);
                let wit: Result<bindings::torchsnap::host::command::CommandResult, CommandError> =
                    outcome.map(Into::into).map_err(Into::into);
                let audited = match &wit {
                    Ok(result) => Ok(result.clone()),
                    Err(error) => Err(Failure::Finished(error.clone())),
                };
                emit_command_audit(
                    &console,
                    &binary,
                    &argv,
                    &audited,
                    chain,
                    output_incomplete,
                    began,
                );
                Outcome::Command(wit)
            }),
            stop: Stop::Kill(kill),
        };
        table.start(work, self.call_stamp, owner).map_err(busy)
    }

    fn take(
        &mut self,
        request: RequestId,
    ) -> Option<Result<bindings::torchsnap::host::command::CommandResult, CommandError>> {
        match self.table_for_take()?.take(request, Kind::Command)? {
            Outcome::Command(result) => Some(result),
            _ => None,
        }
    }
}

// =========================================================
// Audit logging
// =========================================================

pub(super) fn emit_command_audit(
    console: &Log,
    binary: &str,
    argv: &[String],
    outcome: &Result<bindings::torchsnap::host::command::CommandResult, Failure>,
    error: Option<String>,
    output_incomplete: bool,
    started: std::time::Instant,
) {
    use bindings::torchsnap::host::command::CommandError as WitErr;

    let duration = started.elapsed();

    // A result that carries output the call stopped waiting for is logged
    // as a failure's record would be, since the gadget cannot see the
    // difference.
    let error = match (outcome, output_incomplete) {
        (Ok(_), true) => Some(INCOMPLETE_OUTPUT.to_owned()),
        _ => error,
    };

    let (status_label, exit_label, output_label) = match outcome {
        Ok(result) => {
            let exit = result
                .exit_code
                .map(|c| c.to_string())
                .or_else(|| result.signal.clone())
                .unwrap_or_else(|| "?".to_string());
            (
                if output_incomplete {
                    "incomplete-output"
                } else {
                    "ok"
                }
                .to_string(),
                exit,
                format!(
                    "stdout={}b stderr={}b",
                    result.stdout.len(),
                    result.stderr.len()
                ),
            )
        }
        Err(Failure::Denied) => (
            "permission-denied".to_string(),
            "-".to_string(),
            "-".to_string(),
        ),
        Err(Failure::Finished(WitErr::SpawnFailed(_))) => {
            ("spawn-failed".to_string(), "-".to_string(), "-".to_string())
        }
        Err(Failure::Finished(WitErr::Other(_))) => {
            ("other".to_string(), "-".to_string(), "-".to_string())
        }
        Err(Failure::Finished(WitErr::Timeout)) => {
            ("timeout".to_string(), "-".to_string(), "-".to_string())
        }
        Err(Failure::Finished(WitErr::OutputTooLarge((stdout, stderr)))) => (
            "output-too-large".to_string(),
            "-".to_string(),
            format!("stdout={}b stderr={}b", stdout.len(), stderr.len()),
        ),
    };

    // Trace while the call ran as the gadget's permissions allowed,
    // Warn when the host denied or could not complete it.
    let level = if status_label == "ok" {
        Level::Trace
    } else {
        Level::Warn
    };
    // A failed call says why in its message. The log file shows the fields
    // too, but writes `argv` as `<hidden>`: the arguments hold what a person
    // typed.
    let message = match &error {
        Some(error) => format!("{binary} {status_label}: {error}"),
        None => format!("ran {binary}"),
    };
    let mut fields = vec![
        ("binary".to_string(), Value::Text(binary.to_string())),
        ("argv".to_string(), Value::Text(format!("{argv:?}"))),
        ("status".to_string(), Value::Text(status_label)),
        ("exit".to_string(), Value::Text(exit_label)),
        ("output".to_string(), Value::Text(output_label)),
    ];
    // The WIT variant carries the outer message only; the chain is the
    // host's record of why the call failed.
    if let Some(error) = error {
        fields.push(("error".to_string(), Value::Text(error)));
    }
    console.write(level, TARGET, message, fields, Some(duration));
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::host::command::{CommandError as Wit, CommandResult as WitResult};

    use super::super::test_support::OP;
    use super::*;
    use crate::console::{Collector, Record};

    fn audit(collector: &Collector) -> Vec<std::sync::Arc<Record>> {
        collector
            .records()
            .into_iter()
            .filter(|record| record.target == TARGET)
            .collect()
    }

    fn field(record: &Record, key: &str) -> String {
        record
            .fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| match value {
                Value::Text(text) => text.clone(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| panic!("no field {key} in {:?}", record.fields))
    }

    fn denied() -> Result<WitResult, Failure> {
        Err(Failure::Denied)
    }

    #[test]
    fn a_command_that_ran_writes_a_trace_record() {
        let collector = Collector::new(true);
        let outcome = Ok(WitResult {
            exit_code: Some(0),
            signal: None,
            output_incomplete: false,
            props: vec![],
            stdout: b"/tmp\n".to_vec(),
            stderr: Vec::new(),
        });

        emit_command_audit(
            &collector.log().for_gadget("test-gadget"),
            "/bin/pwd",
            &[],
            &outcome,
            None,
            false,
            std::time::Instant::now(),
        );

        let records = audit(&collector);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Trace);
        assert_eq!(records[0].message, "ran /bin/pwd");
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert!(records[0].duration.is_some());
        assert_eq!(field(&records[0], "binary"), "/bin/pwd");
        assert_eq!(field(&records[0], "argv"), "[]");
        assert_eq!(field(&records[0], "status"), "ok");
        assert_eq!(field(&records[0], "exit"), "0");
        assert_eq!(field(&records[0], "output"), "stdout=5b stderr=0b");
        assert!(!records[0].fields.iter().any(|(name, _)| name == "error"));
    }

    #[test]
    fn a_command_that_left_a_child_holding_its_pipes_says_so() {
        let native = CommandResult {
            exit_code: Some(0),
            signal: None,
            stdout: b"half".to_vec(),
            stderr: Vec::new(),
            output_incomplete: true,
        };
        let wit: WitResult = native.into();
        assert!(wit.output_incomplete);
        assert_eq!(wit.stdout, b"half");
    }

    #[test]
    fn a_command_that_finished_cleanly_has_complete_output() {
        let native = CommandResult {
            exit_code: Some(0),
            signal: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
            output_incomplete: false,
        };
        let wit: WitResult = native.into();
        assert!(!wit.output_incomplete);
    }

    #[test]
    fn a_command_that_failed_after_it_started_is_named_by_its_case() {
        let cases: [(Wit, &str); 4] = [
            (Wit::SpawnFailed("no such file".into()), "spawn-failed"),
            (Wit::Other("an unclassified failure".into()), "other"),
            (Wit::Timeout, "timeout"),
            (
                Wit::OutputTooLarge((vec![0; 3], vec![0; 2])),
                "output-too-large",
            ),
        ];
        for (error, label) in cases {
            let collector = Collector::new(true);
            emit_command_audit(
                &collector.log().for_gadget("test-gadget"),
                "/bin/x",
                &[],
                &Err(Failure::Finished(error)),
                Some("why".into()),
                false,
                std::time::Instant::now(),
            );
            let records = audit(&collector);
            assert_eq!(records.len(), 1);
            assert_eq!(field(&records[0], "status"), label);
            assert_eq!(field(&records[0], "exit"), "-");
            assert_eq!(records[0].level, Level::Warn);
        }
    }

    #[test]
    fn a_command_with_incomplete_output_writes_a_warn_record_that_says_so() {
        let collector = Collector::new(true);
        let outcome = Ok(WitResult {
            exit_code: Some(0),
            signal: None,
            output_incomplete: false,
            props: vec![],
            stdout: b"done\n".to_vec(),
            stderr: Vec::new(),
        });

        emit_command_audit(
            &collector.log().for_gadget("test-gadget"),
            "/bin/sh",
            &[],
            &outcome,
            None,
            true,
            std::time::Instant::now(),
        );

        let records = audit(&collector);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(
            records[0].message,
            "/bin/sh incomplete-output: a process it started still held the output pipes"
        );
        assert_eq!(field(&records[0], "status"), "incomplete-output");
        assert_eq!(field(&records[0], "exit"), "0");
        assert_eq!(field(&records[0], "output"), "stdout=5b stderr=0b");
        assert_eq!(
            field(&records[0], "error"),
            "a process it started still held the output pipes"
        );
    }

    #[test]
    fn a_denied_command_writes_a_warn_record_with_the_chain_and_the_running_operation() {
        let collector = Collector::new(true);

        emit_command_audit(
            &collector.log().for_gadget("test-gadget").with_op(Some(OP)),
            "/bin/ls",
            &[],
            &denied(),
            Some("permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv".into()),
            false,
            std::time::Instant::now(),
        );

        let records = audit(&collector);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(
            records[0].message,
            "/bin/ls permission-denied: permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
        );
        assert_eq!(field(&records[0], "status"), "permission-denied");
        assert_eq!(
            field(&records[0], "error"),
            "permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
        );
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn with_the_console_off_the_file_shows_the_reason_and_hides_the_arguments() {
        let collector = Collector::new(false);
        let seen: std::sync::Arc<std::sync::Mutex<Vec<crate::console::FileRecord>>> =
            std::sync::Arc::default();
        let sink = std::sync::Arc::clone(&seen);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock().expect("never poisoned").push(record.clone());
        }));

        emit_command_audit(
            &collector.log().for_gadget("test-gadget"),
            "/bin/ls",
            &["--secret-argument".to_owned()],
            &denied(),
            Some("permission denied".into()),
            false,
            std::time::Instant::now(),
        );

        let records = seen.lock().expect("never poisoned").clone();
        assert_eq!(records.len(), 1);
        assert!(
            records[0].message.contains("permission-denied"),
            "{records:?}"
        );
        let argv = records[0]
            .fields
            .iter()
            .find(|(key, _)| key == "argv")
            .expect("the key is shown");
        assert_eq!(argv.1, "<hidden>");
        assert!(
            records[0].fields.iter().any(|(key, _)| key == "binary"),
            "the other fields are shown: {records:?}"
        );
        assert!(
            !format!("{records:?}").contains("--secret-argument"),
            "{records:?}"
        );
    }
}
