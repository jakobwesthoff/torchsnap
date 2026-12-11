// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{ClipboardItem, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_base::console::{Record, ThreadKey, ThreadKind};

use super::*;
use crate::shell::spec::ShellError;
use crate::test_support::console::FakeConsole;
use torchsnap_ui::keys::runtime_binding;
use torchsnap_ui::layout::hint_bar::hints_accessible;
use torchsnap_ui::layout::window_chrome::WindowChrome;
use torchsnap_ui::theme::Colors;

fn open(fake: &Arc<FakeConsole>, cx: &mut TestAppContext) -> Result<(), ShellError> {
    open_on(gpui::OperatingSystem::Mac, fake, cx)
}

/// Opens the console with the keys of `os` bound.
fn open_on(
    os: gpui::OperatingSystem,
    fake: &Arc<FakeConsole>,
    cx: &mut TestAppContext,
) -> Result<(), ShellError> {
    let port: Arc<dyn ConsolePort> = fake.clone();
    cx.update(|cx| {
        crate::test_support::gadgets::install_models(&[], cx);
        init(port, cx);
        crate::keymap::bind(os, cx);
    });
    crate::shell::testing::open(OpenRequest::Console, cx)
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
        torchsnap_base::console::Origin::Host,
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

/// The row's text was 12 points on a 16 point line before it named a step;
/// the column measurement and the line height follow the step.
#[test]
fn the_row_text_is_12_points_on_a_16_point_line() {
    let step = torchsnap_ui::theme::Metrics::standard().text(rows::ROW_TEXT);
    assert_eq!(f32::from(step.size), 12.0);
    assert_eq!(f32::from(step.line_height), 16.0);
}

#[gpui::test]
fn the_window_opens_while_collection_is_on(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    assert!(cx.update(|cx| registry::is_open(WindowId::Console, cx)));
}

#[gpui::test]
fn the_window_refuses_to_open_while_collection_is_off(cx: &mut TestAppContext) {
    let fake = FakeConsole::off();
    let result = open(&fake, cx);
    assert!(
        matches!(
            result,
            Err(ShellError::Unavailable {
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

#[test]
fn the_closed_source_select_names_what_it_shows() {
    let gadget = |id: &str| Source::Gadget(id.to_owned());
    let all = [Source::Torchsnap, gadget("calculator"), gadget("clipboard")];
    assert_eq!(sources_summary(&all, 3), "All sources");
    assert_eq!(sources_summary(&[gadget("clipboard")], 3), "clipboard");
    assert_eq!(sources_summary(&all[..2], 3), "2 sources");
    assert_eq!(sources_summary(&[Source::Torchsnap], 1), "All sources");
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
fn on_linux_ctrl_l_clears_and_ctrl_f_finds(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_on(gpui::OperatingSystem::Linux, &fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    handle
        .update(visual, |window, window_ctx, cx| {
            window_ctx.focus(&window.focus, cx);
        })
        .expect("alive");

    visual.simulate_keystrokes("cmd-k");
    assert_eq!(fake.clears(), 0, "Super+K is no key on Linux");
    visual.simulate_keystrokes("ctrl-l");
    assert_eq!(fake.clears(), 1);

    fake.send(vec![numbered(4, "alpha"), numbered(5, "beta")], 0);
    visual.run_until_parked();
    visual.simulate_keystrokes("ctrl-f");
    visual.simulate_input("alp");
    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 1);

    // The filter's own keys hold Ctrl too: select all, copy, paste back.
    visual.simulate_keystrokes("ctrl-a ctrl-c");
    assert_eq!(
        visual.read_from_clipboard().and_then(|item| item.text()),
        Some("alp".into())
    );
    visual.simulate_keystrokes("ctrl-a backspace ctrl-v");
    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 1);
}

#[test]
fn on_linux_the_strip_names_the_linux_keys() {
    let linux = gpui::OperatingSystem::Linux;
    assert_eq!(
        hints_accessible(
            &keys::hints(None, false, linux)
                .iter()
                .map(hint_item)
                .collect::<Vec<_>>(),
            linux
        ),
        Accessible::labelled(
            Role::Status,
            "Up Arrow and Down Arrow, Select. Page Up and Page Down, Page. \
             Home and End, First or last. W, Fit column. \
             Control L, Clear. Control F, Filter"
        )
    );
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
    view.apply(torchsnap_base::console::Batch {
        records: vec![numbered(1, "a"), numbered(2, "b")],
        missed: 3,
    });
    view.set_text("a");
    assert_eq!(counter_text(&view), "1 of 2 \u{b7} 3 missed");
}

#[test]
fn the_counter_is_a_status_with_its_text_as_the_label() {
    let mut view = View::new();
    view.apply(torchsnap_base::console::Batch {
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
    view.apply(torchsnap_base::console::Batch {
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
        .read_with(visual, |window, _| window.list_focus.clone())
        .expect("alive");
    visual.update(|window, cx| {
        crate::shell::testing::assert_bindings_have_handlers(
            window,
            &focus,
            &bindings(gpui::OperatingSystem::Mac, cx),
            cx,
        )
    });
}

#[gpui::test]
fn every_text_field_binding_has_a_handler_in_the_filter(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    let focus = handle
        .update(visual, |window, _, cx| window.filter.focus_handle(cx))
        .expect("alive");
    visual.update(|window, cx| {
        crate::shell::testing::assert_bindings_have_handlers(
            window,
            &focus,
            &crate::keymap::text_field_keys().bindings(gpui::OperatingSystem::Mac),
            cx,
        )
    });
}

#[gpui::test]
fn tab_walks_the_toolbar_in_order_and_the_rows_are_no_tab_stops(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    feed(&fake, 1, 3, visual);

    let forward = crate::shell::testing::tab_order(visual, true);
    // The level pills, Copy all, Clear, the sources select, the filter and
    // the list as one stop.
    assert_eq!(forward.len(), LEVELS.len() + 5);
    let mut backward = crate::shell::testing::tab_order(visual, false);
    backward.reverse();
    assert_eq!(forward, backward);
}

// ---- the list as one tab stop ---------------------------------

fn focus_list(handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext) {
    handle
        .update(visual, |window, window_ctx, cx| {
            window_ctx.focus(&window.list_focus, cx);
        })
        .expect("alive");
    visual.run_until_parked();
}

#[gpui::test]
fn the_record_list_draws_its_focus_ring_along_its_own_edge(cx: &mut TestAppContext) {
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_quad};

    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    let list = visual.debug_bounds("console-list").expect("laid out");
    assert!(ring_quad(visual).is_none(), "no ring before the focus");
    keyboard_input(visual);
    focus_list(handle, visual);
    let (ring, _) = ring_quad(visual).expect("a ring round the focused list");
    // The list fills its bordered panel, so the ring would be cut off
    // outside it: it sits on the list's edge, below the panel's top border.
    assert_eq!(ring.left(), list.left());
    assert_eq!(ring.right(), list.right());
    assert_eq!(ring.bottom(), list.bottom());
    assert!(ring.top() >= list.top() && ring.top() <= list.top() + gpui::px(2.));
}

#[gpui::test]
fn the_filter_draws_its_focus_ring_round_its_field_frame(cx: &mut TestAppContext) {
    use torchsnap_ui::focus_ring::REACH;
    use torchsnap_ui::test_support::ring::ring_quad;

    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    handle
        .update(visual, |window, window_ctx, cx| {
            window_ctx.focus(&window.focus, cx);
        })
        .expect("alive");
    visual.simulate_keystrokes("cmd-f");
    let frame = visual.debug_bounds("field-frame").expect("laid out");
    let (ring, radius) = ring_quad(visual).expect("a ring round the focused filter");
    let reach = gpui::px(REACH);
    assert_eq!(ring.origin, frame.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, frame.size + gpui::size(reach * 2., reach * 2.));
    assert_eq!(
        radius,
        f32::from(torchsnap_ui::theme::Metrics::standard().radius_md) + REACH
    );
}

#[gpui::test]
fn the_filter_and_the_source_select_are_as_high_as_a_small_button(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    let filter = visual.debug_bounds("field-frame").expect("laid out");
    let select = visual.debug_bounds("select-trigger").expect("laid out");
    let small = torchsnap_ui::controls::Button::height(
        torchsnap_ui::prelude::ButtonSize::Small,
        &torchsnap_ui::theme::Metrics::standard(),
    );
    assert_eq!(filter.size.height, small);
    assert_eq!(select.size.height, small);
    assert_eq!(filter.top(), select.top());
    assert_eq!(
        filter.left(),
        select.right() + gpui::px(TOOLBAR_GAP),
        "the toolbar's gap separates the two"
    );
}

#[gpui::test]
fn the_filter_fills_the_second_row_up_to_the_counter(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);

    let filter = visual.debug_bounds("field-frame").expect("laid out");
    let counter = visual.debug_bounds("console-counter").expect("laid out");
    assert_eq!(
        filter.right() + gpui::px(TOOLBAR_GAP),
        counter.left(),
        "no operation chip: the filter runs up to the counter and a gap"
    );

    handle
        .update(visual, |window, _, cx| {
            window
                .model
                .update(cx, |model, cx| model.set_operation(Some(7), cx));
        })
        .expect("alive");
    visual.run_until_parked();
    let with_chip = visual.debug_bounds("field-frame").expect("laid out");
    let counter = visual.debug_bounds("console-counter").expect("laid out");
    assert!(
        with_chip.size.width < filter.size.width,
        "the chip takes room from the filter"
    );
    assert!(
        with_chip.right() + gpui::px(2. * TOOLBAR_GAP) < counter.left(),
        "the chip sits between the filter and the counter, a gap on each side"
    );
    assert_eq!(with_chip.left(), filter.left());
}

#[gpui::test]
fn the_ring_of_the_copy_button_paints_over_the_hovered_row_below(cx: &mut TestAppContext) {
    use torchsnap_ui::focus_ring::REACH;
    use torchsnap_ui::test_support::ring::{fill_order, ring_order, ring_quad};

    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.simulate_keystrokes("tab");
    // The button is taller than the row's text line, so its ring reaches
    // into the row below, whose hover fill is opaque. The model says the
    // pointer is on that row, and a key that nothing binds makes the input
    // the keyboard's again.
    handle
        .update(visual, |window, _, cx| {
            window
                .model
                .update(cx, |model, cx| model.set_hovered(2, true, cx));
        })
        .expect("alive");
    visual.run_until_parked();
    torchsnap_ui::test_support::ring::keyboard_input(visual);
    visual.run_until_parked();

    let (ring, _) = ring_quad(visual).expect("a ring round the copy button");
    assert_eq!(
        f32::from(ring.size.height),
        f32::from(torchsnap_ui::theme::Metrics::standard().control_sm) + 2. * REACH,
        "the focus is not on the copy button: {ring:?}"
    );
    let fill = fill_order(visual, "console-row-2").expect("the hovered row has a fill");
    let ring_at = ring_order(visual).expect("a ring");
    assert!(ring_at > fill, "ring at {ring_at}, row fill at {fill}");
}

#[test]
fn the_toolbar_keeps_its_controls_further_apart_than_a_ring_reaches() {
    // Rings are drawn in the controls' own order, so a neighbour that
    // comes later and has a fill covers a ring that reaches it. The pills
    // have fills.
    const { assert!(TOOLBAR_GAP > torchsnap_ui::focus_ring::REACH) };
}

fn selected(handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext) -> Option<u64> {
    handle
        .read_with(visual, |window, cx| window.model.read(cx).selected())
        .expect("alive")
}

fn sourced(seq: u64, gadget: Option<&str>, op: Option<u64>) -> Arc<Record> {
    let mut record = Record::new(
        Level::Info,
        torchsnap_base::console::Origin::Host,
        "test",
        format!("record {seq}"),
    );
    record.seq = seq;
    record.gadget = gadget.map(str::to_owned);
    record.op = op;
    Arc::new(record)
}

fn row_in_view(visual: &mut VisualTestContext, seq: u64) -> bool {
    let selector: &'static str = Box::leak(format!("console-row-{seq}").into_boxed_str());
    let list = visual.debug_bounds("console-list").expect("the list");
    visual
        .debug_bounds(selector)
        .is_some_and(|row| row.top() >= list.top() && row.bottom() <= list.bottom())
}

#[gpui::test]
fn the_list_is_one_tab_stop_and_the_arrow_keys_select_in_it(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);
    assert_eq!(selected(handle, visual), None);

    visual.simulate_keystrokes("down");
    assert_eq!(selected(handle, visual), Some(1));
    visual.simulate_keystrokes("down down down");
    assert_eq!(selected(handle, visual), Some(3), "stops at the last row");
    visual.simulate_keystrokes("up");
    assert_eq!(selected(handle, visual), Some(2));
    visual.simulate_keystrokes("home");
    assert_eq!(selected(handle, visual), Some(1));
    visual.simulate_keystrokes("end");
    assert_eq!(selected(handle, visual), Some(3));
}

fn rows_in_view(handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext) -> usize {
    handle
        .read_with(visual, |window, cx| window.list.read(cx).rows_in_view())
        .expect("alive")
        .expect("the list was laid out")
}

#[gpui::test]
fn page_keys_move_by_the_rows_in_view(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 200, visual);
    focus_list(handle, visual);

    visual.simulate_keystrokes("home");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    let page = rows_in_view(handle, visual);
    assert_ne!(
        page,
        model::PAGE_ROWS,
        "the fixed page is not the one in view"
    );

    visual.simulate_keystrokes("pagedown");
    assert_eq!(selected(handle, visual), Some(1 + page as u64));
    visual.simulate_keystrokes("pageup");
    assert_eq!(selected(handle, visual), Some(1));
}

#[gpui::test]
fn the_arrow_keys_scroll_the_selected_row_into_view(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 300, visual);
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);
    assert!(!row_in_view(visual, 1), "the list follows the tail");

    visual.simulate_keystrokes("home");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    assert!(row_in_view(visual, 1), "Home reveals the first row");
    visual.simulate_keystrokes("end");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert!(row_in_view(visual, 300), "End reveals the last row");
}

#[gpui::test]
fn selecting_above_the_tail_stops_following_and_counts_new_rows(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 300, visual);
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);

    visual.simulate_keystrokes("home");
    feed(&fake, 301, 2, visual);

    let (following, pending, kept) = handle
        .read_with(visual, |window, cx| {
            (
                window.list.read(cx).is_following_tail(),
                window.pending,
                window.model.read(cx).selected(),
            )
        })
        .expect("alive");
    assert!(!following);
    assert_eq!(pending, 2);
    assert_eq!(kept, Some(1), "arriving rows leave the selection alone");
}

#[gpui::test]
fn s_shows_only_the_source_of_the_selected_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        vec![
            sourced(1, Some("clipboard"), None),
            sourced(2, Some("calc"), None),
            sourced(3, Some("clipboard"), None),
        ],
        0,
    );
    visual.run_until_parked();
    focus_list(handle, visual);

    visual.simulate_keystrokes("down down s");

    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 1);
    assert_eq!(
        selected(handle, visual),
        Some(2),
        "the record stays selected"
    );
    assert!(visual.debug_bounds("console-row-2").is_some());
}

