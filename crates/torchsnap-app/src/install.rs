// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install model and the start-up steps of gadget installation:
//! finishing last session's uninstalls (step 12), handing archives that
//! arrived through `OpenIntake` to the queue (step 18) and reopening
//! Settings after "Restart now" (step 19).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global};
use torchsnap_core::gadget_install::InstallOrigin;
use torchsnap_platform::ForwardedLaunch;

use crate::adapters::install::run_startup;
use crate::bridge::open_intake::{self, OpenIntake};
use crate::models::install::{InstallModel, RestartStarted};
use crate::ports::install::InstallPort;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::single_instance::{self, LaunchAction};
use crate::windows::settings::Destination;

struct Install(Entity<InstallModel>);

impl Global for Install {}

/// Whether the last session ended with "Restart now". Taken at start-up,
/// before the window that shows it can exist.
struct ReopenSettings(bool);

impl Global for ReopenSettings {}

/// Before the gadget host starts: processes uninstall markers, sweeps
/// backups and staging, takes the reopen marker.
pub fn startup(cx: &mut App) {
    let Some((data_dir, cache_dir, settings)) = crate::adapters::core::opened_install_parts(cx)
    else {
        // The store did not open, so core's start reports the failure.
        return;
    };
    let startup = run_startup(&data_dir, &cache_dir, settings.as_ref());
    cx.set_global(ReopenSettings(startup.reopen_settings));
}

/// Builds the install model over `port` (start step 15). The app quits
/// once a restart is on its way.
pub fn init(port: Arc<dyn InstallPort>, cx: &mut App) {
    let model = cx.new(|cx| InstallModel::new(port, cx));
    quit_on_restart(&model, crate::app_state::quit, cx);
    provide(model, cx);
}

/// Runs `quit` when `model` has started the restart. The helper that
/// opens the app again waits for this process to exit, so the quit is
/// the second half of "Restart now".
fn quit_on_restart(model: &Entity<InstallModel>, quit: fn(&mut App), cx: &mut App) {
    cx.subscribe(model, move |_, _: &RestartStarted, cx| quit(cx))
        .detach();
}

/// Makes `model` the process-wide install model. Tests pass one over a
/// fake port.
pub fn provide(model: Entity<InstallModel>, cx: &mut App) {
    cx.set_global(Install(model));
}

/// The install model. Panics before start step 13, when no window that
/// shows installs can exist yet.
pub fn model(cx: &App) -> Entity<InstallModel> {
    cx.global::<Install>().0.clone()
}

/// The install model once it exists. A window test that does not care
/// about installs builds none.
pub fn try_model(cx: &App) -> Option<Entity<InstallModel>> {
    cx.try_global::<Install>().map(|install| install.0.clone())
}

/// Hands archive paths buffered by `OpenIntake` to the install queue,
/// and the ones that arrive later: the paths on this launch's command
/// line first, then what Finder and second launches send.
pub fn attach_intake(cx: &mut App) {
    let Some(model) = try_model(cx) else {
        return;
    };
    let port = model.read(cx).port();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    attach_intake_to(
        open_intake::intake(),
        port,
        std::env::args().skip(1).collect(),
        cwd,
    );
}

/// [`attach_intake`] over an intake, a port and the launch's arguments,
/// for tests that run the pieces without GPUI.
pub fn attach_intake_to(
    intake: &OpenIntake,
    port: Arc<dyn InstallPort>,
    command_line: Vec<String>,
    cwd: PathBuf,
) {
    let launch = ForwardedLaunch {
        args: command_line,
        cwd,
    };
    if let LaunchAction::Open(paths) = single_instance::route(&launch) {
        intake.push(paths);
    }
    // The queue's own change stream tells the model about the new
    // requests, so the sink needs no model. It may run on any thread,
    // and the port call is quick: it stats the file and starts the
    // staging thread.
    intake.attach(move |paths| port.submit(&paths, InstallOrigin::OsOpenFile));
}

/// Opens Settings on the Gadgets page when start-up took a reopen
/// marker.
pub fn reopen(cx: &mut App) {
    let reopened = cx
        .try_global::<ReopenSettings>()
        .is_some_and(|marker| marker.0);
    if !reopened {
        return;
    }
    // Taken once: a later call finds no marker.
    cx.set_global(ReopenSettings(false));
    let request = OpenRequest::Settings {
        section: Some(Destination::Gadgets.id().to_owned()),
    };
    if let Err(error) = registry::open(request, cx) {
        log::warn!("failed to reopen Settings after the restart: {error}");
    }
}

#[cfg(test)]
mod tests {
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
}
