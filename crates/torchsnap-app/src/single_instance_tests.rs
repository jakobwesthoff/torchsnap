// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use gpui::TestAppContext;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::shell::registry::{self, LauncherControl};

fn launch(args: &[&str]) -> ForwardedLaunch {
    ForwardedLaunch {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: PathBuf::from("/work/dir"),
    }
}

#[gpui::test]
fn forwarded_paths_go_to_the_open_intake(cx: &mut gpui::TestAppContext) {
    let intake = OpenIntake::default();
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = received.clone();
    intake.attach(move |paths| sink.lock().expect("no panics while held").extend(paths));

    cx.update(|cx| {
        deliver_to(
            LaunchAction::Open(vec![PathBuf::from("/work/dir/a.torchsnap")]),
            &intake,
            cx,
        );
    });

    assert_eq!(
        *received.lock().expect("no panics while held"),
        [PathBuf::from("/work/dir/a.torchsnap")]
    );
}

#[test]
fn a_launch_without_arguments_toggles_the_launcher() {
    assert_eq!(route(&launch(&[])), LaunchAction::Toggle);
}

#[test]
fn a_launch_with_only_unknown_flags_or_empty_arguments_toggles_the_launcher() {
    assert_eq!(route(&launch(&["--verbose", ""])), LaunchAction::Toggle);
}

#[test]
fn the_show_launcher_flag_shows_the_launcher() {
    assert_eq!(
        route(&launch(&["--verbose", "--show-launcher"])),
        LaunchAction::ShowLauncher
    );
}

#[test]
fn paths_win_over_the_show_launcher_flag() {
    assert_eq!(
        route(&launch(&["--show-launcher", "a.tgz"])),
        LaunchAction::Open(vec![PathBuf::from("/work/dir/a.tgz")])
    );
}

#[test]
fn relative_paths_resolve_against_the_forwarding_processs_directory() {
    assert_eq!(
        route(&launch(&["a.tgz", "/abs/b.tgz"])),
        LaunchAction::Open(vec![
            PathBuf::from("/work/dir/a.tgz"),
            PathBuf::from("/abs/b.tgz")
        ])
    );
}

// =========================================================
// What the launcher does
// =========================================================

thread_local! {
    static SHOWN: Cell<usize> = const { Cell::new(0) };
    static TOGGLED: Cell<usize> = const { Cell::new(0) };
}

/// An app whose launcher counts shows and toggles, with the welcome
/// opened at start when `welcome_pending`.
fn app_with_counting_launcher(welcome_pending: bool, cx: &mut TestAppContext) {
    SHOWN.set(0);
    TOGGLED.set(0);
    cx.update(|cx| {
        crate::welcome::init(std::sync::Arc::default(), cx);
        if welcome_pending {
            crate::welcome::set_pending(cx);
        }
        registry::register_launcher_control(
            LauncherControl {
                show: |_| SHOWN.set(SHOWN.get() + 1),
                hide: |_| {},
                toggle: |_| TOGGLED.set(TOGGLED.get() + 1),
                dismiss: |_| {},
                set_query: |_, _| {},
                status: |_| unreachable!("a launch reads no status"),
                snapshot: |_| unreachable!("a launch takes no snapshot"),
            },
            cx,
        );
    });
}

#[gpui::test]
fn a_forwarded_plain_launch_toggles_the_launcher(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| deliver_to(LaunchAction::Toggle, &OpenIntake::default(), cx));
    cx.update(|cx| deliver_to(LaunchAction::Toggle, &OpenIntake::default(), cx));
    assert_eq!((TOGGLED.get(), SHOWN.get()), (2, 0));
}

#[gpui::test]
fn a_forwarded_show_launcher_flag_shows_the_launcher(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| deliver_to(LaunchAction::ShowLauncher, &OpenIntake::default(), cx));
    cx.update(|cx| deliver_to(LaunchAction::ShowLauncher, &OpenIntake::default(), cx));
    assert_eq!((SHOWN.get(), TOGGLED.get()), (2, 0));
}

#[gpui::test]
fn a_plain_first_start_shows_nothing(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| start_with(LaunchAction::Toggle, cx));
    assert_eq!((SHOWN.get(), TOGGLED.get()), (0, 0));
}

#[gpui::test]
fn a_first_start_with_paths_leaves_the_launcher_alone(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| start_with(LaunchAction::Open(vec![PathBuf::from("/a.tgz")]), cx));
    assert_eq!((SHOWN.get(), TOGGLED.get()), (0, 0));
}

#[gpui::test]
fn a_first_start_with_the_show_launcher_flag_shows_the_launcher(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| start_with(LaunchAction::ShowLauncher, cx));
    assert_eq!(SHOWN.get(), 1);
}

#[gpui::test]
fn the_welcome_wins_over_the_show_launcher_flag_of_a_first_start(cx: &mut TestAppContext) {
    app_with_counting_launcher(true, cx);
    cx.update(|cx| start_with(LaunchAction::ShowLauncher, cx));
    assert_eq!(SHOWN.get(), 0);
}

// =========================================================
// The guard
// =========================================================

#[test]
fn the_primary_goes_on_and_forwards_nothing() {
    let fake = Fake::new();
    let code = guard_with(&*fake.platform().single_instance, vec![], "/".into());
    assert_eq!(code, None);
    assert_eq!(fake.calls(), ["SingleInstance::acquire"]);
}

#[test]
fn a_secondary_forwards_its_arguments_and_exits_zero() {
    let fake = Fake::new();
    fake.state().instance_role = InstanceRole::Secondary;
    let code = guard_with(
        &*fake.platform().single_instance,
        vec!["a.tgz".into()],
        "/".into(),
    );
    assert_eq!(code, Some(0));
    assert_eq!(
        fake.calls(),
        [
            "SingleInstance::acquire",
            "SingleInstance::forward [\"a.tgz\"]"
        ]
    );
}

#[test]
fn a_secondary_whose_forward_fails_exits_nonzero() {
    let fake = Fake::new();
    fake.state().instance_role = InstanceRole::Secondary;
    fake.fail("SingleInstance::forward");
    let code = guard_with(&*fake.platform().single_instance, vec![], "/".into());
    assert_eq!(code, Some(1));
}

/// What the guard prints for `service`, which fails as the fake is set
/// to.
fn reported_by(fake: &Fake) -> Vec<String> {
    let mut lines = Vec::new();
    guard_reporting(
        &*fake.platform().single_instance,
        vec![],
        "/".into(),
        &mut |line| lines.push(line.to_owned()),
    );
    lines
}

#[test]
fn a_refused_start_tells_the_user_why() {
    let fake = Fake::new();
    fake.fail("SingleInstance::acquire");

    assert_eq!(
        reported_by(&fake),
        ["cannot claim the single-instance endpoint: \
                 SingleInstance::acquire failed: set to fail by the test"]
    );
}

#[test]
fn a_launch_that_cannot_reach_the_running_instance_says_why() {
    let fake = Fake::new();
    fake.state().instance_role = InstanceRole::Secondary;
    fake.fail("SingleInstance::forward");

    assert_eq!(
        reported_by(&fake),
        ["cannot reach the running instance: \
                 SingleInstance::forward failed: set to fail by the test"]
    );
}

#[test]
fn a_failed_acquire_stops_the_start_instead_of_running_a_second_instance() {
    let fake = Fake::new();
    fake.fail("SingleInstance::acquire");
    let code = guard_with(&*fake.platform().single_instance, vec![], "/".into());
    assert_eq!(code, Some(1));
    assert_eq!(fake.calls(), ["SingleInstance::acquire"]);
}