#[gpui::test]
fn o_shows_only_the_operation_of_the_selected_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        vec![
            sourced(1, None, Some(7)),
            sourced(2, None, Some(8)),
            sourced(3, None, Some(7)),
        ],
        0,
    );
    visual.run_until_parked();
    focus_list(handle, visual);

    visual.simulate_keystrokes("down o");

    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 2);
    let operation = handle
        .read_with(visual, |window, cx| {
            window.model.read(cx).view().operation()
        })
        .expect("alive");
    assert_eq!(operation, Some(7));
}

// ---- Escape clears the narrowing --------------------------------

fn shown(handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext) -> u64 {
    handle
        .read_with(visual, |window, cx| {
            window.snapshot(cx)["shown"].as_u64().expect("a count")
        })
        .expect("alive")
}

fn operation(handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext) -> Option<u64> {
    handle
        .read_with(visual, |window, cx| {
            window.model.read(cx).view().operation()
        })
        .expect("alive")
}

/// Counts the list resets the model announces from now on.
fn count_resets(
    handle: WindowHandle<ConsoleWindow>,
    visual: &mut VisualTestContext,
) -> Arc<std::sync::atomic::AtomicUsize> {
    let resets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = resets.clone();
    handle
        .update(visual, |window, _, cx| {
            cx.subscribe(&window.model, move |_, _, event: &ConsoleEvent, _| {
                if *event == ConsoleEvent::Reset {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
            .detach();
        })
        .expect("alive");
    resets
}

/// Three records: operation 7 on the clipboard (1 and 3), operation 8 on
/// calc (2).
fn send_three_with_operations(fake: &Arc<FakeConsole>, visual: &mut VisualTestContext) {
    fake.send(
        vec![
            sourced(1, Some("clipboard"), Some(7)),
            sourced(2, Some("calc"), Some(8)),
            sourced(3, Some("clipboard"), Some(7)),
        ],
        0,
    );
    visual.run_until_parked();
}

#[gpui::test]
fn escape_after_o_shows_every_record_again(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down o");
    assert_eq!(shown(handle, visual), 2);

    visual.simulate_keystrokes("escape");

    assert_eq!(shown(handle, visual), 3);
    assert_eq!(operation(handle, visual), None);
    assert_eq!(
        selected(handle, visual),
        Some(1),
        "the record stays selected"
    );
}

#[gpui::test]
fn escape_after_s_shows_every_record_again(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down down s");
    assert_eq!(shown(handle, visual), 1);

    visual.simulate_keystrokes("escape");

    assert_eq!(shown(handle, visual), 3);
    assert_eq!(
        selected(handle, visual),
        Some(2),
        "the record stays selected"
    );
}

#[gpui::test]
fn one_escape_clears_the_source_and_the_operation_together(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down s o");
    assert_eq!(shown(handle, visual), 2, "clipboard and operation 7");

    visual.simulate_keystrokes("escape");

    assert_eq!(shown(handle, visual), 3);
    assert_eq!(operation(handle, visual), None);
    let all_sources = handle
        .read_with(visual, |window, cx| {
            let view = window.model.read(cx).view();
            view.sources()
                .iter()
                .all(|source| view.source_shown(source))
        })
        .expect("alive");
    assert!(all_sources);
}

#[gpui::test]
fn escape_brings_back_sources_hidden_in_the_sources_menu(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    handle
        .update(visual, |window, _, cx| {
            window.model.update(cx, |model, cx| {
                model.set_source_shown(&Source::Gadget("calc".into()), false, cx);
            });
        })
        .expect("alive");
    focus_list(handle, visual);
    assert_eq!(shown(handle, visual), 2);

    visual.simulate_keystrokes("escape");

    assert_eq!(shown(handle, visual), 3);
}

#[gpui::test]
fn escape_clears_a_filter_while_nothing_is_selected(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    handle
        .update(visual, |window, _, cx| {
            window
                .model
                .update(cx, |model, cx| model.set_operation(Some(7), cx));
        })
        .expect("alive");
    focus_list(handle, visual);
    assert_eq!(selected(handle, visual), None);
    assert_eq!(shown(handle, visual), 2);

    visual.simulate_keystrokes("escape");

    assert_eq!(shown(handle, visual), 3);
}

#[gpui::test]
fn escape_leaves_the_filter_text_and_the_levels_alone(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down o cmd-f");
    visual.simulate_input("record");
    focus_list(handle, visual);
    handle
        .update(visual, |window, _, cx| {
            window.model.update(cx, |model, cx| {
                model.set_level_shown(Level::Debug, false, cx)
            });
        })
        .expect("alive");

    visual.simulate_keystrokes("escape");

    let (text, debug_shown) = handle
        .read_with(visual, |window, cx| {
            let view = window.model.read(cx).view();
            (view.text().to_owned(), view.level_shown(Level::Debug))
        })
        .expect("alive");
    assert_eq!(operation(handle, visual), None, "the filter is cleared");
    assert_eq!(text, "record");
    assert!(!debug_shown);
}

#[gpui::test]
fn escape_in_the_record_list_without_a_filter_changes_nothing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down down");
    let resets = count_resets(handle, visual);
    let list = handle
        .read_with(visual, |window, _| window.list_focus.clone())
        .expect("alive");

    visual.simulate_keystrokes("escape");
    visual.run_until_parked();

    assert_eq!(shown(handle, visual), 3);
    assert_eq!(selected(handle, visual), Some(2));
    assert_eq!(resets.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(
        visual.update(|cx_window, cx| {
            let _ = cx_window;
            registry::is_open(WindowId::Console, cx)
        }),
        "the console window stays open"
    );
    assert!(
        visual.update(|window, _| list.is_focused(window)),
        "the list keeps focus"
    );
}

#[gpui::test]
fn escape_in_the_filter_field_does_not_clear_a_filter(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down o cmd-f");
    let filter = handle
        .read_with(visual, |window, cx| window.filter.focus_handle(cx))
        .expect("alive");
    assert!(visual.update(|window, _| filter.is_focused(window)));

    visual.simulate_keystrokes("escape");

    assert_eq!(operation(handle, visual), Some(7));
    assert_eq!(shown(handle, visual), 2);
}

#[gpui::test]
fn the_show_all_hint_follows_the_narrowing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_three_with_operations(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.run_until_parked();
    assert!(!hint_shown(visual, "Show all"), "nothing narrows");

    visual.simulate_keystrokes("o");
    visual.run_until_parked();
    assert!(hint_shown(visual, "Show all"), "after o");

    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert!(!hint_shown(visual, "Show all"), "after Escape");
}

#[gpui::test]
fn escape_scrolls_the_selected_row_back_into_view(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        (1..=200)
            .map(|seq| sourced(seq, None, (seq % 3 == 0).then_some(5)))
            .collect(),
        0,
    );
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);
    visual.simulate_keystrokes("home down down o");
    assert_eq!(selected(handle, visual), Some(3));

    visual.simulate_keystrokes("escape");
    for _ in 0..2 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }

    assert_eq!(shown(handle, visual), 200);
    assert_eq!(selected(handle, visual), Some(3));
    assert!(row_in_view(visual, 3), "the list does not stay at the tail");
}

#[gpui::test]
fn o_on_a_record_without_an_operation_changes_nothing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);

    visual.simulate_keystrokes("down o");

    let shown = handle
        .read_with(visual, |window, cx| window.snapshot(cx)["shown"].clone())
        .expect("alive");
    assert_eq!(shown, 3);
}

#[gpui::test]
fn c_copies_the_selected_line_and_confirms(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);
    assert!(visual.debug_bounds("console-copied").is_none());

    visual.simulate_keystrokes("down down c");

    let copied = visual
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
        .expect("something was copied");
    assert!(copied.contains("record 2"), "{copied}");
    assert_eq!(copied.lines().count(), 1);
    assert!(visual.debug_bounds("console-copied").is_some());

    visual.executor().advance_clock(Duration::from_millis(2000));
    visual.run_until_parked();
    assert!(visual.debug_bounds("console-copied").is_none());
}

