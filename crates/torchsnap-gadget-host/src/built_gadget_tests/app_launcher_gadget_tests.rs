// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The built App Launcher gadget on a host: an application it listed opens
//! from its row and its second action reveals the file, and the search
//! without a prefix, which starts its refresh, reaches it.

use std::sync::Arc;
use std::time::Instant;

use super::built_gadget::*;
use crate::test_support::host_fixture::*;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::ActionAnswer;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::host::HostLaunchable;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

const APP_LAUNCHER: Built = Built {
    id: "app-torchsnap-launcher",
    wasm: "app_launcher_gadget.wasm",
};

fn notes() -> HostLaunchable {
    HostLaunchable {
        id: "notes".to_owned(),
        name: "Notes".to_owned(),
        keywords: Vec::new(),
        path: Some("/Applications/Notes.app".to_owned()),
        icon: "notes-icon".to_owned(),
    }
}

#[test]
fn a_listed_application_opens_from_its_row_and_reveals_its_file() {
    let Some((mut fixture, collector, _files)) = registered(APP_LAUNCHER) else {
        return;
    };
    *fixture.services.launchables.lock().expect("not poisoned") = vec![notes()];
    // A host knows an icon for every reference it lists.
    fixture
        .services
        .launchable_icons
        .lock()
        .expect("not poisoned")
        .insert(
            "notes-icon".to_owned(),
            EntryIcon::Hero("rocket-launch".to_owned()),
        );
    fixture.host.initialize();
    let services = Arc::clone(&fixture.services);
    let host = TestHost {
        host: Arc::new(fixture.host),
        dir: fixture.dir,
    };
    host.start_gadgets();
    let entry = row(&host, APP_LAUNCHER, "notes", "notes");

    assert_eq!(run_row(&host, &entry), ActionAnswer::Dismiss);
    assert!(
        services.wait_for_call("open_launchable application notes", WAIT),
        "{:?}",
        services.calls()
    );

    let stamp = UserStamp {
        value: 2,
        user_event_at: Instant::now(),
    };
    let revealed = host
        .execute(&entry, Slot::Secondary, Some(stamp))
        .expect("the second action runs");

    assert_eq!(revealed, ActionAnswer::Dismiss);
    assert!(
        services.wait_for_call("reveal_path /Applications/Notes.app", WAIT),
        "{:?}",
        services.calls()
    );
    assert_eq!(problems(&collector), Vec::<String>::new());
    host.disable_all();
}

#[test]
fn the_search_without_a_prefix_reaches_the_gadget() {
    let Some(running) = running(APP_LAUNCHER) else {
        return;
    };

    let slot = running
        .host
        .slots
        .iter()
        .find(|slot| slot.gadget.id() == &gid(APP_LAUNCHER.id))
        .expect("registered");

    assert!(slot.gadget.answers_root_query());
    running.host.disable_all();
}
