// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn run_tool_succeeds_on_zero_exit() {
    run_tool(&mut Command::new("true"), "run true").expect("true exits 0");
}

#[test]
fn run_tool_fails_on_non_zero_exit_with_stderr() {
    let err = run_tool(
        Command::new("sh").args(["-c", "echo 'no drive found' >&2; exit 3"]),
        "eject disc via drutil",
    )
    .expect_err("exit 3 is a failure");
    let message = format!("{err:#}");
    assert!(message.contains("eject disc via drutil"), "{message}");
    assert!(message.contains("exit status: 3"), "{message}");
    assert!(message.contains("no drive found"), "{message}");
}

#[test]
fn run_tool_fails_when_the_tool_is_missing() {
    let err = run_tool(
        &mut Command::new("torchsnap-test-no-such-tool"),
        "run a missing tool",
    )
    .expect_err("spawn fails");
    assert!(format!("{err:#}").contains("run a missing tool"));
}

/// Hands every script to the test, and fails the ones it is told to.
struct RecordingScripts {
    scripts: std::sync::Mutex<Vec<String>>,
    fail_with: Option<&'static str>,
}

impl RecordingScripts {
    fn new(fail_with: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            scripts: std::sync::Mutex::new(Vec::new()),
            fail_with,
        })
    }

    fn scripts(&self) -> Vec<String> {
        self.scripts.lock().expect("not poisoned").clone()
    }
}

impl ScriptRunner for RecordingScripts {
    fn run_script(&self, script: &str) -> anyhow::Result<()> {
        self.scripts
            .lock()
            .expect("not poisoned")
            .push(script.to_owned());
        match self.fail_with {
            Some(message) => anyhow::bail!(message),
            None => Ok(()),
        }
    }
}

#[test]
fn each_scripted_command_runs_its_script_through_the_runner() {
    let scripts = RecordingScripts::new(None);
    let commands = system_commands(scripts.clone());

    for id in [
        "sleep",
        "restart",
        "shutdown",
        "log-out",
        "toggle-appearance",
        "empty-trash",
    ] {
        let command = commands
            .iter()
            .find(|command| command.id() == id)
            .unwrap_or_else(|| panic!("{id} is a macOS command"));
        command.execute().expect("the runner succeeds");
    }

    assert_eq!(
        scripts.scripts(),
        [
            r#"tell application "System Events" to sleep"#,
            r#"tell application "System Events" to restart"#,
            r#"tell application "System Events" to shut down"#,
            r#"tell application "System Events" to log out"#,
            r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#,
            r#"tell application "Finder" to empty trash"#,
        ]
    );
}

#[test]
fn a_failing_script_fails_the_command_with_the_runners_words() {
    let scripts = RecordingScripts::new(Some("osascript failed: not allowed"));
    let commands = system_commands(scripts);
    let sleep = commands
        .iter()
        .find(|command| command.id() == "sleep")
        .expect("sleep is a macOS command");

    let error = sleep.execute().expect_err("the runner fails");

    assert_eq!(format!("{error:#}"), "osascript failed: not allowed");
}
