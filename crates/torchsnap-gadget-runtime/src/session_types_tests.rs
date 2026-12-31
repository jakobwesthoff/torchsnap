// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_services::host_api::views::UiEvent;
use torchsnap_gadget_ui::Selection;

#[test]
fn each_kind_of_view_event_is_written_as_its_kind_and_its_identifying_part() {
    let text = |event: QueuedEvent| event.to_string();

    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Query("zt".into()))),
        "query zt"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Selected(Some(Selection {
            stop_key_path: "list".into(),
            key: "net-7".into()
        })))),
        "selection net-7"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Selected(None))),
        "selection none"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Action("open:42".into()))),
        "action open:42"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Tick("refresh".into()))),
        "tick refresh"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Setting {
            key: "manual_token".into(),
            value: "abc".into()
        })),
        "setting manual_token=abc"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Message("hello".into()))),
        "message hello"
    );
    assert_eq!(text(QueuedEvent::Completed(12)), "completed");
}

#[test]
fn a_session_thread_is_the_session_kind_and_the_session_number() {
    assert_eq!(session_thread(SessionId(7)).to_string(), "session:7");
    assert_ne!(session_thread(SessionId(7)), session_thread(SessionId(8)));
}
