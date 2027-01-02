// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use gpui::TestAppContext;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::shell::registry::{self, LauncherControl};
use crate::test_support::shortcuts::FakeShortcuts;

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

fn trigger(gadget: &str, shortcut: &str) -> LaunchAction {
    LaunchAction::Trigger {
        gadget: gadget.to_owned(),
        shortcut: shortcut.to_owned(),
    }
}

#[test]
fn the_trigger_option_names_a_gadget_and_its_shortcut() {
    assert_eq!(
        route(&launch(&[
            "--trigger",
            "app-torchsnap-clipboard-manager/open-clipboard"
        ])),
        trigger("app-torchsnap-clipboard-manager", "open-clipboard")
    );
}

#[test]
fn the_command_settings_show_triggers_the_shortcut_it_was_made_for() {
    let command = trigger_command("calculator", "open");
    let (program, args) = command.split_once(' ').expect("the command has arguments");

    assert_eq!(program, "torchsnap");
    assert_eq!(
        route(&launch(&args.split(' ').collect::<Vec<_>>())),
        trigger("calculator", "open")
    );
}

/// The gadget host reports each of these as an unknown shortcut.
#[test]
fn an_incomplete_trigger_does_not_toggle_the_launcher() {
    for (args, expected) in [
        (vec!["--trigger"], trigger("", "")),
        (vec!["--trigger", "calculator"], trigger("calculator", "")),
        (vec!["--trigger", "a/b/c"], trigger("a", "b/c")),
    ] {
        assert_eq!(route(&launch(&args)), expected, "{args:?}");
    }
}

#[test]
fn a_trigger_wins_over_the_show_launcher_flag_and_paths_win_over_a_trigger() {
    assert_eq!(
        route(&launch(&[
            "--show-launcher",
            "--trigger",
            "calculator/open"
        ])),
        trigger("calculator", "open")
    );
    assert_eq!(
        route(&launch(&["--trigger", "calculator/open", "a.tgz"])),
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
        crate::windows::welcome::lifecycle::init(std::sync::Arc::default(), cx);
        if welcome_pending {
            crate::windows::welcome::lifecycle::set_pending(cx);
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

/// The shortcuts model over a fake that keeps the triggers.
fn provide_shortcuts(cx: &mut TestAppContext) -> std::sync::Arc<FakeShortcuts> {
    let shortcuts = FakeShortcuts::new([]);
    let port = shortcuts.clone();
    cx.update(|cx| crate::models::shortcuts::init(port, cx));
    shortcuts
}

#[gpui::test]
fn a_forwarded_trigger_reaches_the_gadgets_and_leaves_the_launcher_alone(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    let shortcuts = provide_shortcuts(cx);

    cx.update(|cx| deliver_to(trigger("calculator", "open"), &OpenIntake::default(), cx));

    assert_eq!(
        shortcuts.triggered(),
        [("calculator".to_owned(), "open".to_owned())]
    );
    assert_eq!((SHOWN.get(), TOGGLED.get()), (0, 0));
}

/// The app of a failed start shows its alert without the models.
#[gpui::test]
fn a_trigger_before_core_started_does_nothing(cx: &mut TestAppContext) {
    app_with_counting_launcher(false, cx);
    cx.update(|cx| deliver_to(trigger("calculator", "open"), &OpenIntake::default(), cx));
    assert_eq!((SHOWN.get(), TOGGLED.get()), (0, 0));
}

#[gpui::test]
fn a_first_start_triggers_the_shortcut_unless_the_welcome_opened(cx: &mut TestAppContext) {
    for (welcome_pending, expected) in [(false, 1), (true, 0)] {
        app_with_counting_launcher(welcome_pending, cx);
        let shortcuts = provide_shortcuts(cx);

        cx.update(|cx| start_with(trigger("calculator", "open"), cx));

        assert_eq!(
            shortcuts.triggered().len(),
            expected,
            "welcome pending: {welcome_pending}"
        );
    }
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
