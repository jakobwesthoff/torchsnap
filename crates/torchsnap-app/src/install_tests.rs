// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::TestAppContext;

use super::*;
use crate::shell::spec::WindowId;
use crate::test_support::install::FakeInstall;

thread_local! {
    static QUITS: Cell<usize> = const { Cell::new(0) };
    static OPENED: RefCell<Vec<OpenRequest>> = const { RefCell::new(Vec::new()) };
}

fn count_quit(_: &mut App) {
    QUITS.set(QUITS.get() + 1);
}

fn submits(fake: &FakeInstall) -> Vec<String> {
    fake.calls()
        .into_iter()
        .filter(|call| call.starts_with("submit"))
        .collect()
}

#[test]
fn paths_that_arrived_before_the_attach_reach_the_queue_in_order() {
    let intake = OpenIntake::default();
    intake.push(vec![PathBuf::from("/d/a.torchsnap")]);
    intake.push(vec![PathBuf::from("/d/b.torchsnap")]);
    let fake = FakeInstall::new(Vec::new(), []);

    attach_intake_to(&intake, fake.clone(), Vec::new(), PathBuf::from("/w"));

    assert_eq!(
        submits(&fake),
        ["submit OsOpenFile /d/a.torchsnap /d/b.torchsnap"]
    );
}

#[test]
fn paths_that_arrive_after_the_attach_reach_the_queue_at_once() {
    let intake = OpenIntake::default();
    let fake = FakeInstall::new(Vec::new(), []);
    attach_intake_to(&intake, fake.clone(), Vec::new(), PathBuf::from("/w"));
    assert!(submits(&fake).is_empty());

    intake.push(vec![PathBuf::from("/d/c.torchsnap")]);

    assert_eq!(submits(&fake), ["submit OsOpenFile /d/c.torchsnap"]);
}

#[test]
fn the_command_line_of_this_launch_is_queued_relative_to_its_directory() {
    let intake = OpenIntake::default();
    let fake = FakeInstall::new(Vec::new(), []);

    attach_intake_to(
        &intake,
        fake.clone(),
        vec!["--flag".to_owned(), "weather.torchsnap".to_owned()],
        PathBuf::from("/work"),
    );

    assert_eq!(
        submits(&fake),
        ["submit OsOpenFile /work/weather.torchsnap"]
    );
}

#[test]
fn a_launch_without_files_queues_nothing() {
    let intake = OpenIntake::default();
    let fake = FakeInstall::new(Vec::new(), []);
    attach_intake_to(
        &intake,
        fake.clone(),
        vec!["-psn_0_1".to_owned()],
        PathBuf::from("/w"),
    );
    assert!(fake.calls().is_empty());
}

#[gpui::test]
fn the_app_quits_when_the_restart_is_on_its_way(cx: &mut TestAppContext) {
    QUITS.set(0);
    let fake = FakeInstall::new(Vec::new(), []);
    let model = cx.update(|cx| {
        let model = crate::test_support::install::install_model(fake, cx);
        quit_on_restart(&model, count_quit, cx);
        model
    });
    model.update(cx, |model, cx| model.restart(cx));
    cx.run_until_parked();
    assert_eq!(QUITS.get(), 1);
}

fn recording_settings_opener(cx: &mut App) {
    OPENED.with_borrow_mut(Vec::clear);
    registry::register_opener(
        WindowId::Settings,
        |request, _| {
            OPENED.with_borrow_mut(|opened| opened.push(request));
            Ok(())
        },
        cx,
    );
}

#[gpui::test]
fn a_taken_reopen_marker_opens_settings_on_the_gadgets_page_once(cx: &mut TestAppContext) {
    cx.update(|cx| {
        recording_settings_opener(cx);
        cx.set_global(ReopenSettings(true));
        reopen(cx);
        reopen(cx);
    });
    assert_eq!(
        OPENED.with_borrow(Clone::clone),
        [OpenRequest::Settings {
            section: Some("gadgets".to_owned())
        }]
    );
}

#[gpui::test]
fn without_a_marker_settings_stays_closed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        recording_settings_opener(cx);
        reopen(cx);
        cx.set_global(ReopenSettings(false));
        reopen(cx);
    });
    assert!(OPENED.with_borrow(Vec::is_empty));
}
