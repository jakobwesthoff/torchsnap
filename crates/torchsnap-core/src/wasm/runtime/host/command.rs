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

use std::sync::Arc;

use crate::caps::{CommandCapError, CommandOptions, CommandResult};
use crate::console::{Level, Log, Value};
use crate::wasm::bindings;

use super::super::GadgetState;

// =========================================================
// From impls: WIT → Cap (inputs)
// =========================================================

impl From<bindings::torchsnap::host::command_types::CommandOptions> for CommandOptions {
    fn from(o: bindings::torchsnap::host::command_types::CommandOptions) -> Self {
        CommandOptions {
            args: o.args,
            cwd: o.cwd,
            env: o.env,
            stdin: o.stdin,
            timeout_ms: o.timeout_ms,
            max_output_bytes: o.max_output_bytes,
        }
    }
}

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<CommandResult> for bindings::torchsnap::host::command_types::CommandResult {
    fn from(r: CommandResult) -> Self {
        Self {
            exit_code: r.exit_code,
            signal: r.signal,
            timed_out: r.timed_out,
            stdout: r.stdout,
            stderr: r.stderr,
        }
    }
}

impl From<CommandCapError> for bindings::torchsnap::host::command_types::CommandError {
    fn from(e: CommandCapError) -> Self {
        match e {
            CommandCapError::PermissionDenied { .. } => Self::PermissionDenied(e.guest_message()),
            CommandCapError::SpawnFailed { .. } => Self::SpawnFailed(e.guest_message()),
            CommandCapError::Timeout => Self::Timeout,
            CommandCapError::OutputTooLarge(stdout, stderr) => {
                Self::OutputTooLarge((stdout, stderr))
            }
        }
    }
}

// =========================================================
// Host trait impl
// =========================================================

/// The timeout the host applies to a command that names none.
const DEFAULT_COMMAND_TIMEOUT_MS: u32 = 10_000;

pub(super) const TARGET: &str = "gadget.cap.command";

/// What the gadget and the record say when the gadget has no command rules.
pub(super) const NO_RULES: &str = "no `[[permissions.command]]` rules declared";

impl bindings::torchsnap::host::command::Host for GadgetState {
    fn run(
        &mut self,
        binary: String,
        options: bindings::torchsnap::host::command_types::CommandOptions,
    ) -> Result<
        bindings::torchsnap::host::command_types::CommandResult,
        bindings::torchsnap::host::command_types::CommandError,
    > {
        use bindings::torchsnap::host::command_types::CommandError as WitErr;

        // Clone the command cap Arc before accessing other self fields.
        // `self.caps()` borrows self, so we clone the Arc first to release
        // the borrow before accessing `self.gadget_id` and `self.console`.
        let Some(command_cap) = self.caps.command.as_ref().map(Arc::clone) else {
            self.log_cap_error(TARGET, "run", &NO_RULES);
            return Err(WitErr::PermissionDenied(NO_RULES.into()));
        };

        let argv_clone = options.args.clone();
        let mut native_options: CommandOptions = options.into();
        native_options.timeout_ms =
            self.timeout_within_ceiling(native_options.timeout_ms, DEFAULT_COMMAND_TIMEOUT_MS);

        let console = self.console.with_op(self.current_op);
        let started = std::time::Instant::now();

        let wait = self.budget.host_wait();
        let outcome = command_cap.run(&binary, native_options);
        drop(wait);

        // Convert to WIT types for audit logging, which
        // operates on WIT-level result types.
        let wit_outcome = match &outcome {
            Ok(r) => Ok(bindings::torchsnap::host::command_types::CommandResult {
                exit_code: r.exit_code,
                signal: r.signal.clone(),
                timed_out: r.timed_out,
                stdout: r.stdout.clone(),
                stderr: r.stderr.clone(),
            }),
            Err(e) => Err(match e {
                CommandCapError::PermissionDenied { .. } => {
                    WitErr::PermissionDenied(e.guest_message())
                }
                CommandCapError::SpawnFailed { .. } => WitErr::SpawnFailed(e.guest_message()),
                CommandCapError::Timeout => WitErr::Timeout,
                CommandCapError::OutputTooLarge(stdout, stderr) => {
                    WitErr::OutputTooLarge((stdout.clone(), stderr.clone()))
                }
            }),
        };

        let chain = outcome.as_ref().err().map(CommandCapError::log_text);
        emit_command_audit(&console, &binary, &argv_clone, &wit_outcome, chain, started);

        outcome.map(|r| r.into()).map_err(|e| e.into())
    }
}

