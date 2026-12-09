// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_services::host_api::commands::types::Action;
use torchsnap_ui_kit::Icon;

/// A script runner for tests that never reach a script. Only the macOS
/// command list takes one.
#[cfg(target_os = "macos")]
struct NoScripts;

#[cfg(target_os = "macos")]
impl ScriptRunner for NoScripts {
    fn run_script(&self, script: &str) -> anyhow::Result<()> {
        anyhow::bail!("no script expected, got {script}")
    }
}

struct FakeCommand {
    available: bool,
}

impl SystemCommand for FakeCommand {
    fn id(&self) -> &str {
        "fake"
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Fake".into(),
            subtitle: None,
            icon: Some(Icon::HeroIcon("bolt".into())),
            keywords: vec![],
            actions: run_on_enter(self.id(), "Run"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

fn gadget_with(commands: Vec<Box<dyn SystemCommand>>) -> SystemCommandsGadget {
    SystemCommandsGadget {
        caps: Arc::new(ProvisionedCaps {
            opener: None,
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        }),
        commands,
    }
}

#[test]
fn run_on_enter_puts_the_command_id_in_the_primary_slot() {
    let actions = run_on_enter("sleep", "Sleep");
    assert_eq!(
        actions.primary,
        Some(Action::labeled("Sleep", RunCommand("sleep".into())))
    );
    assert_eq!(actions.iter().count(), 1);
}

/// Restart, Shut Down, Log Out and Empty Trash cannot be taken back,
/// so the launcher asks first when the user turned that on.
#[cfg(target_os = "macos")]
#[test]
fn the_commands_that_cannot_be_undone_are_destructive() {
    let mut destructive: Vec<String> = system_commands(Arc::new(NoScripts))
        .iter()
        .filter(|command| {
            command
                .entry()
                .actions
                .iter()
                .any(|(_, action)| action.destructive)
        })
        .map(|command| command.id().to_owned())
        .collect();
    destructive.sort();
    assert_eq!(
        destructive,
        ["empty-trash", "log-out", "restart", "shutdown"]
    );
}

#[test]
fn only_available_commands_become_entries() {
    let gadget = gadget_with(vec![
        Box::new(FakeCommand { available: true }),
        Box::new(FakeCommand { available: false }),
    ]);
    assert_eq!(Search::entries(&gadget).len(), 1);
}

#[test]
fn execute_runs_the_command_with_the_id() {
    let gadget = gadget_with(vec![Box::new(FakeCommand { available: true })]);
    let outcome = Search::execute(&gadget, RunCommand("fake".into())).expect("runs");
    assert_eq!(outcome, NativeOutcome::none());
}

#[test]
fn execute_rejects_an_unknown_id() {
    let gadget = gadget_with(vec![]);
    let error = Search::execute(&gadget, RunCommand("gone".into())).expect_err("unknown");
    assert_eq!(error.to_string(), "unknown system command: gone");
}