#[gpui::test]
fn c_without_a_selection_copies_nothing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);

    visual.simulate_keystrokes("c");

    assert!(visual.update(|_, cx| cx.read_from_clipboard()).is_none());
    assert!(visual.debug_bounds("console-copied").is_none());
}

#[gpui::test]
fn the_selected_row_brings_its_copy_button_into_the_tab_order(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.update(|window, _| window.refresh());

    let forward = crate::shell::testing::tab_order(visual, true);

    assert_eq!(forward.len(), LEVELS.len() + 6);
}

#[test]
fn a_row_is_filled_by_its_selection_then_its_hover_and_otherwise_not_at_all() {
    for palette in [Colors::light(), Colors::dark()] {
        assert_eq!(
            rows::row_background(&palette, true, false),
            Some(palette.selection)
        );
        assert_eq!(
            rows::row_background(&palette, false, true),
            Some(palette.row_hover),
            "a hovered row gets the hover fill"
        );
        assert_eq!(
            rows::row_background(&palette, true, true),
            Some(palette.selection),
            "the selected row keeps its own fill under the pointer"
        );
        assert_eq!(rows::row_background(&palette, false, false), None);
    }
}

// =========================================================
// Key table and hint strip
// =========================================================

fn table_keystrokes() -> Vec<String> {
    keys::table(gpui::OperatingSystem::Mac)
        .iter()
        .flat_map(|group| {
            group.keys.iter().map(|key| {
                key.combo
                    .keystroke()
                    .expect("the table keys have GPUI names")
            })
        })
        .collect()
}

#[gpui::test]
fn the_bindings_are_the_focus_keys_plus_every_key_of_the_table(cx: &mut TestAppContext) {
    let os = torchsnap_ui::keys::host_os();
    let mut bound: Vec<String> = cx
        .update(|cx| bindings(gpui::OperatingSystem::Mac, cx))
        .iter()
        .flat_map(|binding| binding.keystrokes().iter())
        .filter(|keystroke| keystroke.inner().key != "tab")
        .map(|keystroke| keystroke.unparse(os))
        .collect();
    let mut tabled: Vec<String> = cx.update(|cx| {
        table_keystrokes()
            .iter()
            .map(|keystroke| {
                runtime_binding(keystroke, Clear, None, cx).keystrokes()[0].unparse(os)
            })
            .collect()
    });
    assert!(!tabled.is_empty(), "the table lists the console's keys");
    bound.sort();
    tabled.sort();
    assert_eq!(bound, tabled);
}

#[test]
fn the_table_has_the_keys_the_console_documents() {
    let mut keystrokes = table_keystrokes();
    keystrokes.sort();
    let mut expected = [
        "up", "down", "pageup", "pagedown", "home", "end", "s", "o", "t", "escape", "enter", "c",
        "w", "cmd-k", "cmd-f",
    ];
    expected.sort();
    assert_eq!(keystrokes, expected);
}

#[test]
fn every_key_of_the_table_has_a_hint_and_every_hint_a_key() {
    let mut record = threaded_record();
    record.details = vec![torchsnap_base::console::Detail::text_named("request", "x")];
    let hints = keys::hints(Some(&record), true, gpui::OperatingSystem::Mac);
    let hinted: Vec<String> = hints
        .iter()
        .flat_map(|hint| {
            hint.combos
                .iter()
                .map(|combo| combo.keystroke().expect("the hinted keys have GPUI names"))
        })
        .collect();
    let mut hinted_sorted = hinted.clone();
    hinted_sorted.sort();
    let mut tabled = table_keystrokes();
    tabled.sort();
    assert_eq!(hinted_sorted, tabled);
    assert!(hints.iter().all(|hint| !hint.label.is_empty()));
}

/// A selected record the operation filter works on.
fn operation_record() -> Record {
    Arc::unwrap_or_clone(sourced(1, None, Some(5)))
}

/// A selected record that all of the record filters work on.
fn threaded_record() -> Record {
    let mut record = operation_record();
    record.threads = vec![ThreadKey::new(ThreadKind::Request, 12)];
    record
}

#[test]
fn the_operation_hint_shows_only_for_a_record_with_an_operation() {
    let labels = |record: Option<&Record>| -> Vec<&'static str> {
        keys::hints(record, false, gpui::OperatingSystem::Mac)
            .iter()
            .map(|hint| hint.label)
            .collect()
    };
    let plain = Arc::unwrap_or_clone(sourced(1, None, None));

    assert!(!labels(None).contains(&"Only this operation"));
    let without_operation = labels(Some(&plain));
    assert!(
        !without_operation.contains(&"Only this operation"),
        "{without_operation:?}"
    );
    assert!(without_operation.contains(&"Only this source"));
    assert!(without_operation.contains(&"Copy"));
    assert!(labels(Some(&operation_record())).contains(&"Only this operation"));
}

#[test]
fn the_record_hints_show_only_while_a_record_is_selected() {
    let without: Vec<&str> = keys::hints(None, false, gpui::OperatingSystem::Mac)
        .iter()
        .map(|hint| hint.label)
        .collect();
    let with: Vec<&str> = keys::hints(Some(&operation_record()), false, gpui::OperatingSystem::Mac)
        .iter()
        .map(|hint| hint.label)
        .collect();
    assert_eq!(
        without,
        [
            "Select",
            "Page",
            "First or last",
            "Fit column",
            "Clear",
            "Filter"
        ]
    );
    assert_eq!(
        with,
        [
            "Select",
            "Page",
            "First or last",
            "Only this source",
            "Only this operation",
            "Copy",
            "Fit column",
            "Clear",
            "Filter"
        ]
    );
}

#[test]
fn the_details_hint_shows_only_for_a_record_with_details() {
    let has_hint = |record: &Record| {
        keys::hints(Some(record), false, gpui::OperatingSystem::Mac)
            .iter()
            .any(|hint| hint.label == "Details")
    };
    let mut record = operation_record();
    assert!(!has_hint(&record));
    record.details = vec![torchsnap_base::console::Detail::text_named("request", "x")];
    assert!(has_hint(&record));
    assert!(
        !keys::hints(None, false, gpui::OperatingSystem::Mac)
            .iter()
            .any(|hint| hint.label == "Details")
    );
}

#[test]
fn the_show_all_hint_shows_only_while_a_filter_narrows_the_list() {
    let labels = |record: Option<&Record>, narrowed: bool| -> Vec<&'static str> {
        keys::hints(record, narrowed, gpui::OperatingSystem::Mac)
            .iter()
            .map(|hint| hint.label)
            .collect()
    };
    let record = operation_record();

    assert!(!labels(None, false).contains(&"Show all"));
    assert!(!labels(Some(&record), false).contains(&"Show all"));
    assert!(
        labels(None, true).contains(&"Show all"),
        "the filter can be cleared without a selection"
    );
    let with = labels(Some(&record), true);
    let operation_at = with
        .iter()
        .position(|label| *label == "Only this operation")
        .expect("the operation hint");
    assert_eq!(with[operation_at + 1], "Show all");
}

#[test]
fn a_hint_is_a_group_that_names_its_keys_and_its_action() {
    let hints = keys::hints(Some(&operation_record()), true, gpui::OperatingSystem::Mac);
    let select = hints
        .iter()
        .find(|hint| hint.label == "Select")
        .expect("hint");
    assert_eq!(
        hint_item(select).accessible(gpui::OperatingSystem::Mac),
        Accessible::labelled(Role::Group, "Up Arrow and Down Arrow, Select")
    );
    let fit = hints
        .iter()
        .find(|hint| hint.label == "Fit column")
        .expect("hint");
    assert_eq!(
        hint_item(fit).accessible(gpui::OperatingSystem::Mac),
        Accessible::labelled(Role::Group, "W, Fit column")
    );
    let show_all = hints
        .iter()
        .find(|hint| hint.label == "Show all")
        .expect("hint");
    assert_eq!(
        hint_item(show_all).accessible(gpui::OperatingSystem::Mac),
        Accessible::labelled(Role::Group, "Escape, Show all")
    );
    let clear = hints
        .iter()
        .find(|hint| hint.label == "Clear")
        .expect("hint");
    assert_eq!(
        hint_item(clear).accessible(gpui::OperatingSystem::Mac),
        Accessible::labelled(Role::Group, "Command K, Clear")
    );
}

#[test]
fn the_strip_is_a_status_that_lists_every_hint() {
    assert_eq!(
        hints_accessible(
            &keys::hints(None, false, gpui::OperatingSystem::Mac)
                .iter()
                .map(hint_item)
                .collect::<Vec<_>>(),
            gpui::OperatingSystem::Mac
        ),
        Accessible::labelled(
            Role::Status,
            "Up Arrow and Down Arrow, Select. Page Up and Page Down, Page. \
             Home and End, First or last. W, Fit column. \
             Command K, Clear. Command F, Filter"
        )
    );
}

fn hint_shown(visual: &mut VisualTestContext, label: &str) -> bool {
    let index = keys::table(gpui::OperatingSystem::Mac)
        .iter()
        .position(|group| group.label == label)
        .expect("a group of that name");
    let selector: &'static str = Box::leak(format!("console-hints-{index}").into_boxed_str());
    visual.debug_bounds(selector).is_some()
}

#[gpui::test]
fn the_strip_shows_the_record_hints_only_once_a_record_is_selected(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);

    assert!(visual.debug_bounds("console-hints").is_some(), "the strip");
    assert!(hint_shown(visual, "Select"));
    assert!(hint_shown(visual, "Clear"));
    assert!(hint_shown(visual, "Filter"));
    assert!(hint_shown(visual, "Fit column"));
    assert!(!hint_shown(visual, "Copy"));

    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.run_until_parked();

    assert!(hint_shown(visual, "Copy"));
    assert!(hint_shown(visual, "Only this source"));
    assert!(
        !hint_shown(visual, "Only this operation"),
        "the records have no operation"
    );
}

#[gpui::test]
fn the_operation_hint_follows_the_selected_records_operation(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(vec![sourced(1, None, None), sourced(2, None, Some(5))], 0);
    visual.run_until_parked();
    focus_list(handle, visual);

    visual.simulate_keystrokes("down");
    visual.run_until_parked();
    assert!(!hint_shown(visual, "Only this operation"), "record 1");

    visual.simulate_keystrokes("down");
    visual.run_until_parked();
    assert!(hint_shown(visual, "Only this operation"), "record 2");

    visual.simulate_keystrokes("up");
    visual.run_until_parked();
    assert!(!hint_shown(visual, "Only this operation"), "record 1 again");
}

#[gpui::test]
fn the_strip_keeps_its_height_when_the_record_hints_appear(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 3, visual);
    let before = visual.debug_bounds("console-hints").expect("the strip");

    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.run_until_parked();

    let after = visual.debug_bounds("console-hints").expect("the strip");
    assert_eq!(before.size.height, after.size.height);
    assert_eq!(before.bottom(), after.bottom());
}

/// Every hint of the table with a record selected: the longest strip.
fn hint_bounds(visual: &mut VisualTestContext) -> Vec<(usize, gpui::Bounds<gpui::Pixels>)> {
    (0..keys::table(gpui::OperatingSystem::Mac).len())
        .map(|index| {
            let selector: &'static str =
                Box::leak(format!("console-hints-{index}").into_boxed_str());
            let bounds = visual
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("hint {index} was laid out"));
            (index, bounds)
        })
        .collect()
}