// =========================================================
// Audit logging
// =========================================================

pub(super) fn emit_command_audit(
    console: &Log,
    binary: &str,
    argv: &[String],
    outcome: &Result<
        bindings::torchsnap::host::command_types::CommandResult,
        bindings::torchsnap::host::command_types::CommandError,
    >,
    error: Option<String>,
    started: std::time::Instant,
) {
    use bindings::torchsnap::host::command_types::CommandError as WitErr;

    let duration = started.elapsed();

    let (status_label, exit_label, output_label) = match outcome {
        Ok(result) => {
            let exit = result
                .exit_code
                .map(|c| c.to_string())
                .or_else(|| result.signal.clone())
                .unwrap_or_else(|| "?".to_string());
            (
                "ok".to_string(),
                exit,
                format!(
                    "stdout={}b stderr={}b",
                    result.stdout.len(),
                    result.stderr.len()
                ),
            )
        }
        Err(WitErr::PermissionDenied(_)) => (
            "permission-denied".to_string(),
            "-".to_string(),
            "-".to_string(),
        ),
        Err(WitErr::SpawnFailed(_)) => {
            ("spawn-failed".to_string(), "-".to_string(), "-".to_string())
        }
        Err(WitErr::Timeout) => ("timeout".to_string(), "-".to_string(), "-".to_string()),
        Err(WitErr::OutputTooLarge((stdout, stderr))) => (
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
    use std::path::Path;
    use std::sync::Arc;

    use bindings::torchsnap::host::command::Host;
    use bindings::torchsnap::host::command_types::{
        CommandError as Wit, CommandOptions as WitOptions,
    };

    use super::super::test_support::{OP, edit_caps, failures, state_with_console};
    use super::*;
    use crate::caps::CommandCap;
    use crate::console::{Collector, Record};
    use crate::wasm::argv_matcher::CompiledCommandRule;

    const TARGET: &str = "gadget.cap.command";

    fn no_options() -> WitOptions {
        WitOptions {
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            stdin: None,
            timeout_ms: None,
            max_output_bytes: None,
        }
    }

    /// A state that may run `/bin/pwd` with no arguments and nothing else.
    fn state_allowing_pwd(collector: &Collector, root: &Path) -> GadgetState {
        let spawn_base = root.join("spawn");
        std::fs::create_dir_all(&spawn_base).expect("spawn base");
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/pwd".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
            }],
            root.join("data"),
        )
        .with_spawn_base(spawn_base);
        let mut state = state_with_console(collector);
        edit_caps(&mut state, |caps| caps.command = Some(Arc::new(cap)));
        state
    }

    /// A state that may run `/bin/sleep 20` and nothing else.
    fn state_allowing_a_long_sleep(collector: &Collector, root: &Path) -> GadgetState {
        use crate::wasm::argv_matcher::CompiledArgvConstraint;

        let spawn_base = root.join("spawn");
        std::fs::create_dir_all(&spawn_base).expect("spawn base");
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/sleep".into(),
                argv: vec![CompiledArgvConstraint::Literal("20".into())],
                cwd: None,
                env: vec![],
            }],
            root.join("data"),
        )
        .with_spawn_base(spawn_base);
        let mut state = state_with_console(collector);
        edit_caps(&mut state, |caps| caps.command = Some(Arc::new(cap)));
        state
    }

    /// A state that may run `/bin/sleep 0.3` and nothing else.
    fn state_allowing_a_short_sleep(collector: &Collector, root: &Path) -> GadgetState {
        use crate::wasm::argv_matcher::CompiledArgvConstraint;

        let spawn_base = root.join("spawn");
        std::fs::create_dir_all(&spawn_base).expect("spawn base");
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/sleep".into(),
                argv: vec![CompiledArgvConstraint::Literal("0.3".into())],
                cwd: None,
                env: vec![],
            }],
            root.join("data"),
        )
        .with_spawn_base(spawn_base);
        let mut state = state_with_console(collector);
        edit_caps(&mut state, |caps| caps.command = Some(Arc::new(cap)));
        state
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_is_stopped_at_what_the_call_has_left_of_its_ceiling() {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(true);
        let mut state = state_allowing_a_long_sleep(&collector, root.path());
        let half_second = std::time::Duration::from_millis(250);
        state
            .budget
            .start(std::time::Instant::now(), half_second, half_second);
        let started = std::time::Instant::now();

        let error = state
            .run(
                "/bin/sleep".into(),
                WitOptions {
                    args: vec!["20".into()],
                    ..no_options()
                },
            )
            .expect_err("20 s of sleep is past the call's ceiling");

        assert!(matches!(error, Wit::Timeout), "{error:?}");
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "ran {elapsed:?}, the command's own default of 10 s and not the call's ceiling"
        );
    }

    fn audit(collector: &Collector) -> Vec<Arc<Record>> {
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

    #[tokio::test(flavor = "multi_thread")]
    async fn a_call_that_works_writes_a_trace_audit_record() {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(true);
        let mut state = state_allowing_pwd(&collector, root.path());

        state
            .run("/bin/pwd".into(), no_options())
            .expect("pwd runs");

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
        assert!(field(&records[0], "output").starts_with("stdout="));
        assert!(!records[0].fields.iter().any(|(name, _)| name == "error"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_call_writes_a_warn_audit_record_and_the_gadget_gets_the_old_text() {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(true);
        let mut state = state_allowing_pwd(&collector, root.path());

        let error = state
            .run("/bin/ls".into(), no_options())
            .expect_err("no rule accepts ls");

        let Wit::PermissionDenied(message) = error else {
            panic!("expected PermissionDenied, got {error:?}");
        };
        assert_eq!(
            message,
            "no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
        );
        let records = audit(&collector);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(
            records[0].message,
            "/bin/ls permission-denied: permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
        );
        assert_eq!(field(&records[0], "status"), "permission-denied");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_call_has_its_chain_and_the_running_operation_in_its_audit_record() {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(true);
        let mut state = state_allowing_pwd(&collector, root.path());

        state
            .run("/bin/ls".into(), no_options())
            .expect_err("no rule accepts ls");

        let records = audit(&collector);
        assert_eq!(
            field(&records[0], "error"),
            "permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
        );
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn a_gadget_without_command_rules_is_denied_as_before_and_it_is_recorded() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        let error = state
            .run("/bin/pwd".into(), no_options())
            .expect_err("no rules at all");

        assert!(
            matches!(
                &error,
                Wit::PermissionDenied(message)
                    if message == "no `[[permissions.command]]` rules declared"
            ),
            "{error:?}"
        );
        let records = failures(&collector, TARGET);
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "run failed: no `[[permissions.command]]` rules declared"
        );
        assert_eq!(records[0].op, Some(OP));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_command_with_the_console_off_reaches_the_file_with_its_reason_and_a_hidden_argv()
     {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(false);
        let seen: Arc<std::sync::Mutex<Vec<crate::console::FileRecord>>> = Arc::default();
        let sink = Arc::clone(&seen);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock().expect("never poisoned").push(record.clone());
        }));
        let mut state = state_allowing_pwd(&collector, root.path());
        let mut options = no_options();
        options.args = vec!["--secret-argument".to_owned()];

        state
            .run("/bin/ls".into(), options)
            .expect_err("no rule accepts ls");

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

    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_is_credited_as_waiting() {
        let root = tempfile::tempdir().expect("tempdir");
        let collector = Collector::new(true);
        let mut state = state_allowing_a_short_sleep(&collector, root.path());
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(5),
        );

        state
            .run(
                "/bin/sleep".into(),
                WitOptions {
                    args: vec!["0.3".into()],
                    ..no_options()
                },
            )
            .expect("sleep runs");

        let left = state
            .budget
            .guest_time_left(std::time::Instant::now())
            .expect("a call runs");
        assert!(
            left > std::time::Duration::from_millis(900),
            "{left:?} of 1 s are left: the 300 ms wait was charged as guest time"
        );
    }
}
