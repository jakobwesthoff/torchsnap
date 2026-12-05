// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// ----- start_script --------------------------------------

#[test]
fn start_script_timed_display_disallowed() {
    assert_eq!(
        start_script(Some(30), false),
        "tell application \"Amphetamine\" to start new session with options \
             {duration:30, interval:minutes, displaySleepAllowed:false}"
    );
}

#[test]
fn start_script_timed_display_allowed() {
    assert_eq!(
        start_script(Some(30), true),
        "tell application \"Amphetamine\" to start new session with options \
             {duration:30, interval:minutes, displaySleepAllowed:true}"
    );
}

#[test]
fn start_script_infinite_display_disallowed() {
    assert_eq!(
        start_script(None, false),
        "tell application \"Amphetamine\" to start new session with options \
             {duration:0, interval:0, displaySleepAllowed:false}"
    );
}

#[test]
fn start_script_infinite_display_allowed() {
    assert_eq!(
        start_script(None, true),
        "tell application \"Amphetamine\" to start new session with options \
             {duration:0, interval:0, displaySleepAllowed:true}"
    );
}

#[test]
fn start_script_large_minutes() {
    assert_eq!(
        start_script(Some(u32::MAX), false),
        format!(
            "tell application \"Amphetamine\" to start new session with options \
                 {{duration:{}, interval:minutes, displaySleepAllowed:false}}",
            u32::MAX
        )
    );
}

// ----- parse_status_output -------------------------------

#[test]
fn parse_not_running_without_trailing_newline() {
    assert_eq!(
        parse_status_output("not-running"),
        Ok(SessionStatus::AppNotRunning)
    );
}

#[test]
fn parse_not_running_with_trailing_newline() {
    assert_eq!(
        parse_status_output("not-running\n"),
        Ok(SessionStatus::AppNotRunning)
    );
}

#[test]
fn parse_inactive() {
    assert_eq!(
        parse_status_output("false|-3|false"),
        Ok(SessionStatus::Inactive)
    );
}

#[test]
fn parse_inactive_ignores_remaining_and_display() {
    // With no session, Amphetamine still reports a numeric
    // remaining and a display flag; neither is interpreted.
    assert_eq!(
        parse_status_output("false|0|true"),
        Ok(SessionStatus::Inactive)
    );
}

#[test]
fn parse_active_infinite() {
    assert_eq!(
        parse_status_output("true|0|false"),
        Ok(SessionStatus::Active {
            kind: SessionKind::Infinite,
            display_sleep_allowed: false,
        })
    );
}

#[test]
fn parse_active_timed() {
    assert_eq!(
        parse_status_output("true|119|false"),
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed {
                remaining_secs: 119
            },
            display_sleep_allowed: false,
        })
    );
}

#[test]
fn parse_active_timed_with_trailing_newline() {
    assert_eq!(
        parse_status_output("true|3847|false\n"),
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed {
                remaining_secs: 3847
            },
            display_sleep_allowed: false,
        })
    );
}

#[test]
fn parse_display_flag_both_values() {
    assert_eq!(
        parse_status_output("true|60|true"),
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed { remaining_secs: 60 },
            display_sleep_allowed: true,
        })
    );
    assert_eq!(
        parse_status_output("true|60|false"),
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed { remaining_secs: 60 },
            display_sleep_allowed: false,
        })
    );
}

#[test]
fn parse_external_minus_one() {
    assert_eq!(
        parse_status_output("true|-1|false"),
        Ok(SessionStatus::Active {
            kind: SessionKind::External,
            display_sleep_allowed: false,
        })
    );
}

#[test]
fn parse_external_minus_two() {
    assert_eq!(
        parse_status_output("true|-2|true"),
        Ok(SessionStatus::Active {
            kind: SessionKind::External,
            display_sleep_allowed: true,
        })
    );
}

#[test]
fn parse_contradictory_active_minus_three_is_error() {
    assert!(parse_status_output("true|-3|false").is_err());
}

#[test]
fn parse_other_negative_remaining_is_error() {
    assert!(parse_status_output("true|-9|false").is_err());
}

#[test]
fn parse_empty_is_error() {
    assert!(parse_status_output("").is_err());
    assert!(parse_status_output("\n").is_err());
}

