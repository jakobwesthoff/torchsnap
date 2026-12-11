// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Two real processes on a temporary profile: the second start forwards
//! its arguments and exits 0, a start without paths makes the first show
//! the launcher, and a start with an archive puts a request into the
//! first one's install queue.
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

use torchsnap_app::adapters::install::CoreInstall;
use torchsnap_app::bridge::open_intake;
use torchsnap_app::install::attach_intake_to;
use torchsnap_app::ports::install::InstallPort;
use torchsnap_app::single_instance::{self, LaunchAction};
use torchsnap_install::RegisteredGadgets;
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

/// The helper that plays the app with its install queue: the forwarded
/// launches go through the open intake into a real queue, and the helper
/// prints the source path of every request that reaches it.
#[test]
fn helper_queue_primary() {
    if std::env::var(ROLE).as_deref() != Ok("queue_primary") {
        return;
    }
    assert_eq!(single_instance::guard(), None, "the first start is primary");
    let profile = PathBuf::from(
        std::env::var("TORCHSNAP_PROFILE_DIR").expect("the parent names the profile"),
    );
    let install = Arc::new(CoreInstall::start(
        &profile.join("data"),
        &profile.join("cache"),
        RegisteredGadgets::from_entries([]),
        None,
        Vec::new(),
        Arc::new(|| Ok(())),
    ));
    attach_intake_to(
        open_intake::intake(),
        install.clone(),
        Vec::new(),
        PathBuf::from("/"),
    );
    let sinks = PlatformSinks {
        on_launch: Arc::new(|launch| {
            if let LaunchAction::Open(paths) = single_instance::route(&launch) {
                open_intake::intake().push(paths);
            }
        }),
        ..PlatformSinks::discard()
    };
    let _platform = torchsnap_platform::macos::platform(&sinks);
    println!("ready");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut printed = 0;
    while Instant::now() < deadline {
        let queue = install.queue();
        for request in queue.iter().skip(printed) {
            println!("queued: {}", request.source_path);
        }
        printed = queue.len().max(printed);
        std::thread::sleep(Duration::from_millis(50));
    }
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

#[test]
fn a_second_start_with_an_archive_puts_a_request_into_the_first_ones_queue() {
    let profile = Profile::new();
    let archive = profile.0.join("weather.torchsnap");
    std::fs::write(&archive, b"not a real archive").expect("the file is written");
    let mut primary = helper("queue_primary", &profile.0, "")
        .stdout(Stdio::piped())
        .spawn()
        .expect("the primary starts");
    let mut output = BufReader::new(primary.stdout.take().expect("stdout is piped"));
    next_line_with(&mut output, "ready");

    let second = helper("secondary", &profile.0, &archive.display().to_string())
        .output()
        .expect("the secondary runs");
    assert_eq!(second.status.code(), Some(0));

    let queued = next_line_with(&mut output, "queued:");
    assert!(queued.ends_with("weather.torchsnap"), "{queued}");

    primary.kill().expect("the primary ends");
    primary.wait().expect("the primary is reaped");
}

/// A profile directory for this test, and the short endpoint directory
/// the processes derive from it, both removed on drop. The path is
/// longer than a socket may be, as a real temporary profile is.
struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        // Tests of this file run side by side, each with its own profile
        // and so its own endpoint.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("torchsnap-si-test-{}-{number}", std::process::id()));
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
            torchsnap_base::best_effort::discard(std::fs::remove_dir_all(dir), "test cleanup");
        }
        torchsnap_base::best_effort::discard(std::fs::remove_dir_all(&self.0), "test cleanup");
    }
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}
