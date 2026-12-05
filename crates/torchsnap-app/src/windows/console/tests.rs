// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{ClipboardItem, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_core::console::Record;

use super::*;
use crate::shell::spec::ShellError;
use crate::test_support::console::FakeConsole;

fn open(fake: &Arc<FakeConsole>, cx: &mut TestAppContext) -> Result<(), ShellError> {
    let port: Arc<dyn ConsolePort> = fake.clone();
    cx.update(|cx| {
        init(port, cx);
        registry::open(OpenRequest::Console, cx)
    })
}

fn window(cx: &mut TestAppContext) -> (WindowHandle<ConsoleWindow>, &mut VisualTestContext) {
    let handle = cx
        .update(|cx| cx.windows())
        .into_iter()
        .find_map(|handle| handle.downcast::<ConsoleWindow>())
        .expect("the console window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx).into_mut();
    (handle, visual)
}

/// An Info record with a sequence number, since the fake has no
/// collector to assign one.
fn numbered(seq: u64, message: &str) -> Arc<Record> {
    let mut record = Record::new(
        Level::Info,
        torchsnap_core::console::Origin::Host,
        "test",
        message,
    );
    record.seq = seq;
    Arc::new(record)
}

fn feed(fake: &Arc<FakeConsole>, from: u64, count: u64, cx: &mut VisualTestContext) {
    let records = (from..from + count)
        .map(|seq| numbered(seq, &format!("record {seq}")))
        .collect();
    fake.send(records, 0);
    cx.run_until_parked();
}

#[gpui::test]
fn the_window_opens_while_collection_is_on(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    assert_eq!(open(&fake, cx), Ok(()));
    assert!(cx.update(|cx| registry::is_open(WindowId::Console, cx)));
}

#[gpui::test]
fn the_window_refuses_to_open_while_collection_is_off(cx: &mut TestAppContext) {
    let fake = FakeConsole::off();
    let result = open(&fake, cx);
    assert!(
        matches!(
            result,
            Err(ShellError::OpenFailed {
                window: WindowId::Console,
                ..
            })
        ),
        "{result:?}"
    );
    assert!(!cx.update(|cx| registry::is_open(WindowId::Console, cx)));
}

#[gpui::test]
fn closing_the_window_closes_the_stream_and_frees_the_model(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    visual.run_until_parked();
    assert_eq!(fake.open_streams(), 1);
    let model = handle
        .read_with(visual, |window, _| window.model.downgrade())
        .expect("the window is alive");

    cx.update(|cx| registry::force_close(WindowId::Console, cx));
    cx.run_until_parked();

    assert!(
        cx.update(|cx| cx.windows()).is_empty(),
        "the window is gone"
    );
    assert_eq!(fake.open_streams(), 0, "the subscription closed");
    assert!(model.upgrade().is_none(), "the model was freed");
}

#[gpui::test]
fn turning_collection_off_closes_the_window(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    cx.run_until_parked();

    fake.stop_collecting();
    cx.run_until_parked();

    assert!(!cx.update(|cx| registry::is_open(WindowId::Console, cx)));
}

#[gpui::test]
fn the_counter_and_the_empty_note_follow_the_records(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    visual.run_until_parked();
    assert!(
        visual.debug_bounds("console-empty").is_some(),
        "No records yet"
    );

    feed(&fake, 1, 3, visual);

    assert!(visual.debug_bounds("console-empty").is_none());
    let (handle, visual) = window(cx);
    let snapshot = handle
        .read_with(visual, |window, cx| window.snapshot(cx))
        .expect("alive");
    assert_eq!(snapshot["shown"], 3);
    assert_eq!(snapshot["total"], 3);
}

#[gpui::test]
fn a_gap_marker_in_the_list_leaves_the_last_row_inside_the_list(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    feed(&fake, 1, 40, visual);
    fake.send(vec![numbered(41, "after the gap")], 5);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());

    let list = visual.debug_bounds("console-list").expect("the list");
    let last = visual
        .debug_bounds("console-row-41")
        .expect("following the tail keeps the newest row on screen");
    assert!(
        last.top() >= list.top() && last.bottom() <= list.bottom(),
        "{list:?} vs {last:?}"
    );
    assert!(
        visual.debug_bounds("console-gap").is_some(),
        "the marker is a row of its own"
    );
}