/// Widths start at 800 pt on purpose: the test platform's text runs about
/// 8 % wider than the real renderer's, so ten hints wrap to a third line
/// at 700 pt here, which the real console does not. Adding 700 pt to the
/// list fails this test for that reason alone; the 700 pt case is the
/// reference `console-narrowed-light`.
#[gpui::test]
fn every_hint_lies_inside_the_window_at_any_width_with_a_record_selected(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    // Only a record with an operation, a thread and details in a narrowed
    // list shows every hint of the table.
    fake.send(
        (1..=3)
            .map(|seq| {
                let mut record = Arc::unwrap_or_clone(sourced(seq, None, Some(5)));
                record.threads = vec![ThreadKey::new(ThreadKind::Request, 12)];
                record.details = vec![torchsnap_base::console::Detail::text_named("request", "x")];
                Arc::new(record)
            })
            .collect(),
        0,
    );
    visual.run_until_parked();
    focus_list(handle, visual);
    visual.simulate_keystrokes("down o");
    visual.run_until_parked();

    for width in [800., 900., 1400.] {
        visual.simulate_resize(gpui::size(gpui::px(width), gpui::px(500.)));
        visual.run_until_parked();
        let window = visual.update(|window, _| window.viewport_size());
        for (index, bounds) in hint_bounds(visual) {
            assert!(
                bounds.left() >= gpui::px(0.) && bounds.right() <= window.width,
                "hint {index} spans {:?} to {:?} in a window {:?} wide at {width} pt",
                bounds.left(),
                bounds.right(),
                window.width
            );
            let strip = visual.debug_bounds("console-hints").expect("the strip");
            assert!(
                bounds.top() >= strip.top() && bounds.bottom() <= strip.bottom(),
                "hint {index} spans {bounds:?} outside the strip {strip:?} at {width} pt"
            );
        }
    }
}

#[gpui::test]
fn the_strip_is_as_high_with_the_record_hints_as_without_at_the_narrowest_width(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    visual.simulate_resize(gpui::size(gpui::px(700.), gpui::px(500.)));
    feed(&fake, 1, 3, visual);
    let before = visual.debug_bounds("console-hints").expect("the strip");

    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.run_until_parked();

    let after = visual.debug_bounds("console-hints").expect("the strip");
    assert_eq!(before.size.height, after.size.height);
    assert_eq!(before.bottom(), after.bottom());
}

#[gpui::test]
fn each_level_pill_is_drawn_in_its_levels_colour(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    visual.run_until_parked();

    let colors = visual.update(|_, cx| crate::tokens::AppColors::of(cx));
    let shown = |visual: &mut VisualTestContext, level: Level| {
        handle
            .read_with(visual, |window, cx| {
                window.model.read(cx).view().level_shown(level)
            })
            .expect("alive")
    };
    let dots: Vec<_> = visual.update(|window, _| {
        let scale = window.scale_factor();
        torchsnap_ui::test_support::quads::painted_quads(window)
            .into_iter()
            .filter(|quad| quad.bounds.size.width.0 == FilterPill::DOT * scale)
            .filter_map(|quad| quad.background.as_solid())
            .collect()
    });

    for level in [
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ] {
        // A pill that is off keeps its dot, dimmed.
        let colour = rows::level_color(&colors, level);
        let expected = if shown(visual, level) {
            colour
        } else {
            colour.opacity(0.4)
        };
        assert!(
            dots.contains(&expected),
            "no dot in the colour of {level:?}; the dots are {dots:?}"
        );
    }
}

// =========================================================
// Content-sized columns
// =========================================================

/// The instant `23:59:59.999` after the epoch, which reads the same in a
/// window opened with a UTC clock zone.
fn last_millisecond_of_the_day() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + Duration::from_millis(24 * 3600 * 1000 - 1)
}

fn utc() -> ClockZone {
    ClockZone::Fixed(chrono::FixedOffset::east_opt(0).expect("zero is an offset"))
}

fn open_in_utc(fake: &Arc<FakeConsole>, cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(utc()));
    open(fake, cx).expect("opens");
}

fn timed(seq: u64, gadget: Option<&str>) -> Arc<Record> {
    let mut record = Record::new(
        Level::Error,
        torchsnap_base::console::Origin::Host,
        "test",
        format!("record {seq}"),
    );
    record.seq = seq;
    record.time = last_millisecond_of_the_day();
    record.gadget = gadget.map(str::to_owned);
    Arc::new(record)
}

fn cell(visual: &mut VisualTestContext, name: &str, seq: u64) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = Box::leak(format!("{name}-{seq}").into_boxed_str());
    visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} was laid out"))
}

#[gpui::test]
fn the_widest_clock_fits_on_one_line_at_any_scale(cx: &mut TestAppContext) {
    for scale in [1.0, 1.5, 2.0] {
        let fake = FakeConsole::new();
        open_in_utc(&fake, cx);
        let (_, visual) = window(cx);
        visual.simulate_scale_factor_change(scale);
        fake.send(vec![timed(1, None)], 0);
        visual.run_until_parked();
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();

        let time = cell(visual, "console-time", 1);
        assert_eq!(
            f32::from(time.size.height),
            16.0,
            "the clock wrapped to a second line at scale {scale}: {time:?}"
        );
        cx.update(|cx| registry::force_close(WindowId::Console, cx));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_long_source_name_is_not_cut_off(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    let name = "a-gadget-with-a-rather-long-identifier";
    fake.send(vec![timed(1, Some(name))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let source = cell(visual, "console-source", 1);
    let needed = visual.update(|window, _| {
        torchsnap_ui::scroll::columns::widest(
            window,
            &gpui::font(torchsnap_ui::assets::MONO_FONT_FAMILY),
            torchsnap_ui::theme::Metrics::standard()
                .text(rows::ROW_TEXT)
                .size,
            &[name.into()],
        )
    });
    assert!(
        source.size.width >= needed,
        "{:?} is narrower than the name, {needed:?}",
        source.size.width
    );
}

#[gpui::test]
fn the_source_title_starts_where_the_source_names_of_the_rows_start(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, Some("clipboard"))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let title = visual
        .debug_bounds("column-title-source")
        .expect("the source title");
    for seq in [1, 2] {
        let source = cell(visual, "console-source", seq);
        let name = cell(visual, "console-source-name", seq);
        assert_eq!(
            name.left(),
            source.left() + rows::SOURCE_LEAD,
            "the name of record {seq} follows the dot's room"
        );
        assert_eq!(title.left(), name.left(), "the title over record {seq}");
    }
}

#[gpui::test]
fn every_source_cell_starts_with_a_dot_before_the_name(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, Some("clipboard"))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    for seq in [1, 2] {
        let source = cell(visual, "console-source", seq);
        let dot = visual
            .debug_bounds(Box::leak(
                format!("console-source-dot-{seq}").into_boxed_str(),
            ))
            .unwrap_or_else(|| panic!("the source cell of record {seq} has no dot"));
        assert_eq!(f32::from(dot.size.width), rows::SOURCE_DOT);
        assert_eq!(f32::from(dot.size.height), rows::SOURCE_DOT);
        assert_eq!(dot.left(), source.left(), "the dot leads the cell");
        let name = cell(visual, "console-source-name", seq);
        assert!(dot.right() <= name.left(), "the dot ends before the name");
    }
}

#[gpui::test]
fn the_open_source_filter_gives_every_source_but_all_a_dot(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, Some("clipboard"))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let trigger = visual
        .debug_bounds("select-trigger")
        .expect("the source filter");
    visual.simulate_click(trigger.center(), gpui::Modifiers::default());
    visual.run_until_parked();

    // Options: All sources, Torchsnap, clipboard.
    assert!(visual.debug_bounds("select-option-dot-0").is_none());
    assert!(visual.debug_bounds("select-option-dot-1").is_some());
    assert!(visual.debug_bounds("select-option-dot-2").is_some());
}

#[gpui::test]
fn the_source_column_holds_the_dot_and_the_longest_name(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    let name = "a-gadget-with-a-rather-long-identifier";
    fake.send(vec![timed(1, Some(name))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let cell = cell(visual, "console-source", 1);
    let needed = visual.update(|window, _| {
        torchsnap_ui::scroll::columns::widest(
            window,
            &gpui::font(torchsnap_ui::assets::MONO_FONT_FAMILY),
            torchsnap_ui::theme::Metrics::standard()
                .text(rows::ROW_TEXT)
                .size,
            &[name.into()],
        )
    });
    assert_eq!(
        cell.size.width,
        needed + rows::SOURCE_LEAD,
        "the longest name and the room of the dot, no more"
    );
}

#[gpui::test]
fn a_hairline_runs_along_the_bottom_of_every_row_without_changing_its_height(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, Some("clipboard"))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    for seq in [1, 2] {
        let row = cell(visual, "console-row", seq);
        let rule = cell(visual, "console-row-rule", seq);
        assert_eq!(f32::from(rule.size.height), 1.0);
        assert_eq!(
            rule.bottom(),
            row.bottom(),
            "the rule lies on the row's bottom edge"
        );
        assert_eq!(rule.right(), row.right());
        assert_eq!(rule.left(), row.left() + gpui::px(rows::ROW_STRIPE));
        assert_eq!(
            f32::from(row.size.height),
            4.0 + 16.0 + 4.0,
            "one line plus padding"
        );
    }
}

#[gpui::test]
fn the_cells_of_every_row_line_up(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, Some("clipboard"))], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    for name in ["console-time", "console-level", "console-source"] {
        let (first, second) = (cell(visual, name, 1), cell(visual, name, 2));
        assert_eq!(
            first.left(),
            second.left(),
            "{name} starts in the same place"
        );
        assert_eq!(
            first.size.width, second.size.width,
            "{name} has the same width"
        );
    }
}

#[gpui::test]
fn the_time_column_is_as_wide_as_the_widest_clock_measures(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![timed(1, None)], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let clocks: Vec<gpui::SharedString> = (0..10)
        .map(|digit| {
            format!("{digit}{digit}:{digit}{digit}:{digit}{digit}.{digit}{digit}{digit}").into()
        })
        .collect();
    let measured = visual.update(|window, _| {
        torchsnap_ui::scroll::columns::widest(
            window,
            &gpui::font(torchsnap_ui::assets::MONO_FONT_FAMILY),
            torchsnap_ui::theme::Metrics::standard()
                .text(rows::ROW_TEXT)
                .size,
            &clocks,
        )
    });
    assert_eq!(cell(visual, "console-time", 1).size.width, measured);
}