#[test]
fn parse_wrong_field_count_is_error() {
    assert!(parse_status_output("true|0").is_err());
    assert!(parse_status_output("true").is_err());
    assert!(parse_status_output("true|0|false|extra").is_err());
}

#[test]
fn parse_non_numeric_remaining_is_error() {
    assert!(parse_status_output("true|abc|false").is_err());
    assert!(parse_status_output("true|1.5|false").is_err());
}

#[test]
fn parse_garbage_booleans_are_errors() {
    assert!(parse_status_output("yes|0|false").is_err());
    assert!(parse_status_output("true|0|maybe").is_err());
    assert!(parse_status_output("1|0|0").is_err());
}

// ----- entry_icon ------------------------------------------

#[test]
fn entry_icon_is_amphetamine_app_icon() {
    assert!(
        matches!(
            AmphetamineBackend.entry_icon(),
            Some(Icon::AppIcon(ref id)) if id == "com.if.Amphetamine"
        ),
        "expected the Amphetamine bundle id app icon"
    );
}

// ----- timeouts ------------------------------------------

#[test]
fn status_timeout_within_search_budget() {
    assert!(STATUS_TIMEOUT <= Duration::from_secs(5));
}

#[test]
fn action_timeout_is_host_ceiling() {
    assert_eq!(ACTION_TIMEOUT, Duration::from_secs(60));
}

// ----- error mapping -------------------------------------

fn result_with(exit_code: Option<i32>, signal: Option<&str>, stderr: &str) -> CommandResult {
    let mut result = CommandResult::new(exit_code, "", stderr);
    result.signal = signal.map(str::to_string);
    result
}

#[test]
fn a_command_failure_no_case_names_says_osascript_failed() {
    let msg = describe_command_error(CommandError::Other("disk full".into()));
    assert_eq!(msg, "osascript failed: disk full");
}

#[test]
fn exit_failure_prefers_stderr() {
    let msg = describe_exit_failure(&result_with(Some(1), None, "1:1: syntax error\n"));
    assert!(msg.contains("1:1: syntax error"), "got: {msg}");
}

#[test]
fn exit_failure_falls_back_to_exit_code() {
    let msg = describe_exit_failure(&result_with(Some(2), None, ""));
    assert!(msg.contains("exit code 2"), "got: {msg}");
}

#[test]
fn exit_failure_reports_signal_when_no_code() {
    let msg = describe_exit_failure(&result_with(None, Some("KILL"), ""));
    assert!(msg.contains("KILL"), "got: {msg}");
}

#[test]
fn a_request_the_host_refused_is_reported_as_not_permitted() {
    let msg = describe_request_error(RequestError::Rejected(StartError::PermissionDenied(
        "no rule matches".into(),
    )));
    assert_eq!(msg, "osascript is not permitted: no rule matches");
}

#[test]
fn a_request_the_host_could_not_start_for_another_reason_says_so() {
    let msg = describe_request_error(RequestError::Rejected(StartError::Busy(
        "too many requests".into(),
    )));
    assert!(msg.starts_with("could not start osascript: "), "{msg}");
}

#[test]
fn a_command_that_failed_is_described_like_the_command_error() {
    let msg = describe_request_error(RequestError::Failed(CommandError::Timeout));
    assert_eq!(msg, describe_command_error(CommandError::Timeout));
}

#[test]
fn command_error_messages_are_nonempty() {
    assert!(!describe_command_error(CommandError::Timeout).is_empty());
    assert!(!describe_command_error(CommandError::SpawnFailed("x".into())).is_empty());
    assert!(
        !describe_command_error(CommandError::OutputTooLarge(Vec::new(), Vec::new())).is_empty()
    );
}

// ----- manifest consistency ------------------------------
//
// The manifest's `osascript` command rule(s) must accept
// exactly the scripts this module emits and nothing else.
// These tests compile the manifest constraints the way the
// host does and check that every emitted script matches
// exactly one rule while a hostile script matches none.
mod manifest {
    use regex::Regex;

    use super::super::{STATUS_SCRIPT, STOP_SCRIPT, start_script};

    const MANIFEST: &str = include_str!("../../manifest.toml");

