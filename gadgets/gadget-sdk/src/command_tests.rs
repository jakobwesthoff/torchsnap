// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
        (wit::CommandError::TimedOut, CommandError::TimedOut),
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
fn the_timeout_is_a_duration_and_the_host_record_counts_milliseconds() {
    let (_, options) = run("osascript")
        .timeout(Duration::from_millis(1500))
        .into_parts();
    assert_eq!(options.timeout, Some(Duration::from_millis(1500)));
    assert_eq!(wit::CommandOptions::from(options).timeout_ms, Some(1500));

    let (_, options) = run("osascript").into_parts();
    assert_eq!(options.timeout, None);
    assert_eq!(wit::CommandOptions::from(options).timeout_ms, None);
}

#[test]
fn a_timeout_beyond_the_host_record_saturates_to_its_largest_value() {
    let (_, options) = run("osascript")
        .timeout(Duration::from_secs(u64::from(u32::MAX)))
        .into_parts();
    assert_eq!(
        wit::CommandOptions::from(options).timeout_ms,
        Some(u32::MAX)
    );
}

#[test]
fn a_host_record_timeout_reads_back_as_a_duration() {
    let (_, options) = run("osascript").into_parts();
    let mut wit = wit::CommandOptions::from(options);
    wit.timeout_ms = Some(250);
    assert_eq!(
        CommandOptions::from(wit).timeout,
        Some(Duration::from_millis(250))
    );
}

#[test]
fn a_failure_says_what_went_wrong() {
    assert_eq!(CommandError::TimedOut.to_string(), "the command timed out");
}