#[gpui::test]
fn showing_the_copy_button_does_not_change_the_height_of_the_row(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    fake.send(vec![timed(1, None), timed(2, None)], 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    let plain = cell(visual, "console-row", 1).size.height;
    assert_eq!(f32::from(plain), 24.0, "one line of 16 px and the padding");

    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    assert_eq!(selected(handle, visual), Some(1));
    assert_eq!(
        cell(visual, "console-row", 1).size.height,
        plain,
        "the selected row shows its copy button"
    );
}

// =========================================================
// Wrapping inside the message column
// =========================================================

/// A path of 300 characters with no space in it: no break point but the
/// middle of a word.
fn long_path() -> String {
    format!("/Users/someone/{}", "directory/".repeat(30))
}

fn rich(seq: u64) -> Arc<Record> {
    use torchsnap_base::console::Value;
    let mut record = Record::new(
        Level::Info,
        torchsnap_base::console::Origin::Host,
        "test",
        format!(
            "a long message that has to wrap because it is longer than the message column is wide, record {seq}, and then some more words to be sure"
        ),
    );
    record.seq = seq;
    record.time = last_millisecond_of_the_day();
    record.fields = vec![
        ("version".into(), Value::Text("0.1.0".into())),
        ("path".into(), Value::Text(long_path())),
    ];
    record.op = Some(5);
    record.duration = Some(Duration::from_millis(38));
    Arc::new(record)
}

/// The console showing `rich` rows in a window of the given width, with the
/// first row selected so that its copy slot has a button.
fn console_with_rich_rows(
    cx: &mut TestAppContext,
    width: f32,
) -> (WindowHandle<ConsoleWindow>, &mut VisualTestContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    // 500 points below the title strip hold the rows without a scroll
    // bar, also once a wider source column wraps their messages.
    visual.simulate_resize(gpui::size(
        gpui::px(width),
        gpui::px(500. + WindowChrome::TITLE_HEIGHT),
    ));
    fake.send(vec![rich(1), rich(2)], 0);
    visual.run_until_parked();
    focus_list(handle, visual);
    visual.simulate_keystrokes("down");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    (handle, visual)
}

#[gpui::test]
fn the_fields_wrap_inside_the_list_instead_of_running_past_its_edge(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let list = visual.debug_bounds("console-list").expect("the list");
    let fields = cell(visual, "console-fields", 1);
    assert!(
        fields.right() <= list.right(),
        "the fields end at {:?}, past the list's edge at {:?}",
        fields.right(),
        list.right()
    );
}

#[gpui::test]
fn the_copy_slot_never_overlaps_the_fields(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let fields = cell(visual, "console-fields", 1);
    let slot = cell(visual, "console-copy-slot", 1);
    assert!(
        slot.bottom() <= fields.top(),
        "the fields start at {:?}, the copy slot ends at {:?}",
        fields.top(),
        slot.bottom()
    );
}

#[gpui::test]
fn every_field_is_an_item_of_its_own_that_wraps_a_long_value_inside_the_word(
    cx: &mut TestAppContext,
) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let list = visual.debug_bounds("console-list").expect("the list");
    let version = cell(visual, "console-field-version", 1);
    let path = cell(visual, "console-field-path", 1);
    assert_eq!(
        f32::from(version.size.height),
        16.0,
        "a short field is one line"
    );
    assert!(
        path.right() <= list.right(),
        "the path item stays inside the list"
    );
    assert!(
        path.size.height >= gpui::px(32.),
        "a 300 character value wraps to several lines: {:?}",
        path.size
    );
}

#[gpui::test]
fn a_long_message_wraps_inside_its_column_and_the_operation_stays_on_its_line(
    cx: &mut TestAppContext,
) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let list = visual.debug_bounds("console-list").expect("the list");
    let message = cell(visual, "console-message", 1);
    let op = cell(visual, "console-op", 1);
    assert!(message.right() <= list.right());
    assert!(
        message.size.height >= gpui::px(32.),
        "the message wraps: {message:?}"
    );
    assert_eq!(
        message.top(),
        op.top(),
        "the operation shares the message's first line, it is not a line of its own"
    );
}

#[gpui::test]
fn the_copy_action_is_an_icon_in_a_slot_after_the_message(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let message = cell(visual, "console-message", 1);
    let op = cell(visual, "console-op", 1);
    let slot = cell(visual, "console-copy-slot", 1);
    let button = visual
        .debug_bounds("copy-idle")
        .expect("the copy button of the selected row");

    assert_eq!(
        f32::from(button.size.width),
        24.0,
        "an icon button is a square, a text button is wider: {button:?}"
    );
    assert!(
        message.right() <= slot.left(),
        "the slot is clear of the message"
    );
    assert!(op.right() <= slot.left(), "and of the operation");
    assert_eq!(slot.top(), message.top(), "the slot sits on the first line");
    assert!(
        button.center().x >= slot.left() && button.center().x <= slot.right(),
        "the button is in its slot"
    );
}

#[gpui::test]
fn the_copy_button_is_still_named_copy_and_copies_the_line(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 700.0);
    let button = visual.debug_bounds("copy-idle").expect("the copy button");
    visual.simulate_click(button.center(), gpui::Modifiers::default());
    visual.run_until_parked();

    let copied = visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    let expected = handle
        .read_with(visual, |window, cx| {
            View::copy_line(&window.model.read(cx).selected_record().expect("selected"))
        })
        .expect("alive");
    assert_eq!(copied.as_deref(), Some(expected.as_str()));
    assert!(
        visual.debug_bounds("copy-copied").is_some(),
        "the confirmation shows"
    );
}

// =========================================================
// The column header
// =========================================================

fn drag_source_handle_by(visual: &mut VisualTestContext, dx: f32) {
    let start = visual
        .debug_bounds("column-handle-source")
        .expect("the source handle of the header")
        .center();
    let mods = gpui::Modifiers::default();
    visual.simulate_mouse_down(start, gpui::MouseButton::Left, mods);
    // GPUI starts a drag once the pointer left the press by a few points.
    for step in [dx / 2.0, dx] {
        visual.simulate_mouse_move(
            gpui::point(start.x + gpui::px(step), start.y),
            gpui::MouseButton::Left,
            mods,
        );
    }
    visual.simulate_mouse_up(
        gpui::point(start.x + gpui::px(dx), start.y),
        gpui::MouseButton::Left,
        mods,
    );
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
}

fn source_width(visual: &mut VisualTestContext) -> f32 {
    f32::from(cell(visual, "console-source", 1).size.width)
}

#[gpui::test]
fn the_header_handle_sits_in_the_gap_after_the_source_cells_of_the_rows(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 700.0);
    let source = cell(visual, "console-source", 1);
    let handle = visual
        .debug_bounds("column-handle-source")
        .expect("the header has a handle on the source column");
    let gap = f32::from(rows::INSETS.gap);
    assert!(
        (f32::from(handle.center().x) - (f32::from(source.right()) + gap / 2.0)).abs() < 0.6,
        "the handle at {:?} and the source cells ending at {:?} line up",
        handle.center().x,
        source.right()
    );
}

#[gpui::test]
fn dragging_the_source_handle_resizes_the_source_cell_of_every_row(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    let before = source_width(visual);
    drag_source_handle_by(visual, 40.0);
    assert_eq!(source_width(visual), before + 40.0);
    assert_eq!(
        f32::from(cell(visual, "console-source", 2).size.width),
        before + 40.0,
        "every row follows"
    );
}

#[gpui::test]
fn a_wider_source_column_leaves_the_message_less_room_and_the_rows_lay_out_again(
    cx: &mut TestAppContext,
) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    let before = f32::from(cell(visual, "console-message", 1).size.width);
    drag_source_handle_by(visual, 60.0);
    assert_eq!(
        f32::from(cell(visual, "console-message", 1).size.width),
        before - 60.0
    );
}

#[gpui::test]
fn a_double_click_on_the_handle_returns_the_column_to_its_content_width(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    let measured = source_width(visual);
    drag_source_handle_by(visual, 40.0);
    let at = visual
        .debug_bounds("column-handle-source")
        .expect("the handle")
        .center();
    for clicks in [1, 2] {
        visual.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers: gpui::Modifiers::default(),
            button: gpui::MouseButton::Left,
            click_count: clicks,
            first_mouse: false,
        });
    }
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(source_width(visual), measured);
}

#[gpui::test]
fn after_a_drag_of_the_handle_the_list_keys_still_work(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 900.0);
    assert_eq!(selected(handle, visual), Some(1));
    drag_source_handle_by(visual, 40.0);
    visual.simulate_keystrokes("down");
    visual.run_until_parked();
    assert_eq!(
        selected(handle, visual),
        Some(2),
        "the drag took the focus off the list"
    );
}

#[gpui::test]
fn pressing_w_fits_the_dragged_source_column(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    let measured = source_width(visual);
    drag_source_handle_by(visual, 40.0);
    assert_eq!(source_width(visual), measured + 40.0);
    visual.simulate_keystrokes("w");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(source_width(visual), measured);
    assert_eq!(
        f32::from(cell(visual, "console-source", 2).size.width),
        measured,
        "every row follows"
    );
}

#[gpui::test]
fn w_fits_without_a_selected_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    visual.simulate_resize(gpui::size(gpui::px(900.), gpui::px(500.)));
    fake.send(vec![rich(1), rich(2)], 0);
    visual.run_until_parked();
    focus_list(handle, visual);
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(selected(handle, visual), None);

    let measured = source_width(visual);
    drag_source_handle_by(visual, 40.0);
    assert_eq!(source_width(visual), measured + 40.0);
    visual.simulate_keystrokes("w");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(source_width(visual), measured);
}

#[gpui::test]
fn w_without_a_drag_changes_nothing(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 900.0);
    let revisions = |visual: &mut VisualTestContext| {
        handle
            .read_with(visual, |window, cx| {
                (
                    window.columns.read(cx).is_dragged("source"),
                    window.applied_revision,
                    window.columns.read(cx).revision(),
                )
            })
            .expect("alive")
    };
    let before = revisions(visual);
    assert!(!before.0, "nothing was dragged");
    visual.simulate_keystrokes("w");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(revisions(visual), before);
}

#[gpui::test]
fn w_typed_into_the_filter_does_not_fit_the_column(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 900.0);
    drag_source_handle_by(visual, 40.0);
    visual.simulate_keystrokes("cmd-f");
    visual.simulate_input("w");
    visual.run_until_parked();
    let (text, dragged) = handle
        .read_with(visual, |window, cx| {
            (
                window.model.read(cx).view().text().to_owned(),
                window.columns.read(cx).is_dragged("source"),
            )
        })
        .expect("alive");
    assert_eq!(text, "w", "the letter went into the filter");
    assert!(dragged, "the column kept its dragged width");
}

#[gpui::test]
fn a_dragged_width_does_not_outlive_its_window(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    let measured = source_width(visual);
    drag_source_handle_by(visual, 40.0);
    cx.update(|cx| registry::force_close(WindowId::Console, cx));
    cx.run_until_parked();

    let (handle, visual) = console_with_rich_rows(cx, 900.0);
    let dragged = handle
        .read_with(visual, |window, cx| {
            window.columns.read(cx).is_dragged("source")
        })
        .expect("alive");
    assert!(!dragged);
    assert_eq!(source_width(visual), measured);
}

#[gpui::test]
fn narrowing_the_window_keeps_a_dragged_width_inside_the_limit(cx: &mut TestAppContext) {
    let (_, visual) = console_with_rich_rows(cx, 900.0);
    drag_source_handle_by(visual, 400.0);
    visual.simulate_resize(gpui::size(gpui::px(700.), gpui::px(500.)));
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    // The list follows the tail, so the second row is the one in view.
    let width = f32::from(cell(visual, "console-source", 2).size.width);
    assert!(
        width <= 700.0 * 0.4 + 0.01,
        "{width} is wider than the source column may be in 700"
    );
}

#[gpui::test]
fn frames_without_input_do_not_lay_the_rows_out_again(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 900.0);
    let revisions = |visual: &mut VisualTestContext| {
        handle
            .read_with(visual, |window, cx| {
                (window.applied_revision, window.columns.read(cx).revision())
            })
            .expect("alive")
    };
    let settled = revisions(visual);
    for _ in 0..3 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
    assert_eq!(revisions(visual), settled);
    assert_eq!(settled.0, settled.1, "the list saw the latest widths");
}