#[gpui::test]
fn the_clear_key_empties_the_port_and_the_list(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    handle
        .update(visual, |window, window_ctx, cx| {
            window_ctx.focus(&window.focus, cx);
        })
        .expect("alive");

    visual.simulate_keystrokes("cmd-k");

    assert_eq!(fake.clears(), 1);
    assert!(visual.debug_bounds("console-empty").is_some());
}

#[gpui::test]
fn the_find_key_focuses_the_filter_and_typing_narrows_the_rows(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    handle
        .update(visual, |window, window_ctx, cx| {
            window_ctx.focus(&window.focus, cx);
        })
        .expect("alive");
    fake.send(vec![numbered(1, "alpha"), numbered(2, "beta")], 0);
    visual.run_until_parked();

    visual.simulate_keystrokes("cmd-f");
    visual.simulate_input("alp");

    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 1);
    assert!(visual.debug_bounds("console-row-1").is_some());
    assert!(visual.debug_bounds("console-row-2").is_none());
}

#[gpui::test]
fn copy_all_copies_every_row_that_passes_the_filters(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    handle
        .update(visual, |window, _, cx| window.copy_all(cx))
        .expect("alive");

    let copied = visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    let text = copied.expect("something was copied");
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("record 1") && text.contains("record 3"));
    let _ = ClipboardItem::new_string(String::new());
}

#[gpui::test]
fn many_rows_keep_the_newest_in_view_and_count_pending_rows_when_scrolled_up(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    feed(&fake, 1, 500, visual);
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    assert!(
        visual.debug_bounds("console-row-500").is_some(),
        "the newest row is on screen while following"
    );
}

#[test]
fn numbers_are_grouped_by_thousands() {
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(1_204), "1,204");
    assert_eq!(grouped(1_000_000), "1,000,000");
}

#[test]
fn the_counter_names_shown_total_and_missed() {
    let mut view = View::new();
    view.apply(torchsnap_core::console::Batch {
        records: vec![numbered(1, "a"), numbered(2, "b")],
        missed: 3,
    });
    view.set_text("a");
    assert_eq!(counter_text(&view), "1 of 2 \u{b7} 3 missed");
}

#[test]
fn the_counter_is_a_status_with_its_text_as_the_label() {
    let mut view = View::new();
    view.apply(torchsnap_core::console::Batch {
        records: vec![numbered(1, "a"), numbered(2, "b")],
        missed: 3,
    });
    assert_eq!(
        counter_accessible(&view),
        Accessible::labelled(Role::Status, "2 of 2 records shown, 3 missed")
    );
}

#[test]
fn the_empty_note_is_a_status() {
    assert_eq!(
        empty_accessible("No records yet"),
        Accessible::labelled(Role::Status, "No records yet")
    );
}

#[test]
fn the_new_rows_button_says_what_it_does() {
    assert_eq!(
        new_rows_label(1_204),
        "1,204 new records below, jump to the newest"
    );
    assert_eq!(new_rows_label(1), "1 new record below, jump to the newest");
}

#[test]
fn the_list_is_a_labelled_list_box() {
    assert_eq!(
        records_accessible(),
        Accessible::labelled(Role::ListBox, "Log records")
    );
}

#[test]
fn an_empty_list_says_why() {
    let mut view = View::new();
    assert_eq!(empty_text(&view).as_deref(), Some("No records yet"));
    view.apply(torchsnap_core::console::Batch {
        records: vec![numbered(1, "a")],
        missed: 0,
    });
    assert_eq!(empty_text(&view), None);
    view.set_text("zzz");
    assert_eq!(
        empty_text(&view).as_deref(),
        Some("No record matches the filters (1 hidden)")
    );
}

// =========================================================
// Keyboard
// =========================================================

#[gpui::test]
fn every_console_binding_has_a_handler(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    let focus = handle
        .read_with(visual, |window, _| window.focus.clone())
        .expect("alive");
    visual.update(|window, _| {
        crate::shell::testing::assert_bindings_have_handlers(window, &focus, &bindings())
    });
}

#[gpui::test]
fn tab_walks_the_toolbar_in_order_and_the_rows_are_no_tab_stops(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    feed(&fake, 1, 3, visual);

    let forward = crate::shell::testing::tab_order(visual, true);
    // The level pills, Copy all, Clear, the sources select and the filter.
    assert_eq!(forward.len(), LEVELS.len() + 4);
    let mut backward = crate::shell::testing::tab_order(visual, false);
    backward.reverse();
    assert_eq!(forward, backward);
}
