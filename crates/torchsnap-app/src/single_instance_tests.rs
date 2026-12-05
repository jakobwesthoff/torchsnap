// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_platform::fake::Fake;

use super::*;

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
fn a_launch_without_arguments_shows_the_launcher() {
    assert_eq!(route(&launch(&[])), LaunchAction::ShowLauncher);
}

#[test]
fn a_launch_with_only_flags_or_empty_arguments_shows_the_launcher() {
    assert_eq!(
        route(&launch(&["--verbose", ""])),
        LaunchAction::ShowLauncher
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
