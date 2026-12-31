// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::time::Duration;

use torchsnap_base::blob::ReadBounds;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::{ClipboardWatchCap, ProvisionedCaps};
use torchsnap_gadget_services::clipboard_watch::{ClipboardSubscription, ClipboardWatchService};
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipFormat as Format, ClipboardChange, ContentOrigin, ImageFormat,
};
use torchsnap_gadget_services::host_api::host::SystemServices;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

use crate::bindings::torchsnap::host::clipboard_watch::Host;
use crate::runtime::GadgetState;
use crate::runtime::limits::MAX_HELD_BLOB_BYTES;

struct Rig {
    state: GadgetState,
    host: Arc<RecordingHost>,
    _subscription: ClipboardSubscription,
}

/// A gadget that subscribed, with the watch open.
fn rig() -> Rig {
    let host = Arc::new(RecordingHost::default());
    let service = ClipboardWatchService::new(Arc::clone(&host) as Arc<dyn SystemServices>);
    let cap = Arc::new(ClipboardWatchCap::new(service, gid("listener")));
    let subscription = cap.subscribe(
        torchsnap_gadget_services::host_api::gadget_contract::HostLinks::unheard(
            &gid("listener"),
            torchsnap_base::console::testing::quiet_console(),
        )
        .notes,
        Arc::new(|_| {}),
    );
    assert!(host.wait_until_watching(true, Duration::from_secs(10)));
    let mut state = GadgetState::default_for_test();
    state.caps = Arc::new(ProvisionedCaps {
        clipboard_watch: Some(cap),
        ..ProvisionedCaps::default()
    });
    Rig {
        state,
        host,
        _subscription: subscription,
    }
}

impl Rig {
    fn copy(&self) {
        self.host.copy(ClipboardChange {
            contents: vec![
                ClipContent::Text("copied".to_owned()),
                ClipContent::Image {
                    format: ImageFormat::Png,
                    bytes: vec![1, 2, 3],
                },
            ],
            origin: ContentOrigin {
                transient: true,
                source_app: Some("org.example.app".to_owned()),
                ..ContentOrigin::default()
            },
        });
    }
}

#[test]
fn a_waiting_copy_is_taken_once_with_its_formats_and_marks() {
    let mut rig = rig();
    rig.copy();

    let change = rig
        .state
        .take_change()
        .expect("no trap")
        .expect("a copy waits");

    let bounds = ReadBounds {
        deadline: std::time::Instant::now() + Duration::from_secs(10),
        abort: None,
    };
    let contents: Vec<(Format, Vec<u8>)> = change
        .contents
        .iter()
        .map(|item| {
            let blob = rig.state.blob(&item.content).expect("a handle");
            let bytes = blob.read_at(0, 100, &bounds).expect("reads");
            (Format::from(item.format.clone()), bytes)
        })
        .collect();
    assert_eq!(
        contents,
        [
            (Format::Text, b"copied".to_vec()),
            (Format::Image(ImageFormat::Png), vec![1, 2, 3]),
        ]
    );
    assert_eq!(
        (change.transient, change.auto_generated, change.source_app),
        (true, false, Some("org.example.app".to_owned()))
    );
    assert!(rig.state.take_change().expect("no trap").is_none());
}

#[test]
fn a_copy_the_gadget_may_not_hold_ends_the_call_and_has_left_the_queue() {
    let mut rig = rig();
    rig.copy();
    rig.state.held_blob_bytes = MAX_HELD_BLOB_BYTES;

    rig.state.take_change().expect_err("the bound is full");

    rig.state.held_blob_bytes = 0;
    assert!(rig.state.take_change().expect("no trap").is_none());
}