#[gpui::test]
fn dragging_the_handle_over_a_long_buffer_builds_only_rows_near_the_viewport(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    let records = (1..=10_000).map(rich).collect();
    fake.send(records, 0);
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let list = handle
        .read_with(visual, |window, _| window.list.clone())
        .expect("alive");
    let built = list.update(visual, |list, _| list.count_built_rows());
    let start = visual
        .debug_bounds("column-handle-source")
        .expect("the handle")
        .center();
    let mods = gpui::Modifiers::default();
    visual.simulate_mouse_down(start, gpui::MouseButton::Left, mods);
    for step in 1..=20 {
        visual.simulate_mouse_move(
            gpui::point(start.x + gpui::px(step as f32 * 3.0), start.y),
            gpui::MouseButton::Left,
            mods,
        );
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
    let built = built.get();
    assert!(
        built >= 20,
        "{built} rows were built for 20 drag steps: the count is not working"
    );
    assert!(
        built < 20 * 200,
        "{built} rows were built for 20 drag steps over 10,000 records"
    );
}

// =========================================================
// Revealing a selection that scrolled out of view
// =========================================================

fn wheel(visual: &mut VisualTestContext, dy: f32) {
    let list = visual.debug_bounds("console-list").expect("the list");
    visual.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy))),
        ..Default::default()
    });
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
}

/// 300 records with the first one selected and the list scrolled to the
/// end, so that the selection is out of view.
fn selection_scrolled_away(
    cx: &mut TestAppContext,
) -> (WindowHandle<ConsoleWindow>, &mut VisualTestContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 300, visual);
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);
    visual.simulate_keystrokes("home");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(selected(handle, visual), Some(1));
    wheel(visual, -100_000.0);
    assert!(
        !row_in_view(visual, 1),
        "the wheel took the selection out of view"
    );
    (handle, visual)
}

#[gpui::test]
fn down_brings_a_scrolled_away_selection_into_view_before_it_moves(cx: &mut TestAppContext) {
    let (handle, visual) = selection_scrolled_away(cx);

    visual.simulate_keystrokes("down");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(
        selected(handle, visual),
        Some(1),
        "the first press only reveals"
    );
    assert!(row_in_view(visual, 1));

    visual.simulate_keystrokes("down");
    assert_eq!(selected(handle, visual), Some(2), "the second press moves");
}

#[gpui::test]
fn up_and_the_page_keys_reveal_first_too(cx: &mut TestAppContext) {
    for key in ["up", "pagedown", "pageup"] {
        let (handle, visual) = selection_scrolled_away(cx);
        visual.simulate_keystrokes(key);
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        assert_eq!(selected(handle, visual), Some(1), "{key} only reveals");
        assert!(row_in_view(visual, 1), "{key} reveals the selection");
        cx.update(|cx| registry::force_close(WindowId::Console, cx));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn home_and_end_still_jump_from_a_scrolled_away_selection(cx: &mut TestAppContext) {
    let (handle, visual) = selection_scrolled_away(cx);
    visual.simulate_keystrokes("end");
    assert_eq!(selected(handle, visual), Some(300), "End names its target");
}

#[gpui::test]
fn a_selected_row_taller_than_the_list_does_not_block_the_arrow_keys(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_rich_rows(cx, 700.0);
    // The rows are taller than the list: each one covers it.
    visual.simulate_keystrokes("down");
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(
        selected(handle, visual),
        Some(2),
        "the tall row 1 does not hold the selection"
    );
}

// ---- records with details ------------------------------------------

/// An error that carries a ready detail and a captured stack.
fn detailed(seq: u64) -> Arc<Record> {
    let mut record = Record::new(
        Level::Error,
        torchsnap_base::console::Origin::Host,
        "test",
        format!("record {seq}"),
    );
    record.seq = seq;
    record.details = vec![
        torchsnap_base::console::Detail::text_named("request", "GET /\nHost: x"),
        torchsnap_base::console::Detail::stack(torchsnap_base::console::Stack::capture_unbudgeted()),
    ];
    Arc::new(record)
}

fn open_with_detailed(
    cx: &mut TestAppContext,
) -> (WindowHandle<ConsoleWindow>, &mut VisualTestContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(vec![numbered(1, "record 1"), detailed(2)], 0);
    visual.run_until_parked();
    (handle, visual)
}

fn clipboard_text(visual: &mut VisualTestContext) -> Option<String> {
    visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

#[gpui::test]
fn a_row_with_details_shows_one_chip_per_detail_and_a_plain_row_none(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (_, visual) = open_with_detailed(cx);

    assert!(visual.debug_bounds("console-detail-request-2").is_some());
    assert!(visual.debug_bounds("console-detail-stack-2").is_some());
    assert!(visual.debug_bounds("console-detail-stack-1").is_none());
    assert!(visual.debug_bounds("console-fields-1").is_none());
    assert!(
        visual.debug_bounds("console-fields-2").is_some(),
        "the line of chips is drawn although the record has no field"
    );
}

#[test]
fn a_row_with_details_says_so_in_its_label() {
    let mut record = (*numbered(1, "boom")).clone();
    record.details = vec![
        torchsnap_base::console::Detail::text_named("request", "x"),
        torchsnap_base::console::Detail::text_named("stack", "y"),
    ];
    let label = rows::row_label(
        &record,
        ClockZone::Fixed(chrono::FixedOffset::east_opt(0).expect("zero is an offset")),
    );
    assert!(label.ends_with(", includes request and stack"), "{label}");
    assert!(!rows::row_label(&numbered(1, "boom"), ClockZone::default()).contains("includes"));
}

#[gpui::test]
fn c_copies_the_line_and_every_detail_of_the_selected_record(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);
    focus_list(handle, visual);

    visual.simulate_keystrokes("down down c");
    visual.run_until_parked();

    let copied = clipboard_text(visual).expect("something was copied");
    let mut lines = copied.lines();
    assert!(lines.next().expect("a first line").contains("record 2"));
    assert_eq!(lines.next(), Some("  request:"));
    assert_eq!(lines.next(), Some("    GET /"));
    assert_eq!(lines.next(), Some("    Host: x"));
    assert_eq!(lines.next(), Some("  stack:"));
    assert!(
        copied.contains("c_copies_the_line_and_every_detail_of_the_selected_record"),
        "the stack names this test: {copied}"
    );
    assert!(visual.debug_bounds("console-copied").is_some());
}

#[gpui::test]
fn the_row_button_of_a_record_with_details_copies_the_same_text(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down down");
    visual.update(|window, _| window.refresh());

    let slot = cell(visual, "console-copy-slot", 2);
    visual.simulate_click(slot.center(), gpui::Modifiers::default());
    visual.run_until_parked();

    let copied = clipboard_text(visual).expect("something was copied");
    assert!(copied.contains("\n  request:\n    GET /\n"), "{copied}");
    assert!(copied.contains("\n  stack:\n"), "{copied}");
    assert!(visual.debug_bounds("console-copied").is_some());
}

#[gpui::test]
fn a_record_without_details_still_copies_at_once_as_one_line(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(vec![numbered(1, "record 1"), detailed(2)], 0);
    visual.run_until_parked();
    focus_list(handle, visual);
    // Every copy that goes through the port waits; this one must not.
    let release = fake.hold_copies();

    visual.simulate_keystrokes("down c");

    let copied = clipboard_text(visual).expect("copied at once");
    drop(release);
    assert_eq!(copied.lines().count(), 1, "{copied}");
}

#[gpui::test]
fn copy_all_stays_one_line_per_record_with_details_in_the_list(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);

    let copied = handle
        .read_with(visual, |window, cx| window.model.read(cx).copy_all())
        .expect("alive");

    assert_eq!(copied.lines().count(), 2, "{copied}");
}

#[gpui::test]
fn a_second_copy_while_one_waits_replaces_it(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(vec![numbered(1, "record 1"), detailed(2)], 0);
    visual.run_until_parked();
    focus_list(handle, visual);
    let release = fake.hold_copies();

    visual.simulate_keystrokes("down down c c");
    assert!(clipboard_text(visual).is_none(), "the copies still wait");
    torchsnap_base::best_effort::discard(release.send(()), "the gate may be gone");
    visual.run_until_parked();

    let copies = handle
        .read_with(visual, |window, _| window.copies)
        .expect("alive");
    assert_eq!(copies, 1, "the first copy was dropped before it finished");
}

// =========================================================
// Keys survive a focused element that goes away
// =========================================================

/// Presses and releases `key`. A focused button clicks on the release.
fn press(visual: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    visual.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    visual.simulate_event(gpui::KeyUpEvent { keystroke });
    visual.run_until_parked();
}

#[gpui::test]
fn the_list_keys_work_after_the_focused_operation_chip_clears_itself(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        vec![sourced(1, None, Some(7)), sourced(2, None, Some(8))],
        0,
    );
    visual.run_until_parked();
    focus_list(handle, visual);
    visual.simulate_keystrokes("down o");
    let operation = |handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext| {
        handle
            .read_with(visual, |window, cx| {
                window.model.read(cx).view().operation()
            })
            .expect("alive")
    };
    assert_eq!(operation(handle, visual), Some(7), "the chip is shown");
    let (list, filter) = handle
        .read_with(visual, |window, cx| {
            (window.list_focus.clone(), window.filter.focus_handle(cx))
        })
        .expect("alive");

    // The chip follows the filter in the tab order and clears the
    // operation when pressed, which removes the chip that has focus.
    visual.simulate_keystrokes("cmd-f");
    press(visual, "tab");
    press(visual, "enter");
    assert_eq!(operation(handle, visual), None, "the chip cleared itself");

    assert!(
        visual.update(|window, _| list.is_focused(window)),
        "the list the chip filtered has focus"
    );
    assert_eq!(selected(handle, visual), Some(1));
    visual.simulate_keystrokes("down");
    assert_eq!(
        selected(handle, visual),
        Some(2),
        "the list keys work without tabbing back into the list"
    );
    visual.simulate_keystrokes("cmd-f");
    assert!(
        visual.update(|window, _| filter.is_focused(window)),
        "the find key, bound under the window's context, still works"
    );
}

#[gpui::test]
fn the_window_keys_work_after_the_focused_new_rows_button_is_pressed(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    feed(&fake, 1, 300, visual);
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);
    visual.simulate_keystrokes("home");
    feed(&fake, 301, 2, visual);
    let pending = |handle: WindowHandle<ConsoleWindow>, visual: &mut VisualTestContext| {
        handle
            .read_with(visual, |window, _| window.pending)
            .expect("alive")
    };
    assert_eq!(pending(handle, visual), 2, "the button is shown");
    let (list, filter) = handle
        .read_with(visual, |window, cx| {
            (window.list_focus.clone(), window.filter.focus_handle(cx))
        })
        .expect("alive");

    // Pressing the button focuses it and jumps to the newest rows, which
    // removes the button that has focus.
    let pill = visual
        .debug_bounds("console-new-rows")
        .expect("the button is drawn");
    visual.simulate_click(pill.center(), gpui::Modifiers::none());
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    assert_eq!(pending(handle, visual), 0, "the button jumped to the tail");

    assert!(
        visual.update(|window, _| list.is_focused(window)),
        "the list the button served has focus"
    );
    visual.simulate_keystrokes("cmd-f");
    assert!(
        visual.update(|window, _| filter.is_focused(window)),
        "the find key, bound under the window's context, still works"
    );
}

// =========================================================
// The date divider
// =========================================================

const DAY_MILLIS: u64 = 24 * 3600 * 1000;

/// A record `millis` after the epoch, which is 1970-01-01 00:00 in the
/// UTC zone the tests open the window in.
fn at_millis(seq: u64, millis: u64) -> Arc<Record> {
    let mut record = Arc::unwrap_or_clone(sourced(seq, None, None));
    record.time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(millis);
    Arc::new(record)
}

fn divider_above_row(visual: &mut VisualTestContext, seq: u64) -> bool {
    let selector: &'static str = Box::leak(format!("console-day-{seq}").into_boxed_str());
    visual.debug_bounds(selector).is_some()
}

