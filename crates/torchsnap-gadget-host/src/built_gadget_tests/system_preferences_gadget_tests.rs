// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The built System Settings gadget on a host: a page it listed opens from
//! its row, and a list that fails is noted on the gadget until the next one
//! succeeds.

use std::time::{Duration, Instant};

use super::built_gadget::*;
use crate::test_support::host_fixture::*;
use std::sync::Arc;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::ActionAnswer;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::host::HostLaunchable;

const SYSTEM_SETTINGS: Built = Built {
    id: "app-torchsnap-system-preferences",
    wasm: "system_preferences_gadget.wasm",
};

fn displays() -> HostLaunchable {
    HostLaunchable {
        id: "displays".to_owned(),
        name: "Displays".to_owned(),
        keywords: Vec::new(),
        path: None,
        icon: "displays-icon".to_owned(),
    }
}

/// Waits until the problem noted on the gadget is `expected`.
fn wait_for_problem(running: &Running, expected: Option<&str>) {
    let started = Instant::now();
    loop {
        let problems = running.host.status.problems();
        let problem = problems.get(SYSTEM_SETTINGS.id).map(String::as_str);
        if problem == expected {
            return;
        }
        assert!(started.elapsed() < WAIT, "the problem stays {problem:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn rescan(running: &Running) {
    running
        .host
        .settings_action(&gid(SYSTEM_SETTINGS.id), "rescan", None)
        .expect("the gadget takes the action");
}

#[test]
fn a_listed_page_opens_from_its_row() {
    let Some((mut fixture, collector, _files)) = registered(SYSTEM_SETTINGS) else {
        return;
    };
    *fixture.services.launchables.lock().expect("not poisoned") = vec![displays()];
    // A host knows an icon for every reference it lists.
    fixture
        .services
        .launchable_icons
        .lock()
        .expect("not poisoned")
        .insert(
            "displays-icon".to_owned(),
            EntryIcon::Hero("cog-6-tooth".to_owned()),
        );
    fixture.host.initialize();
    let services = Arc::clone(&fixture.services);
    let host = TestHost {
        host: Arc::new(fixture.host),
        dir: fixture.dir,
    };
    host.start_gadgets();
    let entry = row(&host, SYSTEM_SETTINGS, "displays", "displays");

    assert_eq!(run_row(&host, &entry), ActionAnswer::Dismiss);

    assert!(
        services.wait_for_call("open_launchable settings-pane displays", WAIT),
        "{:?}",
        services.calls()
    );
    assert_eq!(problems(&collector), Vec::<String>::new());
    host.disable_all();
}

#[test]
fn a_failed_list_is_noted_on_the_gadget_until_one_succeeds() {
    let Some(running) = running(SYSTEM_SETTINGS) else {
        return;
    };
    assert!(
        running
            .services
            .wait_for_call("start_list_launchables settings-pane", WAIT)
    );

    *running
        .services
        .launchables_error
        .lock()
        .expect("not poisoned") = Some("no folders".to_owned());
    // A press while the first list still runs does nothing, so press until
    // the list that fails is the one that ran.
    let started = Instant::now();
    while running.host.status.problems().is_empty() {
        assert!(started.elapsed() < WAIT, "no list failed");
        rescan(&running);
        std::thread::sleep(Duration::from_millis(20));
    }
    let problem = running.host.status.problems();
    let problem = &problem[SYSTEM_SETTINGS.id];
    assert!(
        problem.starts_with("Could not list the settings pages: "),
        "{problem}"
    );
    assert!(problem.contains("no folders"), "{problem}");

    *running
        .services
        .launchables_error
        .lock()
        .expect("not poisoned") = None;
    rescan(&running);

    wait_for_problem(&running, None);
    running.host.disable_all();
}
