// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget that reads and transforms a picture, over the fixture
//! `transform-gadget`.

use std::time::{Duration, Instant};

use super::support::*;
use crate::runtime::lane::Queued;
use torchsnap_base::console::testing::collecting_console;

/// Ends a test that hangs; never reached otherwise.
const HANGING: Duration = Duration::from_secs(10);

/// The fixture declares no permission, so it also shows that `images` needs
/// none.
#[test]
fn a_gadget_without_permissions_reads_and_transforms_a_picture() {
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = requests_bridge("transform-gadget", context);

    bridge
        .lane()
        .expect("an enabled gadget has a lane")
        .enqueue(Queued {
            event: crate::runtime::lane::Event::SettingsAction("convert".into()),
            stamp: None,
        });

    let waited_since = Instant::now();
    let logged = loop {
        let messages: Vec<String> = collector
            .records()
            .into_iter()
            .map(|record| record.message.clone())
            .filter(|message| message.starts_with("source:") || message.starts_with("new:"))
            .collect();
        if messages.len() == 2 {
            break messages;
        }
        assert!(
            waited_since.elapsed() < HANGING,
            "{:?}",
            collector.records()
        );
        std::thread::yield_now();
    };

    let source = &logged[0];
    assert!(source.contains("Png"), "{source}");
    assert!(source.contains("width: 8, height: 6"), "{source}");
    let new = &logged[1];
    assert!(new.starts_with("new: 4x3 "), "{new}");
    assert!(new.contains("Webp"), "{new}");
}
