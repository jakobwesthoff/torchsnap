// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use torchsnap_base::app_dirs::OwnDir;
use torchsnap_gadget_manifest::CommandPermissionDef;

use super::*;
use crate::caps::command_profile::CommandProfile;
use crate::gadget_source::argv_matcher::{self, CompiledCommandRule};

/// The profile of macOS, whose values the tests were written against.
pub(super) fn macos_profile() -> CommandProfile {
    CommandProfile::macos(std::env::temp_dir())
}

/// A cap over `/bin/pwd`, `/bin/ls -A` and `/bin/sh -c <script>`,
/// with the gadget's data directory in the host layout below
/// `root`.
pub(super) fn spawning_cap(root: &std::path::Path) -> CommandCap {
    use argv_matcher::CompiledArgvConstraint as C;
    let paths = gadget_paths(root, "spawner");
    CommandCap::from_compiled_rules(
        vec![
            CompiledCommandRule {
                binary: "/bin/pwd".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/bin/ls".into(),
                argv: vec![C::Literal("-A".into())],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/bin/sh".into(),
                argv: vec![C::Literal("-c".into()), C::AnyString],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/usr/bin/env".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
        ],
        paths.gadget_data,
    )
}

#[cfg(unix)]
pub(super) fn stdout_line(result: &CommandResult) -> String {
    String::from_utf8_lossy(&result.stdout)
        .trim_end()
        .to_string()
}

/// A cap whose spawn directories go below a base the test owns,
/// so the test can see whether a run leaves anything behind.
pub(super) fn cap_with_spawn_base(root: &std::path::Path) -> (CommandCap, PathBuf) {
    let base = root.join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    (spawning_cap(root).with_spawn_base(base.clone()), base)
}

pub(super) fn entries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// Paths for a gadget whose data directory follows the host's
/// `<app data>/gadget-home/<id>/` layout below `root`.
pub(super) fn gadget_paths(
    root: &std::path::Path,
    gadget_id: &str,
) -> torchsnap_base::paths::GadgetPaths {
    torchsnap_base::paths::GadgetPaths {
        platform: std::sync::Arc::new(torchsnap_base::paths::PlatformPaths {
            home: root.join("home"),
            xdg_config: root.join("home/Library/Application Support"),
            xdg_data: root.join("home/Library/Application Support"),
        }),
        gadget_data: root.join("app-data/gadget-home").join(gadget_id),
        gadget_archive: root
            .join("app-data/gadgets")
            .join(format!("{gadget_id}.torchsnap")),
    }
}

pub(super) fn options(args: &[&str]) -> CommandOptions {
    CommandOptions {
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: None,
        env: vec![],
        stdin: None,
        timeout_ms: Some(5_000),
        max_output_bytes: None,
    }
}

/// Torchsnap's own directories below `root`, laid out as a profile
/// lays them out: `app-data`, `cache` and `logs`.
pub(super) fn own_dirs(root: &std::path::Path) -> Vec<OwnDir> {
    vec![
        OwnDir::Data(root.join("app-data")),
        OwnDir::Config(root.join("config")),
        OwnDir::Cache(root.join("cache")),
        OwnDir::Logs(root.join("logs")),
    ]
}

/// `root/app-data` with the gadget's data, another gadget's data and
/// the installed packages, created.
pub(super) fn app_data(root: &std::path::Path) -> PathBuf {
    let app_data = root.join("app-data");
    for dir in ["gadget-home/w/sql", "gadget-home/other", "gadgets"] {
        std::fs::create_dir_all(app_data.join(dir)).expect("app data dirs");
    }
    app_data
}

/// A rule whose root contains the app data (here: the test root).
pub(super) fn broad_cap(root: &std::path::Path) -> CommandCap {
    cap_from_rule(
        root,
        &format!(
            "cwd = \"{}\"\nargv = [{{ kind = \"rest\", constraint = {{ kind = \"path-under\", root = \"{}\" }} }}]\n[permissions.command.env]\nGIT_DIR = {{ kind = \"path-under\", root = \"{}\" }}",
            root.display(),
            root.display(),
            root.display()
        ),
        &gadget_paths(root, "w"),
    )
    .expect("a root containing the app data loads")
}

/// A cap over `/bin/pwd` whose one rule declares `rule_cwd`, for a
/// gadget laid out below `root` (home at `root/home`).
pub(super) fn pwd_cap(root: &std::path::Path, rule_cwd: Option<&str>) -> CommandCap {
    let paths = gadget_paths(root, "pwd");
    let rule = CommandPermissionDef {
        binary: "/bin/pwd".into(),
        argv: vec![],
        cwd: rule_cwd.map(str::to_string),
        timeout_ms_max: None,
        max_output_bytes: None,
        max_stdin_bytes: None,
        env: Default::default(),
    };
    CommandCap::new(&[rule], &paths, &own_dirs(root), macos_profile()).expect("rule compiles")
}

pub(super) fn with_cwd(cwd: &std::path::Path) -> CommandOptions {
    let mut opts = options(&[]);
    opts.cwd = Some(cwd.to_string_lossy().into_owned());
    opts
}

/// `root/home/projects`, created, as the rule root
/// `${home}/projects` resolves it.
pub(super) fn projects(root: &std::path::Path) -> PathBuf {
    let projects = root.join("home/projects");
    std::fs::create_dir_all(&projects).expect("projects dir");
    projects
}

pub(super) fn assert_denied(result: Result<CommandResult, CommandCapError>) {
    assert!(
        matches!(result, Err(CommandCapError::Denied { .. })),
        "expected Denied, got {result:?}"
    );
}

/// Compile one rule (TOML body below `binary = "/bin/pwd"`) for the
/// gadget `w` laid out below `root` (app data at `root/app-data`).
pub(super) fn cap_from_rule(
    root: &std::path::Path,
    body: &str,
    paths: &torchsnap_base::paths::GadgetPaths,
) -> anyhow::Result<CommandCap> {
    let manifest = torchsnap_gadget_manifest::Manifest::parse(&format!(
        r#"
            [gadget]
            id = "w"
            name = "W"
            description = "W"
            version = "0.1.0"
            wasm = "w.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
            [[permissions.command]]
            binary = "/bin/pwd"
            {body}
            "#
    ))?;
    let rules = manifest.permissions.expect("permissions").command;
    CommandCap::new(&rules, paths, &own_dirs(root), macos_profile())
}

/// A test's blocking view of `start`: runs the command to its end.
pub(super) trait RunForTests {
    fn run(&self, binary: &str, options: CommandOptions) -> Result<CommandResult, CommandCapError>;
}

impl RunForTests for CommandCap {
    fn run(&self, binary: &str, options: CommandOptions) -> Result<CommandResult, CommandCapError> {
        let prepared = self.prepare(binary, options)?;
        // The sender is dropped at once: nothing can ask a blocking run
        // to stop, and a dropped sender never fires the receiver.
        let (_, never_killed) = tokio::sync::oneshot::channel();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(prepared.execute(never_killed))
        })
    }
}
