// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// Stand-ins for `gio` and `systemd-run` in a temp folder. Each appends a
/// line to `calls`: its name, its process id, its session id and its
/// arguments. The `systemd-run` stand-in then runs what follows its `--`.
struct Programs {
    dir: tempfile::TempDir,
}

impl Programs {
    fn new() -> Self {
        let programs = Self {
            dir: tempfile::tempdir().expect("a temp dir"),
        };
        programs.write("gio", "exit 0");
        programs.write(
            "systemd-run",
            "while [ \"$1\" != \"--\" ]; do shift; done\nshift\nexec \"$@\"",
        );
        programs
    }

    /// Writes the stand-in `name`, which records its call and then runs
    /// `rest`. Field 6 of `/proc/<pid>/stat` is the session id.
    fn write(&self, name: &str, rest: &str) {
        let path = self.path(name);
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\n\
                 read -r pid command state parent group session more < /proc/$$/stat\n\
                 echo \"${{0##*/}} $pid $session $*\" >> \"${{0%/*}}/calls\"\n\
                 {rest}\n"
            ),
        )
        .expect("the stand-in is written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("the stand-in is executable");
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Each call as its name, whether it led its own session, and its
    /// arguments.
    fn calls(&self) -> Vec<(String, bool, String)> {
        std::fs::read_to_string(self.path("calls"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let mut fields = line.splitn(4, ' ');
                let mut next = || fields.next().unwrap_or_default().to_owned();
                let (name, pid, session, arguments) = (next(), next(), next(), next());
                (name, pid == session, arguments)
            })
            .collect()
    }

    fn launcher(&self, scope: bool) -> GioLaunch {
        GioLaunch {
            gio: self.path("gio"),
            scope: scope.then(|| self.path("systemd-run")),
            own_variables: Vec::new(),
        }
    }
}

const CALCULATOR: &str = "/usr/share/applications/org.gnome.Calculator.desktop";

#[test]
fn without_systemd_gio_launches_the_file_in_a_session_of_its_own() {
    let programs = Programs::new();

    programs
        .launcher(false)
        .launch(Path::new(CALCULATOR), &OpenLimit::none())
        .expect("gio succeeds");

    assert_eq!(
        programs.calls(),
        [("gio".to_owned(), true, format!("launch {CALCULATOR}"))]
    );
}

#[test]
fn with_systemd_gio_runs_in_a_scope_of_its_own() {
    let programs = Programs::new();

    programs
        .launcher(true)
        .launch(Path::new(CALCULATOR), &OpenLimit::none())
        .expect("gio succeeds");

    let gio = programs.path("gio");
    assert_eq!(
        programs.calls(),
        [
            (
                "systemd-run".to_owned(),
                true,
                format!(
                    "--user --scope --collect -- {} launch {CALCULATOR}",
                    gio.display()
                )
            ),
            // `exec` keeps the process and with it the session.
            ("gio".to_owned(), true, format!("launch {CALCULATOR}")),
        ]
    );
}

/// A launched app writes to its own output, not into Torchsnap's log:
/// gio and the app it starts inherit their standard output and error.
#[test]
fn the_launched_app_writes_nothing_into_torchsnaps_output() {
    let programs = Programs::new();
    programs.write(
        "gio",
        "[ /proc/$$/fd/1 -ef /dev/null ] && [ /proc/$$/fd/2 -ef /dev/null ] \\\n\
         && echo quiet > \"${0%/*}/output\"",
    );

    programs
        .launcher(true)
        .launch(Path::new(CALCULATOR), &OpenLimit::none())
        .expect("gio succeeds");

    assert_eq!(
        std::fs::read_to_string(programs.path("output")).unwrap_or_default(),
        "quiet\n",
        "gio's output and error go to /dev/null"
    );
}

#[test]
fn a_failing_gio_is_an_error_that_names_it() {
    let programs = Programs::new();
    programs.write("gio", "exit 2");

    let error = programs
        .launcher(false)
        .launch(Path::new(CALCULATOR), &OpenLimit::none())
        .expect_err("gio fails");

    let text = format!("{:#}", anyhow::Error::new(error));
    assert!(text.contains("AppLauncher::launch"), "{text}");
    assert!(text.contains("gio exited with"), "{text}");
}

#[test]
fn the_launched_app_gets_the_environment_without_torchsnaps_own_variables() {
    let launcher = GioLaunch {
        gio: PathBuf::from("/usr/bin/gio"),
        scope: None,
        own_variables: vec![
            "TORCHSNAP_PROFILE_DIR".into(),
            "TORCHSNAP_TEST_INSTANCE".into(),
        ],
    };

    let command = launcher.command(Path::new(CALCULATOR));

    let removed: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_owned())
        .collect();
    assert_eq!(
        removed,
        ["TORCHSNAP_PROFILE_DIR", "TORCHSNAP_TEST_INSTANCE"]
    );
    assert_eq!(command.get_envs().count(), 2, "nothing else changes");
}

#[test]
fn a_session_without_gio_has_no_launcher() {
    let session = LinuxSession {
        systemd_run: Some(PathBuf::from("/usr/bin/systemd-run")),
        ..LinuxSession::default()
    };
    assert!(GioLaunch::from_session(&session).is_none());

    let with_gio = LinuxSession {
        gio: Some(PathBuf::from("/usr/bin/gio")),
        own_variables: vec!["TORCHSNAP_PROFILE_DIR".into()],
        ..session
    };
    let launcher = GioLaunch::from_session(&with_gio).expect("gio is there");
    assert_eq!(launcher.gio, PathBuf::from("/usr/bin/gio"));
    assert_eq!(launcher.scope, Some(PathBuf::from("/usr/bin/systemd-run")));
    assert_eq!(launcher.own_variables, ["TORCHSNAP_PROFILE_DIR"]);
}
