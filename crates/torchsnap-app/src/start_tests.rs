// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;

/// Records the name of each step; `core` answers as set.
struct Recording {
    steps: Vec<&'static str>,
    core_starts: bool,
}

impl StartSteps for Recording {
    fn assets(&mut self, _: &mut App) {
        self.steps.push("assets");
    }
    fn theme(&mut self, _: &mut App) {
        self.steps.push("theme");
    }
    fn log(&mut self, _: &mut App) {
        self.steps.push("log");
    }
    fn main_thread(&mut self, _: &mut App) {
        self.steps.push("main_thread");
    }
    fn platform(&mut self, _: &mut App) {
        self.steps.push("platform");
    }
    fn open_store(&mut self, _: &mut App) {
        self.steps.push("open_store");
    }
    fn console(&mut self, _: &mut App) {
        self.steps.push("console");
    }
    fn install_startup(&mut self, _: &mut App) {
        self.steps.push("install_startup");
    }
    fn core(&mut self, _: &mut App) -> bool {
        self.steps.push("core");
        self.core_starts
    }
    fn start_failed(&mut self, _: &mut App) {
        self.steps.push("start_failed");
    }
    fn models(&mut self, _: &mut App) {
        self.steps.push("models");
    }
    fn windows(&mut self, _: &mut App) {
        self.steps.push("windows");
    }
    fn feature_models(&mut self, _: &mut App) {
        self.steps.push("feature_models");
    }
    fn keymap(&mut self, _: &mut App) {
        self.steps.push("keymap");
    }
    fn tray(&mut self, _: &mut App) {
        self.steps.push("tray");
    }
    fn dock(&mut self, _: &mut App) {
        self.steps.push("dock");
    }
    fn attach_intake(&mut self, _: &mut App) {
        self.steps.push("attach_intake");
    }
    fn reopen_settings(&mut self, _: &mut App) {
        self.steps.push("reopen_settings");
    }
    fn update_marker(&mut self, _: &mut App) {
        self.steps.push("update_marker");
    }
    fn welcome(&mut self, _: &mut App) {
        self.steps.push("welcome");
    }
    fn command_line(&mut self, _: &mut App) {
        self.steps.push("command_line");
    }
    fn update_schedule(&mut self, _: &mut App) {
        self.steps.push("update_schedule");
    }
}

#[gpui::test]
fn the_steps_run_in_the_order_of_the_architecture(cx: &mut TestAppContext) {
    let mut steps = Recording {
        steps: Vec::new(),
        core_starts: true,
    };
    assert!(cx.update(|cx| run(&mut steps, cx)));
    assert_eq!(
        steps.steps,
        [
            "assets",
            "theme",
            "log",
            "main_thread",
            "platform",
            "open_store",
            "console",
            "install_startup",
            "core",
            "models",
            "windows",
            "feature_models",
            "keymap",
            "tray",
            "dock",
            "attach_intake",
            "reopen_settings",
            "update_marker",
            "welcome",
            "command_line",
            "update_schedule",
        ]
    );
}

#[gpui::test]
fn nothing_after_core_runs_when_core_fails(cx: &mut TestAppContext) {
    let mut steps = Recording {
        steps: Vec::new(),
        core_starts: false,
    };
    assert!(!cx.update(|cx| run(&mut steps, cx)));
    assert_eq!(steps.steps.last(), Some(&"start_failed"));
    assert_eq!(
        steps
            .steps
            .iter()
            .filter(|step| **step == "start_failed")
            .count(),
        1
    );
    assert_eq!(steps.steps[steps.steps.len() - 2], "core");
}

use std::cell::RefCell;

use torchsnap_platform::fake::Fake;

/// Records the order of what a failed start does.
fn recorded() -> Rc<RefCell<Vec<&'static str>>> {
    Rc::new(RefCell::new(Vec::new()))
}

fn alert() -> Alert {
    failed_start_alert("open the settings store: disk full", None, None)
}

/// An alert service that writes into the order record.
struct Probe {
    events: Rc<RefCell<Vec<&'static str>>>,
    refuse: bool,
}

impl Alerts for Probe {
    fn show(&self, _: &Alert) -> torchsnap_platform::PlatformResult<()> {
        self.events.borrow_mut().push("alert");
        if self.refuse {
            return Err(torchsnap_platform::PlatformError::Unsupported {
                operation: "Alerts::show",
            });
        }
        Ok(())
    }
}

fn reported(refuse: bool) -> Vec<&'static str> {
    let events = recorded();
    let (on_flush, on_exit) = (events.clone(), events.clone());
    let alerts: Rc<dyn Alerts> = Rc::new(Probe {
        events: events.clone(),
        refuse,
    });

    report_failed_start(
        &alert(),
        move || on_flush.borrow_mut().push("flush"),
        Some(alerts),
        move || on_exit.borrow_mut().push("exit"),
    );

    events.borrow().clone()
}

#[test]
fn the_log_is_flushed_before_the_alert_and_the_process_ends_last() {
    assert_eq!(reported(false), ["flush", "alert", "exit"]);
}

#[test]
fn a_refused_alert_is_logged_and_the_process_still_ends() {
    assert_eq!(reported(true), ["flush", "alert", "flush", "exit"]);
}

#[test]
fn without_an_alert_service_the_log_is_flushed_and_the_process_ends() {
    let events = recorded();
    let (on_flush, on_exit) = (events.clone(), events.clone());

    report_failed_start(
        &alert(),
        move || on_flush.borrow_mut().push("flush"),
        None,
        move || on_exit.borrow_mut().push("exit"),
    );

    assert_eq!(*events.borrow(), ["flush", "flush", "exit"]);
}

#[test]
fn the_alert_names_the_failure_and_the_log_file_of_a_release_build() {
    let log = Path::new("/Users/ada/Library/Logs/Torchsnap/torchsnap.log");

    let alert = failed_start_alert(
        "open the settings store: disk full",
        Some(log),
        Some(Path::new("/Users/ada")),
    );

    assert_eq!(alert.title, "Torchsnap could not start");
    assert_eq!(
        alert.message,
        "open the settings store: disk full. Details are in ~/Library/Logs/Torchsnap/torchsnap.log."
    );
    assert_eq!(alert.button, "Quit");
    assert_eq!(alert.level, AlertLevel::Error);
}

#[test]
fn a_log_file_outside_the_home_directory_is_shown_in_full_and_a_debug_build_names_none() {
    let outside = failed_start_alert(
        "x",
        Some(Path::new("/var/log/t.log")),
        Some(Path::new("/Users/ada")),
    );
    assert_eq!(outside.message, "x. Details are in /var/log/t.log.");

    assert_eq!(failed_start_alert("x", None, None).message, "x.");
}

#[test]
fn the_failure_line_carries_every_cause_of_a_two_level_error() {
    let error =
        anyhow::Error::new(std::io::Error::other("disk full")).context("open the settings store");

    assert_eq!(failure_line(&error), "open the settings store: disk full");
}

#[gpui::test]
fn the_report_runs_after_the_start_closure_has_returned(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.main_thread().install();
    let exited = Rc::new(std::cell::Cell::new(false));
    let on_exit = exited.clone();

    cx.update(|cx| {
        spawn_failed_start_report(alert(), || {}, move || on_exit.set(true), cx);
        // Still inside the closure: nothing was shown, nothing ended.
        assert!(fake.state().alerts.is_empty());
        assert!(!exited.get());
    });
    cx.run_until_parked();

    assert_eq!(fake.state().alerts, [alert()]);
    assert!(exited.get());
}
