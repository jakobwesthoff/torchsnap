// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn steps() -> Vec<Step> {
    read(None)
        .expect("reads")
        .events
        .iter()
        .map(|event| event.step)
        .collect()
}

#[test]
fn nothing_is_recorded_and_no_detail_is_built_while_recording_is_off() {
    set_enabled(false);

    record(Step::TextChanged, || {
        panic!("the detail of a step is built only while recording")
    });

    assert_eq!(read(None).expect("reads").next, 0);
}

#[test]
fn steps_are_kept_in_the_order_they_were_recorded() {
    set_enabled(true);

    record(Step::TextChanged, || Detail {
        query: Some(":kiss".into()),
        ..Detail::default()
    });
    record(Step::OpenSent, Detail::default);
    record(Step::TreeReceived, || Detail {
        version: Some(2),
        ..Detail::default()
    });

    let answer = read(None).expect("reads");
    assert_eq!(
        steps(),
        [Step::TextChanged, Step::OpenSent, Step::TreeReceived]
    );
    assert_eq!(answer.events[0].query.as_deref(), Some(":kiss"));
    assert_eq!(answer.events[2].version, Some(2));
    assert!(
        answer
            .events
            .windows(2)
            .all(|pair| pair[0].at_us <= pair[1].at_us),
        "the stamps never run backwards"
    );
    set_enabled(false);
}

#[test]
fn switching_recording_off_forgets_the_steps_and_keeps_the_cursor_valid() {
    set_enabled(true);
    record(Step::TextChanged, Detail::default);
    let cursor = read(None).expect("reads").next;

    set_enabled(false);
    record(Step::OpenSent, Detail::default);

    let answer = read(Some(cursor)).expect("the old cursor reads");
    assert!(answer.events.is_empty());
    assert_eq!((answer.next, answer.dropped), (cursor, 0));
    assert!(steps().is_empty());
}

#[test]
fn a_cursor_from_another_run_is_an_invalid_state() {
    set_enabled(false);

    let error = read(Some(1_000_000)).expect_err("the cursor is ahead");

    assert_eq!(error.code(), -1);
    assert!(error.message().contains("'since' is 1000000"), "{error}");
}
