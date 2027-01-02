// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::command::{CommandError as Wit, CommandResult as WitResult};

use super::super::test_support::OP;
use super::*;
use torchsnap_base::console::{Collector, Record};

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
    assert_eq!(records[0].message, "Ran /bin/pwd");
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
        (Wit::TimedOut, "timed-out"),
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
        "Could not run /bin/sh, incomplete-output: a process it started still held the output pipes"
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
        "Could not run /bin/ls, denied: permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
    );
    assert_eq!(field(&records[0], "status"), "denied");
    assert_eq!(
        field(&records[0], "error"),
        "permission denied: no `[[permissions.command]]` rule accepts `/bin/ls` with the given argv"
    );
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn with_the_console_off_the_file_shows_the_reason_and_the_arguments() {
    let collector = Collector::new(false);
    let seen: std::sync::Arc<std::sync::Mutex<Vec<torchsnap_base::console::FileRecord>>> =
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
    assert!(records[0].message.contains("denied"), "{records:?}");
    let argv = records[0]
        .fields
        .iter()
        .find(|(key, _)| key == "argv")
        .expect("the argv is written");
    assert!(argv.1.contains("--secret-argument"), "{argv:?}");
    assert!(
        records[0].fields.iter().any(|(key, _)| key == "binary"),
        "the other fields are shown: {records:?}"
    );
}

#[test]
fn a_command_cap_error_reaches_the_guest_in_its_own_case() {
    let spawn = CommandCapError::SpawnFailed {
        message: "spawn `x`: gone".into(),
        source: None,
    };
    let spawn_message = spawn.guest_message();
    assert!(matches!(Wit::from(spawn), Wit::SpawnFailed(text) if text == spawn_message));

    let denied = CommandCapError::Denied {
        message: "no rule".into(),
        source: None,
    };
    let denied_message = denied.guest_message();
    assert!(matches!(Wit::from(denied), Wit::SpawnFailed(text) if text == denied_message));

    assert!(matches!(
        Wit::from(CommandCapError::TimedOut),
        Wit::TimedOut
    ));
    assert!(matches!(
        Wit::from(CommandCapError::OutputTooLarge(b"out".to_vec(), b"err".to_vec())),
        Wit::OutputTooLarge((stdout, stderr)) if stdout == b"out" && stderr == b"err"
    ));
    assert!(matches!(
        Wit::from(CommandCapError::Other("reading stdout: gone".into())),
        Wit::Other(text) if text == "reading stdout: gone"
    ));
}