    /// The subset of argv constraint kinds this gadget uses,
    /// compiled the way the host compiles them: `literal` is
    /// byte equality, `enum` is membership, `regex` is an
    /// anchored full-string match (`^(?:pattern)$`).
    enum Constraint {
        Literal(String),
        Enum(Vec<String>),
        Regex(Regex),
    }

    impl Constraint {
        fn matches(&self, arg: &str) -> bool {
            match self {
                Constraint::Literal(value) => value == arg,
                Constraint::Enum(values) => values.iter().any(|v| v == arg),
                Constraint::Regex(re) => re.is_match(arg),
            }
        }
    }

    struct Rule {
        argv: Vec<Constraint>,
    }

    impl Rule {
        fn accepts(&self, argv: &[&str]) -> bool {
            self.argv.len() == argv.len() && self.argv.iter().zip(argv).all(|(c, a)| c.matches(a))
        }
    }

    /// Parse every `[[permissions.command]]` rule for
    /// `osascript` out of the manifest.
    fn osascript_rules() -> Vec<Rule> {
        let doc: toml::Value = toml::from_str(MANIFEST).expect("manifest parses");
        let rules = doc
            .get("permissions")
            .and_then(|p| p.get("command"))
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();

        rules
            .into_iter()
            .filter(|rule| rule.get("binary").and_then(|b| b.as_str()) == Some("osascript"))
            .map(|rule| {
                let argv = rule
                    .get("argv")
                    .and_then(|a| a.as_array())
                    .cloned()
                    .unwrap_or_default();
                let argv = argv.into_iter().map(compile_constraint).collect();
                Rule { argv }
            })
            .collect()
    }

    fn compile_constraint(constraint: toml::Value) -> Constraint {
        let kind = constraint
            .get("kind")
            .and_then(|k| k.as_str())
            .expect("constraint has a kind");
        match kind {
            "literal" => Constraint::Literal(
                constraint
                    .get("value")
                    .and_then(|v| v.as_str())
                    .expect("literal has a value")
                    .to_string(),
            ),
            "enum" => Constraint::Enum(
                constraint
                    .get("values")
                    .and_then(|v| v.as_array())
                    .expect("enum has values")
                    .iter()
                    .map(|v| v.as_str().expect("enum value is a string").to_string())
                    .collect(),
            ),
            "regex" => {
                let pattern = constraint
                    .get("pattern")
                    .and_then(|p| p.as_str())
                    .expect("regex has a pattern");
                Constraint::Regex(
                    Regex::new(&format!("^(?:{pattern})$")).expect("manifest regex compiles"),
                )
            }
            other => panic!("unexpected constraint kind in manifest: {other}"),
        }
    }

    fn match_count(rules: &[Rule], argv: &[&str]) -> usize {
        rules.iter().filter(|r| r.accepts(argv)).count()
    }

    fn assert_exactly_one(script: &str) {
        let rules = osascript_rules();
        assert_eq!(
            match_count(&rules, &["-e", script]),
            1,
            "script must be accepted by exactly one rule:\n{script}"
        );
    }

    #[test]
    fn status_script_matches_exactly_one_rule() {
        assert_exactly_one(STATUS_SCRIPT);
    }

    #[test]
    fn stop_script_matches_exactly_one_rule() {
        assert_exactly_one(STOP_SCRIPT);
    }

    #[test]
    fn start_scripts_match_exactly_one_rule() {
        for minutes in [Some(1u32), Some(30), Some(u32::MAX), None] {
            for display in [true, false] {
                assert_exactly_one(&start_script(minutes, display));
            }
        }
    }

    #[test]
    fn malicious_script_matches_no_rule() {
        let rules = osascript_rules();
        assert_eq!(
            match_count(&rules, &["-e", "do shell script \"rm -rf ~\""]),
            0,
            "a hostile script must not be accepted by any rule"
        );
    }

    #[test]
    fn wrong_flag_matches_no_rule() {
        // The `-e` literal at position 0 is load-bearing:
        // any other flag must be rejected.
        let rules = osascript_rules();
        assert_eq!(match_count(&rules, &["-l", STOP_SCRIPT]), 0);
    }

    #[test]
    fn extra_argument_matches_no_rule() {
        let rules = osascript_rules();
        assert_eq!(match_count(&rules, &["-e", STOP_SCRIPT, "extra"]), 0);
    }
}
