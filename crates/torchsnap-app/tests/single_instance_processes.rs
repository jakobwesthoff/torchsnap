// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Two real processes on a temporary profile: the second start forwards
//! its arguments and exits 0, and a start without paths makes the first
//! show the launcher.
//!
//! The processes are this test binary run again with `TORCHSNAP_SI_ROLE`
//! set, which selects a helper test below. Without the variable the
//! helpers return at once, so a plain `cargo test` runs only the driver.

#![cfg(target_os = "macos")]
// This file's job is to start processes and read their stdout, and its
// helper processes have no GPUI, logger or timer to use instead.
#![expect(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    reason = "a test driver of real processes that talk over stdout"
)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_app::single_instance::{self, LaunchAction};
use torchsnap_platform::PlatformSinks;

const ROLE: &str = "TORCHSNAP_SI_ROLE";
const ARGS: &str = "TORCHSNAP_SI_ARGS";

/// The helper that plays the app: claims the endpoint through the real
/// guard, prints what the launches it receives would do and waits for its
/// parent to end it.
#[test]
fn helper_primary() {
    if std::env::var(ROLE).as_deref() != Ok("primary") {
        return;
    }
    assert_eq!(single_instance::guard(), None, "the first start is primary");
    let sinks = PlatformSinks {
        on_launch: Arc::new(|launch| match single_instance::route(&launch) {
            LaunchAction::ShowLauncher => println!("action: show-launcher"),
            LaunchAction::Open(paths) => println!("action: open {paths:?}"),
        }),
        ..PlatformSinks::discard()
    };
    // Building the platform attaches the sink to the guard's instance.
    let _platform = torchsnap_platform::macos::platform(&sinks);
    println!("ready");
    std::thread::sleep(Duration::from_secs(20));
}

/// The helper that plays a later start of the app: runs the guard with the
/// arguments the parent names and exits with its code.
#[test]
fn helper_secondary() {
    if std::env::var(ROLE).as_deref() != Ok("secondary") {
        return;
    }
    let args: Vec<String> = std::env::var(ARGS)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let service = torchsnap_platform::macos::single_instance::process_instance()
        .expect("the endpoint resolves");
    let cwd = std::env::current_dir().expect("the helper has a directory");
    let code = single_instance::guard_with(&*service, args, cwd);
    std::process::exit(code.expect("the second start is secondary"));
}

fn helper(role: &str, profile: &std::path::Path, args: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the test binary has a path"));
    command
        .args([
            "--exact",
            &format!("helper_{role}"),
            "--nocapture",
            "--test-threads=1",
        ])
        .env(ROLE, role)
        .env(ARGS, args)
        .env("TORCHSNAP_PROFILE_DIR", profile);
    command
}

fn next_line_with(reader: &mut impl BufRead, prefix: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        if reader.read_line(&mut line).expect("the helper writes") == 0 {
            break;
        }
        if line.contains(prefix) {
            return line[line.find(prefix).expect("contains checked it")..]
                .trim()
                .to_owned();
        }
    }
    panic!("no line containing {prefix:?}");
}

#[test]
fn a_second_start_forwards_to_the_first_and_exits_zero() {
    let profile = Profile::new();
    let mut primary = helper("primary", &profile.0, "")
        .stdout(Stdio::piped())
        .spawn()
        .expect("the primary starts");
    let mut output = BufReader::new(primary.stdout.take().expect("stdout is piped"));
    next_line_with(&mut output, "ready");

    let with_paths = helper("secondary", &profile.0, "/abs/a.tgz rel.tgz")
        .output()
        .expect("the secondary runs");
    assert_eq!(with_paths.status.code(), Some(0));
    let opened = next_line_with(&mut output, "action:");
    assert!(opened.starts_with("action: open "), "{opened}");
    assert!(
        opened.contains("/abs/a.tgz") && opened.contains("rel.tgz"),
        "{opened}"
    );

    let without_paths = helper("secondary", &profile.0, "")
        .output()
        .expect("the secondary runs");
    assert_eq!(without_paths.status.code(), Some(0));
    assert_eq!(
        next_line_with(&mut output, "action:"),
        "action: show-launcher"
    );

    primary.kill().expect("the primary ends");
    primary.wait().expect("the primary is reaped");
}

/// A profile directory for this test, and the short endpoint directory
/// the processes derive from it, both removed on drop. The path is
/// longer than a socket may be, as a real temporary profile is.
struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("torchsnap-si-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the temp dir is writable");
        Self(dir)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        // SAFETY: `getuid` has no preconditions and cannot fail.
        let uid = unsafe { libc_getuid() };
        let endpoint =
            torchsnap_platform::macos::single_instance::endpoint_path(Some(&self.0), &self.0, uid);
        if let Some(dir) = endpoint.parent() {
            std::fs::remove_dir_all(dir).ok();
        }
        std::fs::remove_dir_all(&self.0).ok();
    }
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}