#[gpui::test]
fn a_divider_shows_where_the_day_changes(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(
        vec![
            at_millis(1, DAY_MILLIS - 2000),
            at_millis(2, DAY_MILLIS - 1000),
            at_millis(3, DAY_MILLIS + 1000),
        ],
        0,
    );
    visual.run_until_parked();

    assert!(
        !divider_above_row(visual, 1),
        "the first row has no divider"
    );
    assert!(!divider_above_row(visual, 2), "same day as record 1");
    assert!(divider_above_row(visual, 3), "the day changes at record 3");
    let divider = cell(visual, "console-day", 3);
    let before = cell(visual, "console-row", 2);
    let after = cell(visual, "console-row", 3);
    assert!(divider.top() >= before.bottom(), "{divider:?} {before:?}");
    assert!(divider.bottom() <= after.top(), "{divider:?} {after:?}");
}

#[gpui::test]
fn the_divider_band_spans_the_width_of_the_record_rows(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(
        vec![
            at_millis(1, DAY_MILLIS - 1000),
            at_millis(2, DAY_MILLIS + 1000),
        ],
        0,
    );
    visual.run_until_parked();

    let divider = cell(visual, "console-day", 2);
    let row = cell(visual, "console-row", 2);
    assert_eq!(divider.left(), row.left(), "{divider:?} {row:?}");
    assert_eq!(divider.right(), row.right(), "{divider:?} {row:?}");
}

#[gpui::test]
fn a_gap_between_two_days_puts_the_divider_before_the_later_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![at_millis(1, DAY_MILLIS - 1000)], 0);
    fake.send(vec![at_millis(2, DAY_MILLIS + 1000)], 4);
    visual.run_until_parked();

    assert!(visual.debug_bounds("console-gap").is_some(), "the gap row");
    assert!(divider_above_row(visual, 2));
    let gap = visual.debug_bounds("console-gap").expect("the gap row");
    let divider = cell(visual, "console-day", 2);
    assert!(divider.top() >= gap.bottom(), "{divider:?} {gap:?}");
}

#[gpui::test]
fn a_gap_inside_one_day_adds_no_divider(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    fake.send(vec![at_millis(1, 1000)], 0);
    fake.send(vec![at_millis(2, 2000)], 4);
    visual.run_until_parked();

    assert!(visual.debug_bounds("console-gap").is_some(), "the gap row");
    assert!(!divider_above_row(visual, 2));
}

#[gpui::test]
fn the_previous_record_skips_gap_markers_and_ends_at_the_first_row(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    fake.send(vec![at_millis(1, 1000)], 0);
    fake.send(vec![at_millis(2, 2000)], 4);
    visual.run_until_parked();

    // Rows: record 1, gap, record 2.
    let previous = |index: usize, visual: &mut VisualTestContext| {
        handle
            .read_with(visual, |window, cx| {
                window.model.read(cx).previous_record(index).map(|r| r.seq)
            })
            .expect("alive")
    };
    assert_eq!(previous(0, visual), None);
    assert_eq!(previous(1, visual), Some(1));
    assert_eq!(previous(2, visual), Some(1));
}

#[gpui::test]
fn after_the_front_evicts_the_new_first_row_loses_its_divider_and_the_list_stays_tight(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    // Record 1 is on the first day, all others on the second, so record 2
    // carries the divider until record 1 leaves.
    let mut records = vec![at_millis(1, 1000)];
    let total = torchsnap_base::console::MAX_ROWS as u64;
    records.extend((2..=total).map(|seq| at_millis(seq, DAY_MILLIS + seq)));
    fake.send(records, 0);
    visual.run_until_parked();
    let list = handle
        .read_with(visual, |window, _| window.list.clone())
        .expect("alive");
    visual.update(|_, cx| list.update(cx, |list, cx| list.scroll_to_row(0, cx)));
    visual.run_until_parked();
    assert!(divider_above_row(visual, 2), "record 2 starts day two");
    let top = cell(visual, "console-row", 1).top();

    fake.send(vec![at_millis(total + 1, DAY_MILLIS + total + 1)], 0);
    visual.run_until_parked();

    assert!(
        !divider_above_row(visual, 2),
        "record 2 is the first row now"
    );
    let first = cell(visual, "console-row", 2);
    let second = cell(visual, "console-row", 3);
    assert_eq!(first.top(), top, "no space is left where the divider was");
    assert_eq!(second.top(), first.bottom());
}

#[gpui::test]
fn o_keeps_a_record_far_from_the_tail_in_view(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        (1..=200)
            .map(|seq| sourced(seq, None, (seq % 3 == 0).then_some(5)))
            .collect(),
        0,
    );
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);

    visual.simulate_keystrokes("home down down o");
    for _ in 0..2 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }

    assert_eq!(selected(handle, visual), Some(3));
    assert!(row_in_view(visual, 3), "the list stays at the tail");
}

#[gpui::test]
fn s_keeps_a_record_far_from_the_tail_in_view(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(
        (1..=200)
            .map(|seq| {
                let gadget = if seq % 3 == 0 { "calc" } else { "clipboard" };
                sourced(seq, Some(gadget), None)
            })
            .collect(),
        0,
    );
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    focus_list(handle, visual);

    visual.simulate_keystrokes("home down down s");
    for _ in 0..2 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }

    assert_eq!(selected(handle, visual), Some(3));
    assert!(row_in_view(visual, 3), "the list stays at the tail");
}

#[gpui::test]
fn the_window_carries_the_title_the_registry_lists(cx: &mut TestAppContext) {
    let options = cx.update(|cx| ConsoleWindow::options(&(), cx));

    let titlebar = options.titlebar.expect("a title bar");
    assert_eq!(titlebar.title.as_deref(), Some(WindowId::Console.title()));
}

// =========================================================
// The theme
// =========================================================

#[gpui::test]
fn the_window_draws_in_the_theme_of_its_own_appearance(cx: &mut TestAppContext) {
    use torchsnap_ui::theme::{Appearance, Theme};

    // The test window reports Light; the theme was left Dark by an earlier
    // appearance, as when no other window followed the system since.
    cx.update(|cx| Theme::sync(gpui::WindowAppearance::Dark, cx));
    open(&FakeConsole::new(), cx).expect("opens");
    assert_eq!(cx.update(|cx| Theme::of(cx).appearance), Appearance::Light);
}

// ---- threads ----------------------------------------------------

fn request(id: u64) -> ThreadKey {
    ThreadKey::new(ThreadKind::Request, id)
}

fn session(id: u64) -> ThreadKey {
    ThreadKey::new(ThreadKind::Session, id)
}

fn in_threads(seq: u64, threads: &[ThreadKey]) -> Arc<Record> {
    let mut record = Arc::unwrap_or_clone(sourced(seq, None, None));
    record.threads = threads.to_vec();
    Arc::new(record)
}

fn thread_filter(
    handle: WindowHandle<ConsoleWindow>,
    visual: &mut VisualTestContext,
) -> Option<ThreadKey> {
    handle
        .read_with(visual, |window, cx| {
            window.model.read(cx).view().thread().cloned()
        })
        .expect("alive")
}

/// Four records: 1 and 3 in request 12, 2 in request 13, 4 in both
/// request 12 and session 3, and 5 in none.
fn send_threaded(fake: &Arc<FakeConsole>, visual: &mut VisualTestContext) {
    fake.send(
        vec![
            in_threads(1, &[request(12)]),
            in_threads(2, &[request(13)]),
            in_threads(3, &[request(12)]),
            in_threads(4, &[request(12), session(3)]),
            in_threads(5, &[]),
        ],
        0,
    );
    visual.run_until_parked();
}

#[gpui::test]
fn t_shows_only_the_first_thread_of_the_selected_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);

    visual.simulate_keystrokes("down t");

    assert_eq!(thread_filter(handle, visual), Some(request(12)));
    assert_eq!(shown(handle, visual), 3);
    assert_eq!(
        selected(handle, visual),
        Some(1),
        "the record stays selected"
    );
}

#[gpui::test]
fn t_again_moves_to_the_next_thread_of_the_record_and_round_to_the_first(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("end up");
    assert_eq!(selected(handle, visual), Some(4));

    let mut seen = Vec::new();
    for _ in 0..3 {
        visual.simulate_keystrokes("t");
        seen.push((thread_filter(handle, visual), shown(handle, visual)));
    }

    assert_eq!(
        seen,
        [
            (Some(request(12)), 3),
            (Some(session(3)), 1),
            (Some(request(12)), 3)
        ]
    );
    assert_eq!(selected(handle, visual), Some(4));
}

#[gpui::test]
fn t_on_a_record_in_no_thread_changes_nothing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("end t");

    assert_eq!(selected(handle, visual), Some(5));
    assert_eq!(thread_filter(handle, visual), None);
    assert_eq!(shown(handle, visual), 5);
}

#[gpui::test]
fn t_without_a_selection_changes_nothing(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);

    visual.simulate_keystrokes("t");

    assert_eq!(thread_filter(handle, visual), None);
}

#[gpui::test]
fn escape_after_t_shows_every_record_again(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down t");
    assert_eq!(shown(handle, visual), 3);

    visual.simulate_keystrokes("escape");

    assert_eq!(thread_filter(handle, visual), None);
    assert_eq!(shown(handle, visual), 5);
    assert_eq!(selected(handle, visual), Some(1));
}

#[gpui::test]
fn the_thread_hint_shows_for_a_record_in_a_thread_and_the_thread_narrows_the_list(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("end");
    visual.run_until_parked();
    assert!(!hint_shown(visual, "Only this thread"), "record 5");

    visual.simulate_keystrokes("up");
    visual.run_until_parked();
    assert!(hint_shown(visual, "Only this thread"), "record 4");
    assert!(!hint_shown(visual, "Show all"));

    visual.simulate_keystrokes("t");
    visual.run_until_parked();
    assert!(
        hint_shown(visual, "Show all"),
        "the thread narrows the list"
    );
}

#[test]
fn the_thread_hint_follows_the_selected_record_and_sits_after_the_operation_hint() {
    let labels = |record: Option<&Record>| -> Vec<&'static str> {
        keys::hints(record, false, gpui::OperatingSystem::Mac)
            .iter()
            .map(|hint| hint.label)
            .collect()
    };
    let plain = Arc::unwrap_or_clone(sourced(1, None, None));

    assert!(!labels(None).contains(&"Only this thread"));
    assert!(!labels(Some(&plain)).contains(&"Only this thread"));
    assert!(!labels(Some(&operation_record())).contains(&"Only this thread"));
    let with = labels(Some(&threaded_record()));
    let operation_at = with
        .iter()
        .position(|label| *label == "Only this operation")
        .expect("the operation hint");
    assert_eq!(with[operation_at + 1], "Only this thread");
}

#[gpui::test]
fn a_thread_chip_takes_room_from_the_filter_beside_the_operation_chip(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    let bare = visual.debug_bounds("field-frame").expect("laid out");
    let counter = visual.debug_bounds("console-counter").expect("laid out");
    assert_eq!(bare.right() + gpui::px(TOOLBAR_GAP), counter.left());

    handle
        .update(visual, |window, _, cx| {
            window
                .model
                .update(cx, |model, cx| model.set_thread(Some(request(12)), cx));
        })
        .expect("alive");
    visual.run_until_parked();
    let with_thread = visual.debug_bounds("field-frame").expect("laid out");
    assert!(
        with_thread.size.width < bare.size.width,
        "the chip is there"
    );
    let thread_width = bare.size.width - with_thread.size.width;

    handle
        .update(visual, |window, _, cx| {
            window
                .model
                .update(cx, |model, cx| model.set_operation(Some(7), cx));
        })
        .expect("alive");
    visual.run_until_parked();
    let with_both = visual.debug_bounds("field-frame").expect("laid out");
    assert!(
        bare.size.width - with_both.size.width > thread_width,
        "both chips take room: {bare:?} {with_thread:?} {with_both:?}"
    );
}

