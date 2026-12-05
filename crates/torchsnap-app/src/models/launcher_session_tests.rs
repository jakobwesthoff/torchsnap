// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;

fn session(cx: &mut TestAppContext) -> Entity<LauncherSession> {
    cx.update(|cx| cx.new(|_| LauncherSession::default()))
}

#[gpui::test]
fn hiding_keeps_the_query_for_the_next_show(cx: &mut TestAppContext) {
    let session = session(cx);
    session.update(cx, |session, cx| session.keep_query("calc".into(), cx));
    assert_eq!(
        session.update(cx, |session, _| session.take_query()),
        Some("calc".to_owned())
    );
    assert_eq!(
        session.update(cx, |session, _| session.take_query()),
        None,
        "a show takes the query once"
    );
}

#[gpui::test]
fn dismissing_clears_the_kept_query(cx: &mut TestAppContext) {
    let session = session(cx);
    session.update(cx, |session, cx| {
        session.keep_query("calc".into(), cx);
        session.clear_query(cx);
    });
    assert_eq!(
        session.read_with(cx, |session, _| session.kept_query().map(str::to_owned)),
        None
    );
}

#[gpui::test]
fn the_settings_recovery_stays_until_it_is_dismissed(cx: &mut TestAppContext) {
    let session = session(cx);
    let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
    let read = |cx: &mut TestAppContext| {
        session.read_with(cx, |session, _| {
            session.settings_recovery().map(Path::to_owned)
        })
    };
    assert_eq!(read(cx), None);

    session.update(cx, |session, cx| {
        session.set_settings_recovery(moved.clone(), cx)
    });
    assert_eq!(read(cx), Some(moved));
    session.update(cx, |session, cx| session.clear_query(cx));
    assert!(
        read(cx).is_some(),
        "a dismissed launcher keeps the recovery"
    );

    session.update(cx, |session, cx| session.dismiss_settings_recovery(cx));
    assert_eq!(read(cx), None);
}

#[gpui::test]
fn dismissed_gadgets_are_kept(cx: &mut TestAppContext) {
    let session = session(cx);
    let keys = vec!["clipboard-manager".to_owned()];

    session.update(cx, |session, cx| {
        session.set_dismissed_gadgets(keys.clone(), cx)
    });

    assert_eq!(
        session.read_with(cx, |session, _| session.dismissed_gadgets().to_vec()),
        keys
    );
}

#[gpui::test]
fn each_show_gets_the_next_number(cx: &mut TestAppContext) {
    let session = session(cx);
    let numbers = session.update(cx, |session, _| {
        assert_eq!(session.current_show(), 0, "nothing was shown yet");
        [session.begin_show(), session.begin_show()]
    });
    assert_eq!(numbers, [1, 2]);
    assert_eq!(
        session.read_with(cx, |session, _| session.current_show()),
        2
    );
}

#[gpui::test]
fn an_empty_query_keeps_nothing(cx: &mut TestAppContext) {
    let session = session(cx);
    session.update(cx, |session, cx| {
        session.keep_query("calc".into(), cx);
        session.keep_query(String::new(), cx);
    });
    assert_eq!(session.update(cx, |session, _| session.take_query()), None);
}
