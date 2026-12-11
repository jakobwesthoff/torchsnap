// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::*;

/// A folder of stand-ins for the launchers of the `open` crate's list,
/// which the opener finds through a `PATH` of only this folder. Each
/// stand-in appends its name and arguments to `calls`.
struct Launchers {
    dir: tempfile::TempDir,
}

impl Launchers {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a temp dir"),
        }
    }

    fn add(&self, name: &str, exit_code: u8) {
        let path = self.dir.path().join(name);
        std::fs::write(
            &path,
            // Only shell built-ins: the `PATH` holds nothing else.
            format!("#!/bin/sh\necho \"${{0##*/}} $*\" >> \"${{0%/*}}/calls\"\nexit {exit_code}\n"),
        )
        .expect("the stand-in is written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("the stand-in is executable");
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// An opener that runs the crate's list against these stand-ins and
    /// calls `ShowItems` on `session_bus`.
    fn opener(&self, session_bus: Option<&str>) -> XdgOpener {
        let search_path: PathBuf = self.dir.path().to_owned();
        XdgOpener {
            session_bus: session_bus.map(str::to_owned),
            commands: Box::new(move |target| {
                open::commands(target)
                    .into_iter()
                    .map(|mut command| {
                        command.env("PATH", &search_path);
                        command
                    })
                    .collect()
            }),
        }
    }
}

#[test]
fn an_open_tries_the_launchers_in_the_crates_order_until_one_succeeds() {
    let launchers = Launchers::new();
    launchers.add("xdg-open", 4);
    launchers.add("gio", 0);
    launchers.add("kde-open6", 0);

    launchers
        .opener(None)
        .open_url("https://example.org", &OpenLimit::none())
        .expect("gio opens");

    assert_eq!(
        launchers.calls(),
        [
            "xdg-open https://example.org",
            "gio open https://example.org"
        ]
    );
}

/// An app the launcher starts writes nothing into Torchsnap's log.
#[test]
fn an_open_runs_the_launcher_without_torchsnaps_output() {
    let launchers = Launchers::new();
    let path = launchers.dir.path().join("xdg-open");
    std::fs::write(
        &path,
        "#!/bin/sh\n\
         [ /proc/$$/fd/1 -ef /dev/null ] && [ /proc/$$/fd/2 -ef /dev/null ] \\\n\
         && echo quiet > \"${0%/*}/output\"\n",
    )
    .expect("the stand-in is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the stand-in is executable");

    launchers
        .opener(None)
        .open_url("https://example.org", &OpenLimit::none())
        .expect("xdg-open opens");

    assert_eq!(
        std::fs::read_to_string(launchers.dir.path().join("output")).unwrap_or_default(),
        "quiet\n",
        "the launcher's output and error go to /dev/null"
    );
}

#[test]
fn an_open_skips_the_launchers_that_are_missing() {
    let launchers = Launchers::new();
    launchers.add("kde-open5", 0);

    launchers
        .opener(None)
        .open_path(Path::new("/home/user/report.pdf"), &OpenLimit::none())
        .expect("kde-open5 opens");

    assert_eq!(launchers.calls(), ["kde-open5 -- /home/user/report.pdf"]);
}

#[test]
fn an_open_that_no_launcher_takes_fails() {
    let launchers = Launchers::new();
    launchers.add("xdg-open", 2);

    let error = launchers
        .opener(None)
        .open_url("https://example.org", &OpenLimit::none())
        .expect_err("no launcher opens");

    let text = error.into_cause().to_string();
    assert!(
        text.starts_with("xdg-open exited with exit status: 2; "),
        "{text}"
    );
}

#[test]
fn a_reveal_without_a_session_bus_opens_the_folder() {
    let launchers = Launchers::new();
    launchers.add("xdg-open", 0);

    launchers
        .opener(None)
        .reveal_path(Path::new("/home/user/report.pdf"), &OpenLimit::none())
        .expect("the folder opens");

    assert_eq!(launchers.calls(), ["xdg-open /home/user"]);
}

#[test]
fn a_reveal_whose_file_manager_cannot_be_reached_opens_the_folder() {
    let launchers = Launchers::new();
    launchers.add("xdg-open", 0);
    let missing_bus = format!(
        "unix:path={}",
        launchers.dir.path().join("no-bus").display()
    );

    launchers
        .opener(Some(&missing_bus))
        .reveal_path(Path::new("/home/user/report.pdf"), &OpenLimit::none())
        .expect("the folder opens");

    assert_eq!(launchers.calls(), ["xdg-open /home/user"]);
}

#[test]
fn a_reveal_whose_limit_is_reached_opens_nothing() {
    let launchers = Launchers::new();
    launchers.add("xdg-open", 0);
    let limit = OpenLimit {
        deadline: None,
        cancel: Some(Arc::new(AtomicBool::new(true))),
    };

    let error = launchers
        .opener(None)
        .reveal_path(Path::new("/home/user/report.pdf"), &limit)
        .expect_err("the reveal was cancelled");

    assert_eq!(
        error.into_cause().to_string(),
        "the file manager did not answer: the reveal was cancelled"
    );
    assert!(launchers.calls().is_empty());
}
