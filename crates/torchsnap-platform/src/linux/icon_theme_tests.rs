// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::watched::Delivery;

use super::*;

#[test]
fn without_a_session_bus_the_theme_is_hicolor_and_unavailable_at_once() {
    let theme = spawn(&LinuxSession::default());

    assert_eq!(theme.get(), "hicolor");
    assert_eq!(theme.delivery(), Delivery::Unavailable);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test thread waits for the icon theme thread, bounded by a deadline"
)]
fn a_bus_nobody_listens_on_leaves_hicolor_and_turns_unavailable() {
    let folder = tempfile::tempdir().expect("a temp dir");
    let session = LinuxSession {
        session_bus: Some(format!(
            "unix:path={}",
            folder.path().join("no-bus").display()
        )),
        ..LinuxSession::default()
    };

    let theme = spawn(&session);

    let (changed, change) = mpsc::channel();
    let changed = Mutex::new(changed);
    theme.watch(Arc::new(move || {
        if let Ok(changed) = changed.lock()
            && changed.send(()).is_err()
        {
            log::debug!("the test no longer listens");
        }
    }));
    // The thread may have given up before the callback was registered.
    if theme.delivery() == Delivery::Pending {
        change
            .recv_timeout(Duration::from_secs(5))
            .expect("the thread gives up on the bus");
    }
    assert_eq!(theme.delivery(), Delivery::Unavailable);
    assert_eq!(theme.get(), "hicolor");
}