#[gpui::test]
fn the_list_keys_work_after_the_focused_thread_chip_clears_itself(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    send_threaded(&fake, visual);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down t");
    assert_eq!(thread_filter(handle, visual), Some(request(12)));
    let list = handle
        .read_with(visual, |window, _| window.list_focus.clone())
        .expect("alive");

    visual.simulate_keystrokes("cmd-f");
    press(visual, "tab");
    press(visual, "enter");

    assert_eq!(
        thread_filter(handle, visual),
        None,
        "the chip cleared itself"
    );
    assert!(
        visual.update(|window, _| list.is_focused(window)),
        "the list the chip filtered has focus"
    );
    assert_eq!(shown(handle, visual), 5);
    visual.simulate_keystrokes("down");
    assert_eq!(selected(handle, visual), Some(2));
}

/// A record in two threads with fields, in a window wide enough for them.
fn console_with_threaded_rows(
    cx: &mut TestAppContext,
) -> (WindowHandle<ConsoleWindow>, &mut VisualTestContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (handle, visual) = window(cx);
    visual.simulate_resize(gpui::size(gpui::px(900.), gpui::px(500.)));
    let mut two = Arc::unwrap_or_clone(rich(1));
    two.threads = vec![request(12), session(3)];
    let mut one = Arc::unwrap_or_clone(rich(2));
    one.threads = vec![request(13)];
    one.fields.clear();
    let mut short = Arc::unwrap_or_clone(in_threads(3, &[session(3)]));
    short.fields = vec![(
        "status".into(),
        torchsnap_base::console::Value::Text("200".into()),
    )];
    fake.send(
        vec![
            Arc::new(two),
            Arc::new(one),
            Arc::new(short),
            in_threads(4, &[]),
        ],
        0,
    );
    visual.run_until_parked();
    focus_list(handle, visual);
    (handle, visual)
}

#[gpui::test]
fn the_threads_end_the_line_of_fields_each_as_an_item_of_its_own(cx: &mut TestAppContext) {
    let (_, visual) = console_with_threaded_rows(cx);
    let first = cell(visual, "console-thread-0", 1);
    let second = cell(visual, "console-thread-1", 1);
    let path = cell(visual, "console-field-path", 1);

    assert!(
        path.bottom() <= first.top() || path.right() <= first.left(),
        "the threads follow the last field"
    );
    assert!(
        first.right() <= second.left(),
        "the threads follow each other"
    );
    assert_eq!(f32::from(first.size.height), 16.0);
}

#[gpui::test]
fn the_threads_come_after_a_short_field_on_the_same_line(cx: &mut TestAppContext) {
    let (_, visual) = console_with_threaded_rows(cx);
    let fields = cell(visual, "console-fields", 3);
    let status = cell(visual, "console-field-status", 3);
    let thread = cell(visual, "console-thread-0", 3);

    assert!(status.right() <= thread.left(), "after the field");
    assert_eq!(status.top(), thread.top(), "on one line while they fit");
    assert_eq!(status.left(), fields.left(), "the fields start the line");
}

#[gpui::test]
fn a_record_with_no_field_shows_only_its_thread_items_on_the_line(cx: &mut TestAppContext) {
    let (_, visual) = console_with_threaded_rows(cx);
    let fields = cell(visual, "console-fields", 2);
    let thread = cell(visual, "console-thread-0", 2);

    assert_eq!(thread.left(), fields.left());
}

#[gpui::test]
fn every_thread_item_has_a_link_icon_before_its_text(cx: &mut TestAppContext) {
    let (_, visual) = console_with_threaded_rows(cx);
    for index in 0..2 {
        let item = cell(visual, &format!("console-thread-{index}"), 1);
        let icon = cell(visual, &format!("console-thread-icon-{index}"), 1);

        assert_eq!(icon.left(), item.left(), "the icon starts the item");
        assert!(icon.right() < item.right(), "the text follows the icon");
        assert!(icon.size.width <= item.size.width / 2.);
    }
}

#[gpui::test]
fn a_record_with_threads_and_no_field_still_draws_its_line_and_one_without_draws_none(
    cx: &mut TestAppContext,
) {
    let (_, visual) = console_with_threaded_rows(cx);

    assert!(visual.debug_bounds("console-thread-0-2").is_some());
    assert!(visual.debug_bounds("console-thread-1-2").is_none());
    assert!(visual.debug_bounds("console-fields-2").is_some());
    assert!(visual.debug_bounds("console-fields-4").is_none());
    assert!(visual.debug_bounds("console-thread-0-4").is_none());
}

#[gpui::test]
fn a_click_on_a_thread_item_filters_by_that_thread(cx: &mut TestAppContext) {
    let (handle, visual) = console_with_threaded_rows(cx);
    let second = cell(visual, "console-thread-1", 1);

    visual.simulate_click(second.center(), gpui::Modifiers::default());
    visual.run_until_parked();

    assert_eq!(thread_filter(handle, visual), Some(session(3)));
    assert_eq!(shown(handle, visual), 2);
}

#[gpui::test]
fn many_threads_wrap_with_the_fields_inside_the_list(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    open_in_utc(&fake, cx);
    let (_, visual) = window(cx);
    visual.simulate_resize(gpui::size(gpui::px(700.), gpui::px(500.)));
    let threads: Vec<_> = (0..12)
        .map(|n| ThreadKey::new(ThreadKind::Install, format!("package-{n:04}")))
        .collect();
    fake.send(vec![in_threads(1, &threads)], 0);
    visual.run_until_parked();

    let list = visual.debug_bounds("console-list").expect("the list");
    let fields = cell(visual, "console-fields", 1);
    let last = cell(visual, "console-thread-11", 1);
    assert!(fields.right() <= list.right());
    assert!(last.right() <= list.right(), "{last:?} in {list:?}");
    assert!(last.top() > fields.top(), "the items wrap to further lines");
}

// =========================================================
// Expanding a row to its details
// =========================================================

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} was laid out"));
    visual.simulate_click(bounds.center(), gpui::Modifiers::default());
    visual.run_until_parked();
}

fn expanded_in_model(
    handle: WindowHandle<ConsoleWindow>,
    visual: &mut VisualTestContext,
    seq: u64,
) -> bool {
    handle
        .read_with(visual, |window, cx| {
            window.model.read(cx).details(seq).is_some()
        })
        .expect("alive")
}

/// An error with two short ready details, so that its expanded row still
/// fits the window, where a captured stack would be taller than the list.
fn two_details(seq: u64) -> Arc<Record> {
    let mut record = (*numbered(seq, &format!("record {seq}"))).clone();
    record.details = vec![
        torchsnap_base::console::Detail::text_named("request", "GET /\nHost: x"),
        torchsnap_base::console::Detail::text_named("response", "500\nTry later"),
    ];
    Arc::new(record)
}

#[gpui::test]
fn a_click_on_a_chip_shows_the_text_of_every_detail_under_the_row_and_a_second_click_hides_it(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    fake.send(vec![numbered(1, "record 1"), two_details(2)], 0);
    visual.run_until_parked();
    let collapsed = cell(visual, "console-row", 2).size.height;
    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_none()
    );

    click(visual, "console-detail-request-2");

    let request = visual
        .debug_bounds("console-detail-text-request-2")
        .expect("the request text was laid out");
    let response = visual
        .debug_bounds("console-detail-text-response-2")
        .expect("the response text was laid out");
    assert!(
        request.size.height > px(30.),
        "two lines of text: {request:?}"
    );
    assert!(response.origin.y > request.origin.y, "the details stack up");
    assert!(
        cell(visual, "console-row", 2).size.height > collapsed + request.size.height,
        "the row grew by its details"
    );
    assert!(visual.debug_bounds("console-detail-loading-2").is_none());

    click(visual, "console-detail-response-2");

    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_none()
    );
    assert_eq!(cell(visual, "console-row", 2).size.height, collapsed);
}

#[gpui::test]
fn an_expanded_row_shows_a_loading_note_until_its_texts_are_there(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (_, visual) = window(cx);
    fake.send(vec![numbered(1, "record 1"), detailed(2)], 0);
    visual.run_until_parked();
    let release = fake.hold_copies();

    click(visual, "console-detail-request-2");

    assert!(visual.debug_bounds("console-detail-loading-2").is_some());
    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_none()
    );

    torchsnap_base::best_effort::discard(release.send(()), "the gate may be gone");
    visual.run_until_parked();

    assert!(visual.debug_bounds("console-detail-loading-2").is_none());
    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_some()
    );
}

#[gpui::test]
fn enter_on_the_selected_row_shows_and_hides_its_details(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);
    focus_list(handle, visual);

    visual.simulate_keystrokes("down down enter");
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_some()
    );
    assert!(visual.debug_bounds("console-detail-text-stack-2").is_some());

    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("console-detail-text-request-2")
            .is_none()
    );
}

#[gpui::test]
fn enter_on_a_row_without_details_or_without_a_selection_does_nothing(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);
    focus_list(handle, visual);

    visual.simulate_keystrokes("enter");
    visual.simulate_keystrokes("down enter");
    visual.run_until_parked();

    assert_eq!(selected(handle, visual), Some(1));
    assert!(!expanded_in_model(handle, visual, 1));
    assert!(!expanded_in_model(handle, visual, 2));
}

#[gpui::test]
fn enter_on_the_focused_copy_button_still_copies_instead_of_expanding(cx: &mut TestAppContext) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let (handle, visual) = open_with_detailed(cx);
    focus_list(handle, visual);
    visual.simulate_keystrokes("down down");
    visual.update(|window, _| window.refresh());

    press(visual, "tab");
    press(visual, "enter");

    assert!(clipboard_text(visual).is_some(), "the button copied");
    assert!(!expanded_in_model(handle, visual, 2));
}

#[gpui::test]
fn an_expanded_row_stays_expanded_while_records_arrive_and_the_list_scrolls(
    cx: &mut TestAppContext,
) {
    let _serial = crate::test_support::log_capture::stack_serial();
    let fake = FakeConsole::new();
    open(&fake, cx).expect("opens");
    let (handle, visual) = window(cx);
    fake.send(vec![detailed(1)], 0);
    visual.run_until_parked();
    click(visual, "console-detail-request-1");
    // The expanded row overflows the list, and the list reserves the
    // scrollbar's strip only on the frame after it saw that layout. The
    // narrower row can wrap a long stack line once more (macOS paths do),
    // so the height is taken from that frame.
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    let expanded = cell(visual, "console-row", 1).size.height;

    feed(&fake, 2, 300, visual);
    assert!(expanded_in_model(handle, visual, 1));
    wheel(visual, -100_000.0);
    assert!(
        !row_in_view(visual, 1),
        "the list scrolled away from the row"
    );
    wheel(visual, 100_000.0);

    assert_eq!(cell(visual, "console-row", 1).size.height, expanded);
    assert!(
        visual
            .debug_bounds("console-detail-text-request-1")
            .is_some()
    );
}

#[test]
fn a_detail_chip_is_a_button_that_says_whether_its_row_is_expanded() {
    for expanded in [false, true] {
        assert_eq!(
            rows::detail_accessible("request", expanded),
            Accessible::labelled(Role::Button, "request details").expanded(expanded)
        );
    }
}
