// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::*;

#[test]
fn a_closure_is_a_result_sink() {
    let received = Arc::new(Mutex::new(Vec::new()));
    let sink_log = Arc::clone(&received);
    let sink = move |message: SearchMessage| {
        sink_log.lock().expect("not poisoned").push(message);
        Ok(())
    };

    ResultSink::send(&sink, SearchMessage::Done).expect("sink is open");

    assert_eq!(received.lock().expect("not poisoned").len(), 1);
}
