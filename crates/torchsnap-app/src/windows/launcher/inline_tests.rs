// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view in the launcher: where the selection goes, which keys
//! run it, how much room it takes from the rows and what the frame looks
//! like on the test platform.
//!
//! The test platform's text system is a fake: it wraps text, but not as
//! the real one does, so these tests compare heights with each other and
//! with the frame's bounds, never with the height of a real glyph run.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::Icons;

use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point};
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui_host::model::{Caps, Content};

use super::gadget_view::{CONTENT_ID, FRAME_ID};
use super::session::LauncherWindow;
use super::*;
use crate::ports::launcher::{Action, IconBytes, InlineContent, SearchSink};
use crate::shared::launcher_parts::slots::ALL_SLOTS;

// =========================================================
// A port the test answers for
// =========================================================

/// Hands every search's sink to the test and records what ran.
#[derive(Default)]
struct InlinePort {
    sinks: Mutex<Vec<SearchSink>>,
    /// The rows that ran, by id and slot.
    rows: Mutex<Vec<(String, ActionSlot)>>,
    /// The inline actions that ran, by owner, key, serial and slot.
    inlines: Mutex<Vec<(String, String, u64, ActionSlot)>>,
}

impl LauncherPort for InlinePort {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        self.sinks
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(sink);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        entry_id: &str,
        slot: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, torchsnap_core::error::SharedError> {
        self.rows
            .lock()
            .expect("no test thread panics while holding the lock")
            .push((entry_id.to_owned(), slot));
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, torchsnap_core::error::SharedError> {
        self.inlines
            .lock()
            .expect("no test thread panics while holding the lock")
            .push((owner.to_owned(), key.to_owned(), serial, slot));
        if key == "failing" {
            return Err(torchsnap_core::error::SharedError::msg("boom"));
        }
        if key == "opening" {
            return Ok(PostAction::OpenView(crate::ports::launcher::ViewAsk {
                view: "details".into(),
                argument: None,
                query: String::new(),
            }));
        }
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A test port opens no view.
    fn open_view(
        &self,
        _: crate::ports::launcher::OpenViewRequest,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_core::gadgets::UserStamp>,
    ) -> Option<u64> {
        None
    }

    fn activate(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: u64,
        _: &str,
        _: ActionSlot,
        _: crate::views::activation::UserActivation,
    ) -> bool {
        false
    }

    fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

    fn close(&self, _: &crate::ports::launcher::ViewSession) {}
}

impl InlinePort {
    fn rows_run(&self) -> Vec<(String, ActionSlot)> {
        std::mem::take(&mut *self.rows.lock().expect("not poisoned"))
    }

    fn inlines_run(&self) -> Vec<(String, String, u64, ActionSlot)> {
        std::mem::take(&mut *self.inlines.lock().expect("not poisoned"))
    }
}

// =========================================================
// Fixtures
// =========================================================

/// A row of source "test" that fills `slots`. Scores fall with the index,
/// so the list keeps the given order.
fn row(index: usize, title: &str, slots: &[ActionSlot]) -> SourcedEntry {
    SourcedEntry {
        source: "test".into(),
        id: title.into(),
        title: title.into(),
        subtitle: None,
        icon: None,
        score: 1000 - index as u32,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: slots.iter().map(|slot| Action::unlabeled(*slot)).collect(),
    }
}

fn rows(count: usize) -> Vec<SourcedEntry> {
    (0..count)
        .map(|index| row(index, &format!("row{index:02}"), &[ActionSlot::Primary]))
        .collect()
}

/// `content` as the host's validator passes it, without icons.
fn valid(content: impl Into<Content>) -> InlineContent {
    let content: Content = content.into();
    model::validate_content_with(&content.encode(), &Caps::HOST, &mut Icons::new(|_| None))
        .expect("the content is valid")
        .value
}

/// The calculator's answer `4` to `2+2`, shown as `serial`, with the
/// slots `slots`.
fn answer(key: &str, serial: u64, slots: &[ActionSlot]) -> InlineView {
    InlineView {
        owner: "calculator".into(),
        key: key.into(),
        serial,
        title: "4".into(),
        score: 1000,
        actions: slots.iter().map(|slot| Action::unlabeled(*slot)).collect(),
        content: valid(ui::content::value("4", "2+2")),
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

/// An inline of the package picture `pic.png` keyed `pic` above a note
/// keyed `note`, with the bytes and the host's parse that come with it.
fn picture_inline(png: Vec<u8>) -> InlineView {
    let mut view = answer("picture", 1, &[ActionSlot::Primary]);
    view.content = valid(
        ui::vstack::<torchsnap_gadget_ui::Never>()
            .child(
                ui::image(
                    ui::ImageRef::asset("pic.png"),
                    ui::Alt::text("A red picture"),
                )
                .key("pic"),
            )
            .child(ui::markdown("See [docs](https://example.com)").key("note")),
    );
    view.images = Arc::new(std::collections::HashMap::from([(
        model::ImageSource::Asset("pic.png".into()),
        Arc::from(png),
    )]));
    view.markdown = Arc::new(std::collections::HashMap::from([(
        "/note".to_owned(),
        Arc::new(torchsnap_markdown::parse("See docs")),
    )]));
    view
}

fn calculator(serial: u64) -> InlineView {
    let mut view = answer("result", serial, &[ActionSlot::Primary]);
    view.actions = vec![
        Action::labeled(ActionSlot::Primary, "Copy to Clipboard"),
        Action::unlabeled(ActionSlot::Copy),
    ];
    view
}

/// A launcher over `port` in a test window.
fn launcher<'a>(
    port: &Arc<InlinePort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(crate::keymap::all_bindings());
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::tests::test_settings(cx);
        cx.set_global(
            LauncherWindow::new(
                port.clone(),
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            )
            .on_test_executor(),
        );
    });
    cx.add_window_view(Launcher::new)
}

fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

/// Sends `message` into the search the launcher started last.
fn send(port: &InlinePort, message: SearchMessage, cx: &mut VisualTestContext) {
    {
        let sinks = port.sinks.lock().expect("not poisoned");
        sinks.last().expect("a search is running")(message);
    }
    cx.run_until_parked();
}

/// A launcher whose search for "a" answered `entries` and then `view`,
/// 400 ms later.
fn answered<'a>(
    port: &Arc<InlinePort>,
    entries: Vec<SourcedEntry>,
    view: Option<InlineView>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "a", cx);
    send(
        port,
        SearchMessage::Results {
            source: "test".into(),
            entries,
        },
        cx,
    );
    send(port, SearchMessage::Inline(view.map(Box::new)), cx);
    cx.executor().advance_clock(CHANGE_DWELL);
    (launcher, cx)
}

/// What the selection is on: `None` for the inline view, else the row.
fn selection(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<usize> {
    launcher.read_with(cx, |launcher, _| match launcher.stop {
        Stop::Inline => None,
        Stop::Row => Some(launcher.list.selected()),
    })
}

fn inline_of(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<(String, bool)> {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .inline
            .as_ref()
            .map(|shown| (shown.view.key.clone(), shown.stale))
    })
}

fn frame_height(cx: &mut VisualTestContext) -> f32 {
    cx.run_until_parked();
    let frame = cx.debug_bounds(FRAME_ID).expect("the inline view is drawn");
    f32::from(frame.size.height)
}

// =========================================================
// Selection
// =========================================================

#[gpui::test]
fn the_selection_starts_on_the_inline_view_and_enter_runs_it(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(7)), cx);
    assert_eq!(selection(&launcher, cx), None);

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(
        port.inlines_run(),
        [(
            "calculator".to_owned(),
            "result".to_owned(),
            7,
            ActionSlot::Primary
        )]
    );
    assert!(port.rows_run().is_empty());
}

#[gpui::test]
fn down_goes_to_the_first_row_and_up_comes_back(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(1)), cx);

    cx.simulate_keystrokes("down");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("down");
    assert_eq!(selection(&launcher, cx), Some(1));
    cx.simulate_keystrokes("up up");
    assert_eq!(selection(&launcher, cx), None);
    cx.simulate_keystrokes("up");
    assert_eq!(selection(&launcher, cx), None, "the view is the top");
}

#[gpui::test]
fn page_keys_go_through_the_first_page_and_back_to_the_view(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    let page = launcher.read_with(cx, |launcher, _| launcher.list.page_size());

    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(page - 1));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.list.visible(12)),
        0..page
    );
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn down_from_a_view_without_rows_stays_on_it(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, Vec::new(), Some(calculator(1)), cx);

    cx.simulate_keystrokes("down pagedown");

    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn down_from_the_view_shows_the_rows_from_the_top(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    wheel_over_the_view(3.0, cx);
    assert_ne!(
        launcher.read_with(cx, |launcher, _| launcher.list.visible(12).start),
        0,
        "the wheel scrolled the rows"
    );

    cx.simulate_keystrokes("down");

    assert_eq!(selection(&launcher, cx), Some(0));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.list.visible(12).start),
        0
    );
}

// ---- the page keys next to the view ----

/// Lays the window out for a work area of `work_height` points and draws,
/// so the page takes the room the drawn view leaves.
fn fit_to_work_area(launcher: &Entity<Launcher>, work_height: f64, cx: &mut VisualTestContext) {
    launcher.update(cx, |launcher, cx| {
        launcher.fit_to_work_height(work_height);
        cx.notify();
    });
    cx.run_until_parked();
}

fn page_of(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> usize {
    launcher.read_with(cx, |launcher, _| launcher.list.page_size())
}

fn window_start(launcher: &Entity<Launcher>, count: usize, cx: &mut VisualTestContext) -> usize {
    launcher.read_with(cx, |launcher, _| launcher.list.visible(count).start)
}

/// The first row of the window after the selection moved to `selected`: the
/// window moves the least that shows it, and never past the list's end.
fn window_after(start: usize, selected: usize, page: usize, count: usize) -> usize {
    let start = if selected < start {
        selected
    } else if selected >= start + page {
        selected + 1 - page
    } else {
        start
    };
    start.min(count.saturating_sub(page))
}

/// Presses the page keys through `count` rows next to the calculator's
/// view, from the view down to the last row and back up to the view, and
/// checks each stop and window against what a page of `page` rows does.
fn page_keys_walk_the_rows(
    work_height: Option<f64>,
    pages: std::ops::RangeInclusive<usize>,
    cx: &mut TestAppContext,
) {
    let count = 12;
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(count), Some(calculator(1)), cx);
    if let Some(work_height) = work_height {
        fit_to_work_area(&launcher, work_height, cx);
    }
    let page = page_of(&launcher, cx);
    assert!(pages.contains(&page), "the page next to the view is {page}");
    assert_eq!(selection(&launcher, cx), None);

    // A page key from the view shows the first page and selects its last row.
    let (mut selected, mut start) = ((page - 1).min(count - 1), 0);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(selected));
    assert_eq!(window_start(&launcher, count, cx), start);

    while selected < count - 1 {
        selected = (selected + page).min(count - 1);
        start = window_after(start, selected, page, count);
        cx.simulate_keystrokes("pagedown");
        assert_eq!(selection(&launcher, cx), Some(selected), "PageDown");
        assert_eq!(window_start(&launcher, count, cx), start, "window");
    }
    cx.simulate_keystrokes("pagedown");
    assert_eq!(
        selection(&launcher, cx),
        Some(count - 1),
        "the last row stays"
    );

    while selected > 0 {
        selected = selected.saturating_sub(page);
        start = window_after(start, selected, page, count);
        cx.simulate_keystrokes("pageup");
        assert_eq!(selection(&launcher, cx), Some(selected), "PageUp");
        assert_eq!(window_start(&launcher, count, cx), start, "window");
    }
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None, "the first row's PageUp");
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None, "the view is the top");
}

#[gpui::test]
fn page_keys_walk_the_rows_beside_the_view_on_a_roomy_window(cx: &mut TestAppContext) {
    page_keys_walk_the_rows(None, 4..=7, cx);
}

#[gpui::test]
fn page_keys_walk_the_rows_beside_the_view_on_a_short_work_area(cx: &mut TestAppContext) {
    // 580 points leave room for 2 to 4 rows next to the view.
    page_keys_walk_the_rows(Some(580.0), 2..=4, cx);
}

#[gpui::test]
fn a_page_of_one_row_moves_one_row_from_the_view_and_back(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    fit_to_work_area(&launcher, 300.0, cx);
    assert_eq!(page_of(&launcher, cx), 1);

    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(1));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn page_keys_on_fewer_rows_than_a_page_go_to_the_ends(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), None, cx);
    assert_eq!(selection(&launcher, cx), Some(0));
    assert!(page_of(&launcher, cx) >= 3);

    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(2));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0), "no view above the rows");
}

#[gpui::test]
fn page_keys_on_fewer_rows_than_a_page_go_through_the_view(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(1)), cx);
    assert!(page_of(&launcher, cx) >= 3);

    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(2));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn a_page_key_on_a_list_that_emptied_goes_up_to_the_view_only(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(1)), cx);
    cx.simulate_keystrokes("down");
    assert_eq!(selection(&launcher, cx), Some(0));
    // The rows go while the selection rests on one.
    send(
        &port,
        SearchMessage::Results {
            source: "test".into(),
            entries: Vec::new(),
        },
        cx,
    );
    assert_eq!(selection(&launcher, cx), Some(0));

    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(0), "no row to page to");
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn page_up_reaches_the_view_only_from_the_first_row(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    assert!(page_of(&launcher, cx) >= 3);

    cx.simulate_keystrokes("down down down down");
    assert_eq!(selection(&launcher, cx), Some(3));
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(0), "the rows come first");
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn a_page_key_from_the_view_shows_the_rows_from_the_top_after_the_wheel(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    let page = page_of(&launcher, cx);
    wheel_over_the_view(3.0, cx);
    assert_ne!(
        window_start(&launcher, 12, cx),
        0,
        "the wheel scrolled the rows"
    );

    cx.simulate_keystrokes("pagedown");

    assert_eq!(selection(&launcher, cx), Some(page - 1));
    assert_eq!(window_start(&launcher, 12, cx), 0);
}

#[gpui::test]
fn page_keys_after_the_wheel_keep_the_selection_in_the_window(cx: &mut TestAppContext) {
    let count = 12;
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(count), Some(calculator(1)), cx);
    let page = page_of(&launcher, cx);
    cx.simulate_keystrokes("down");
    // The wheel moves window and selection together.
    launcher.update(cx, |launcher, cx| {
        assert!(launcher.list.wheel(1.0, count));
        cx.notify();
    });
    assert_eq!(
        (selection(&launcher, cx), window_start(&launcher, count, cx)),
        (Some(1), 1)
    );

    let mut selected = (1 + page).min(count - 1);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selection(&launcher, cx), Some(selected));
    assert_eq!(
        window_start(&launcher, count, cx),
        window_after(1, selected, page, count)
    );

    let start = window_start(&launcher, count, cx);
    selected = selected.saturating_sub(page);
    cx.simulate_keystrokes("pageup");
    assert_eq!(selection(&launcher, cx), Some(selected));
    assert_eq!(
        window_start(&launcher, count, cx),
        window_after(start, selected, page, count)
    );
}

/// Turns the wheel by `lines` towards the end of the list, with the
/// pointer on the view. The pointer arrives there first, as GPUI sends a
/// wheel only to what the pointer is over, and over the view it leaves a
/// selection on the view where it is.
fn wheel_over_the_view(lines: f32, cx: &mut VisualTestContext) {
    let frame = cx.debug_bounds(FRAME_ID).expect("the view is drawn");
    cx.simulate_mouse_move(frame.center(), None, Modifiers::none());
    cx.simulate_event(ScrollEvent {
        position: frame.center(),
        delta: ScrollDelta::Lines(point(0., -lines)),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_wheel_scrolls_the_rows_and_leaves_the_selection_on_the_view(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);

    wheel_over_the_view(1.0, cx);

    assert_eq!(selection(&launcher, cx), None);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.list.visible(12).start),
        1
    );
}

#[gpui::test]
fn a_late_view_takes_the_selection_while_the_user_has_not_moved_it(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), None, cx);
    assert_eq!(selection(&launcher, cx), Some(0));

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(calculator(2)))),
        cx,
    );

    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn a_late_view_leaves_a_selection_the_user_moved(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), None, cx);
    cx.simulate_keystrokes("down");

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(calculator(2)))),
        cx,
    );

    assert_eq!(selection(&launcher, cx), Some(1));
}

#[gpui::test]
fn a_view_that_goes_while_selected_hands_the_selection_to_the_first_row(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(1)), cx);
    // The user comes back to the view, so the selection is theirs.
    cx.simulate_keystrokes("down up");
    assert_eq!(selection(&launcher, cx), None);

    send(&port, SearchMessage::Inline(None), cx);

    assert_eq!(selection(&launcher, cx), Some(0));
    assert_eq!(inline_of(&launcher, cx), None);
}

#[gpui::test]
fn the_pointer_selects_the_view_and_a_click_runs_its_primary_slot(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(4)), cx);
    cx.simulate_keystrokes("down");
    assert_eq!(selection(&launcher, cx), Some(0));
    let frame = cx.debug_bounds(FRAME_ID).expect("the view is drawn");

    cx.simulate_mouse_move(frame.center(), None, Modifiers::none());
    assert_eq!(selection(&launcher, cx), None);
    cx.simulate_click(frame.center(), Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        port.inlines_run(),
        [(
            "calculator".to_owned(),
            "result".to_owned(),
            4,
            ActionSlot::Primary
        )]
    );
}

// =========================================================
// A new query
// =========================================================

#[gpui::test]
fn a_new_query_keeps_the_old_view_stale_until_its_search_names_one(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);

    type_query(&launcher, "ab", cx);
    assert_eq!(inline_of(&launcher, cx), Some(("result".to_owned(), true)));
    assert_eq!(selection(&launcher, cx), Some(0), "a stale view is no stop");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(port.inlines_run().is_empty(), "a stale view does not run");

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(answer("next", 2, &[])))),
        cx,
    );
    assert_eq!(inline_of(&launcher, cx), Some(("next".to_owned(), false)));
    assert_eq!(selection(&launcher, cx), None);
}

#[gpui::test]
fn the_end_of_a_search_without_a_view_removes_the_stale_one(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    type_query(&launcher, "ab", cx);

    send(&port, SearchMessage::Done, cx);

    assert_eq!(inline_of(&launcher, cx), None);
}

#[gpui::test]
fn the_first_message_of_a_search_replaces_the_old_rows_even_if_it_is_a_view(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);
    type_query(&launcher, "2+2", cx);

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(calculator(1)))),
        cx,
    );

    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.results.len()),
        0
    );
}

#[gpui::test]
fn an_empty_query_clears_the_view_at_once(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);

    type_query(&launcher, "", cx);

    assert_eq!(inline_of(&launcher, cx), None);
}

#[gpui::test]
fn a_stale_view_takes_no_slot_key_and_names_none_in_the_footer(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, Vec::new(), Some(calculator(1)), cx);
    type_query(&launcher, "ab", cx);

    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();

    assert!(port.inlines_run().is_empty());
    let footer = launcher.read_with(cx, |launcher, _| launcher.footer_state());
    assert!(footer.is_empty(), "{footer:?}");
}

// =========================================================
// Keys and footer
// =========================================================

#[gpui::test]
fn each_slot_key_runs_the_views_slot_while_it_is_selected(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(1), Some(answer("result", 3, &ALL_SLOTS)), cx);

    let keys = [
        ("enter", ActionSlot::Primary),
        ("cmd-enter", ActionSlot::Secondary),
        ("cmd-c", ActionSlot::Copy),
        ("cmd-shift-r", ActionSlot::Reveal),
        ("cmd-backspace", ActionSlot::Delete),
        ("cmd-,", ActionSlot::OpenSettings),
    ];
    for (key, slot) in keys {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(
            port.inlines_run(),
            [("calculator".to_owned(), "result".to_owned(), 3, slot)],
            "{key}"
        );
    }
    assert!(port.rows_run().is_empty());
}

#[gpui::test]
fn a_slot_the_view_leaves_empty_runs_nothing(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(
        &port,
        vec![row(0, "copyable", &ALL_SLOTS)],
        Some(answer("result", 1, &[ActionSlot::Primary])),
        cx,
    );

    cx.simulate_keystrokes("cmd-c cmd-shift-r");
    cx.run_until_parked();

    assert!(port.inlines_run().is_empty());
    assert!(port.rows_run().is_empty(), "the row is not selected");
}

#[gpui::test]
fn after_down_the_slot_keys_run_the_row(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(
        &port,
        vec![row(0, "copyable", &ALL_SLOTS)],
        Some(answer("result", 1, &ALL_SLOTS)),
        cx,
    );

    // One key at a time, as the keys of a user arrive: a run is a task of
    // its own, so keys sent together would run in the scheduler's order.
    for key in ["down", "cmd-c", "enter"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
    }

    assert!(port.inlines_run().is_empty());
    assert_eq!(
        port.rows_run(),
        [
            ("copyable".to_owned(), ActionSlot::Copy),
            ("copyable".to_owned(), ActionSlot::Primary)
        ]
    );
}

#[gpui::test]
fn the_footer_names_the_views_actions_while_it_is_selected(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let view = calculator(1);
    let (launcher, cx) = answered(&port, rows(1), Some(view.clone()), cx);

    let footer = launcher.read_with(cx, |launcher, _| launcher.footer_state());

    assert_eq!(footer, FooterState::for_entry(&view.actions, &view.title));
}

#[gpui::test]
fn a_failing_view_action_names_the_view_in_the_footer(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(
        &port,
        rows(1),
        Some(answer("failing", 1, &[ActionSlot::Primary])),
        cx,
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let line = launcher.read_with(cx, |launcher, _| launcher.footer_text());
    assert_eq!(line.as_deref(), Some("4 failed: boom"));
}

#[gpui::test]
fn a_view_an_inline_action_opens_belongs_to_the_inlines_owner(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(
        &port,
        rows(1),
        Some(answer("opening", 1, &[ActionSlot::Primary])),
        cx,
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    // The port opens no view, and the refusal names the gadget the launcher
    // asked: the inline's owner.
    let line = launcher.read_with(cx, |launcher, _| launcher.footer_text());
    assert_eq!(line.as_deref(), Some("calculator: the view could not open"));
}

#[gpui::test]
fn the_query_field_names_the_view_as_the_first_option(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    let active = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| {
            launcher
                .input
                .read(cx)
                .exposed_active_option()
                .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
        })
    };

    assert_eq!(active(&launcher, cx).as_deref(), Some("4, 2+2 (1/3)"));
    cx.simulate_keystrokes("down");
    assert_eq!(active(&launcher, cx).as_deref(), Some("row00 (2/3)"));
}

// =========================================================
// Room for the rows
// =========================================================

/// The rows a page holds once the view is measured at `height`.
fn rows_beside(height: Option<f32>, cx: &mut TestAppContext) -> usize {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    launcher.update(cx, |launcher, _| {
        launcher.inline_measure = height.map(|height| InlineMeasure {
            owner: "calculator".into(),
            key: "result".into(),
            height,
        });
        launcher.apply_card_height();
        launcher.list.page_size()
    })
}

#[gpui::test]
fn the_page_gives_the_measured_view_its_room(cx: &mut TestAppContext) {
    // A full page is 448 points of rows of 56.
    assert_eq!(rows_beside(Some(84.0), cx), 6);
    assert_eq!(rows_beside(Some(140.0), cx), 5);
    assert_eq!(rows_beside(Some(56.0), cx), 7);
}

#[gpui::test]
fn a_view_not_laid_out_yet_is_assumed_at_the_tallest(cx: &mut TestAppContext) {
    assert_eq!(rows_beside(None, cx), 5);
}

/// The height the page arithmetic gives the view after `next` replaced
/// the calculator's drawn and measured view, before `next` is drawn.
fn height_after(next: InlineView, cx: &mut TestAppContext) -> (f32, f32) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    let measured = launcher.read_with(cx, |launcher, _| launcher.inline_height());
    let next = launcher.update(cx, |launcher, cx| {
        launcher.apply_message(SearchMessage::Inline(Some(Box::new(next))), false, cx);
        launcher.inline_height()
    });
    (measured, next)
}

#[gpui::test]
fn the_measurement_of_one_view_does_not_size_another(cx: &mut TestAppContext) {
    let (measured, next) = height_after(answer("other", 2, &[]), cx);
    assert!(
        measured < 140.0,
        "the calculator's view measured {measured}"
    );
    assert_eq!(next, 140.0);
}

#[gpui::test]
fn a_view_that_keeps_its_key_keeps_its_measurement_until_it_is_laid_out(cx: &mut TestAppContext) {
    let mut next = calculator(2);
    next.content = valid(ui::content::value("5", "2+3"));
    let (measured, next) = height_after(next, cx);
    assert_eq!(next, measured);
}

#[gpui::test]
fn a_known_height_does_not_redraw_the_launcher(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(3), Some(calculator(1)), cx);
    let measured = launcher.read_with(cx, |launcher, _| {
        launcher
            .inline_measure
            .as_ref()
            .map(|measure| measure.height)
            .expect("the drawn view was measured")
    });
    let notifications = Rc::new(Cell::new(0));
    let _counting = cx.update(|_, cx| {
        let notifications = notifications.clone();
        cx.observe(&launcher, move |_, _| {
            notifications.set(notifications.get() + 1)
        })
    });

    launcher.update(cx, |launcher, cx| launcher.measured_inline(measured, cx));
    cx.run_until_parked();
    assert_eq!(notifications.get(), 0);

    launcher.update(cx, |launcher, cx| {
        launcher.measured_inline(measured + 1.0, cx)
    });
    cx.run_until_parked();
    assert!(notifications.get() >= 1);
}

#[gpui::test]
fn the_card_never_outgrows_the_window_with_a_view(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = launcher(&port, cx);
    let window_before = launcher.read_with(cx, |launcher, _| launcher.window_height());
    let full_card = launcher.read_with(cx, |launcher, _| launcher.full_page_card_height());
    type_query(&launcher, "a", cx);
    send(
        &port,
        SearchMessage::Results {
            source: "test".into(),
            entries: rows(12),
        },
        cx,
    );

    // The view's first frame, before its height is known, and the frames
    // after it.
    {
        let sinks = port.sinks.lock().expect("not poisoned");
        sinks.last().expect("a search is running")(SearchMessage::Inline(Some(Box::new(
            calculator(1),
        ))));
    }
    for _ in 0..3 {
        cx.run_until_parked();
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        assert!(
            f32::from(card.size.height) <= full_card + 1e-3,
            "{} exceeds the full page's {full_card}",
            f32::from(card.size.height)
        );
    }
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.window_height()),
        window_before
    );
}

// =========================================================
// The frame
// =========================================================

/// The height of a frame drawn for `content`, alone in the list.
fn drawn_frame(content: impl Into<Content>, cx: &mut TestAppContext) -> f32 {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[ActionSlot::Primary]);
    view.content = valid(content);
    let (_launcher, cx) = answered(&port, Vec::new(), Some(view), cx);
    frame_height(cx)
}

const LONG: &str = "The quick brown fox jumps over the lazy dog, again and again, \
    while the launcher keeps its frame and wraps the words into as many lines as \
    the width allows, until the frame reaches its tallest and clips the rest of \
    this sentence, which goes on for a while longer than any frame could hold.";

#[gpui::test]
fn a_short_view_is_as_tall_as_the_smallest_frame(cx: &mut TestAppContext) {
    assert_eq!(drawn_frame(ui::text("4"), cx), 56.0);
}

#[gpui::test]
fn a_tall_view_is_clipped_at_the_tallest_frame(cx: &mut TestAppContext) {
    let tall = ui::vstack()
        .child(ui::text("one").display())
        .child(ui::text("two").display())
        .child(ui::text("three").display())
        .child(ui::text("four").display());
    assert_eq!(drawn_frame(tall, cx), 140.0);
}

#[gpui::test]
fn a_long_text_wraps_into_a_taller_frame(cx: &mut TestAppContext) {
    let short = drawn_frame(ui::text("A short line"), cx);
    let long = drawn_frame(ui::text(LONG), cx);
    assert!(long > short, "{long} is not taller than {short}");
}

#[gpui::test]
fn max_lines_keeps_a_long_text_to_its_lines(cx: &mut TestAppContext) {
    let one_line = drawn_frame(ui::text(LONG).max_lines(1), cx);
    assert_eq!(one_line, 56.0);
}

#[gpui::test]
fn the_launcher_measures_the_frame_it_drew(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[ActionSlot::Primary]);
    view.content = valid(ui::text(LONG));
    let (launcher, cx) = answered(&port, rows(3), Some(view), cx);
    let drawn = frame_height(cx);

    let measured = launcher.read_with(cx, |launcher, _| {
        launcher
            .inline_measure
            .as_ref()
            .map(|measure| measure.height)
    });

    assert_eq!(measured, Some(drawn));
}

/// The frame's and its content's bounds for a view of `content`.
fn frame_and_content(
    content: impl Into<Content>,
    cx: &mut TestAppContext,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[ActionSlot::Primary]);
    view.content = valid(content);
    let (_launcher, cx) = answered(&port, Vec::new(), Some(view), cx);
    cx.run_until_parked();
    (
        cx.debug_bounds(FRAME_ID).expect("the frame is drawn"),
        cx.debug_bounds(CONTENT_ID).expect("the content is drawn"),
    )
}

#[gpui::test]
fn a_stretched_stack_draws_with_the_height_of_its_children(cx: &mut TestAppContext) {
    let stretched = ui::vstack()
        .align(ui::Align::Stretch)
        .child(ui::text("4"))
        .child(ui::text("2+2"));
    let (_, content) = frame_and_content(stretched, cx);
    let layout = torchsnap_gadget_ui::ui::layout::HOST;
    assert_eq!(
        f32::from(content.size.height),
        2.0 * layout.text_body + ui::Gap::Small.points()
    );
}

#[gpui::test]
fn a_clipped_view_keeps_its_beginning_and_loses_its_end(cx: &mut TestAppContext) {
    let (frame, content) = frame_and_content(ui::text(format!("{LONG} {LONG}")).title(), cx);
    assert!(
        content.size.height > frame.size.height,
        "the content of {:?} overflows the frame of {:?}",
        content.size.height,
        frame.size.height
    );
    assert_eq!(
        f32::from(content.origin.y - frame.origin.y),
        torchsnap_gadget_ui::ui::layout::HOST.frame_padding_y
    );
}

#[gpui::test]
fn a_view_below_the_smallest_frame_sits_in_its_middle(cx: &mut TestAppContext) {
    let (frame, content) = frame_and_content(ui::text("4").caption(), cx);
    let above = f32::from(content.origin.y - frame.origin.y);
    let below = f32::from(frame.bottom() - content.bottom());
    assert!((above - below).abs() < 1.0, "{above} above, {below} below");
    assert!(above > torchsnap_gadget_ui::ui::layout::HOST.frame_padding_y);
}

// =========================================================
// A view that changes under the selection
// =========================================================

/// The calculator's view answered again by a refresh, with `title`.
fn refreshed(serial: u64, title: &str) -> InlineView {
    let mut view = calculator(serial);
    view.title = title.into();
    view.content = valid(ui::content::value(title, "2+2"));
    view.refreshed = true;
    view
}

fn footer_of(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<FooterLine> {
    launcher.read_with(cx, |launcher, _| launcher.footer_line.clone())
}

fn advance(millis: u64, cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(millis));
}

#[gpui::test]
fn a_view_a_refresh_changed_takes_no_enter_for_400_ms(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(refreshed(2, "5")))),
        cx,
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(port.inlines_run().is_empty(), "at once");
    assert_eq!(
        footer_of(&launcher, cx),
        Some(FooterLine::warning("Changed, press again"))
    );

    advance(399, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(port.inlines_run().is_empty(), "after 399 ms");

    advance(1, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        port.inlines_run(),
        [(
            "calculator".to_owned(),
            "result".to_owned(),
            2,
            ActionSlot::Primary
        )]
    );
}

#[gpui::test]
fn a_slot_key_and_a_click_wait_for_a_changed_view_as_well(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    send(
        &port,
        SearchMessage::Inline(Some(Box::new(refreshed(2, "5")))),
        cx,
    );

    cx.simulate_keystrokes("cmd-c");
    let frame = cx.debug_bounds(FRAME_ID).expect("the view is drawn");
    cx.simulate_click(frame.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(port.inlines_run().is_empty());
}

#[gpui::test]
fn a_refresh_that_sends_the_same_view_again_holds_nothing_back(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    let mut again = calculator(2);
    again.refreshed = true;

    send(&port, SearchMessage::Inline(Some(Box::new(again))), cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(port.inlines_run().len(), 1);
}

#[gpui::test]
fn a_view_the_users_typing_changed_holds_nothing_back(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    type_query(&launcher, "ab", cx);

    let mut next = refreshed(2, "5");
    next.refreshed = false;
    send(&port, SearchMessage::Inline(Some(Box::new(next))), cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(port.inlines_run().len(), 1);
}

#[gpui::test]
fn a_view_of_the_search_that_takes_the_selection_from_a_row_takes_enter_at_once(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);
    assert_eq!(selection(&launcher, cx), Some(0));

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(calculator(1)))),
        cx,
    );
    advance(100, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    // The view answers the key that started the search, however late.
    assert_eq!(port.inlines_run().len(), 1);
    assert!(port.rows_run().is_empty());
    assert_eq!(footer_of(&launcher, cx), None);
}

#[gpui::test]
fn a_refreshed_view_that_takes_the_selection_from_a_row_takes_no_enter_for_400_ms(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);
    assert_eq!(selection(&launcher, cx), Some(0));

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(refreshed(1, "4")))),
        cx,
    );
    assert_eq!(
        selection(&launcher, cx),
        None,
        "the view took the selection"
    );
    advance(399, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(port.inlines_run().is_empty());
    assert_eq!(
        footer_of(&launcher, cx),
        Some(FooterLine::warning("Changed, press again"))
    );
}

/// A launcher whose search for "2+2" answered rows at once and its
/// inline view `after_ms` after the key press that typed it.
fn view_after_typing<'a>(
    port: &Arc<InlinePort>,
    after_ms: u64,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "2+2", cx);
    send(
        port,
        SearchMessage::Results {
            source: "test".into(),
            entries: rows(2),
        },
        cx,
    );
    advance(after_ms, cx);
    send(
        port,
        SearchMessage::Inline(Some(Box::new(calculator(1)))),
        cx,
    );
    (launcher, cx)
}

#[gpui::test]
fn a_view_that_arrives_right_after_the_key_answers_the_typing_and_takes_enter(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = view_after_typing(&port, 100, cx);
    assert_eq!(
        selection(&launcher, cx),
        None,
        "the view took the selection"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(port.inlines_run().len(), 1);
    assert_eq!(footer_of(&launcher, cx), None);
}

#[gpui::test]
fn a_view_that_arrives_well_after_the_key_still_answers_the_typing_and_takes_enter(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = view_after_typing(&port, 600, cx);

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(port.inlines_run().len(), 1);
    assert_eq!(footer_of(&launcher, cx), None);
}

#[gpui::test]
fn a_changed_view_holds_back_none_of_the_rows_keys(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    cx.simulate_keystrokes("down");

    send(
        &port,
        SearchMessage::Inline(Some(Box::new(refreshed(2, "5")))),
        cx,
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(port.rows_run(), [("row00".to_owned(), ActionSlot::Primary)]);
}

// =========================================================
// A note about a refused view
// =========================================================

fn note(text: &str) -> SearchMessage {
    SearchMessage::Note {
        gadget: "calculator".into(),
        text: text.into(),
    }
}

#[gpui::test]
fn a_note_shows_under_its_gadget_for_four_seconds(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);

    send(&port, note("an inline view needs a title"), cx);
    let line = Some(FooterLine::error(
        "calculator: an inline view needs a title",
    ));
    assert_eq!(footer_of(&launcher, cx), line);

    advance(3_999, cx);
    cx.run_until_parked();
    assert_eq!(footer_of(&launcher, cx), line, "before four seconds");
    advance(1, cx);
    cx.run_until_parked();
    assert_eq!(footer_of(&launcher, cx), None);
}

#[gpui::test]
fn a_key_clears_a_note_before_its_time(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);
    send(&port, note("refused"), cx);

    cx.simulate_keystrokes("down");

    assert_eq!(footer_of(&launcher, cx), None);
}

#[gpui::test]
fn a_notes_time_does_not_clear_a_line_that_came_after_it(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), None, cx);
    send(&port, note("first"), cx);
    advance(3_000, cx);
    send(&port, note("second"), cx);

    advance(1_000, cx);
    cx.run_until_parked();
    assert_eq!(
        footer_of(&launcher, cx),
        Some(FooterLine::error("calculator: second")),
        "the first note's time ran out, the second's did not"
    );
    advance(3_000, cx);
    cx.run_until_parked();
    assert_eq!(footer_of(&launcher, cx), None);
}

// =========================================================
// The control channel
// =========================================================

fn snapshot_of(
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> torchsnap_control::snapshot::LauncherSnapshot {
    launcher.read_with(cx, |launcher, cx| launcher.snapshot_with(true, true, cx))
}

#[gpui::test]
fn the_snapshot_reports_the_view_its_title_and_whether_it_is_selected(cx: &mut TestAppContext) {
    use torchsnap_control::snapshot::SnapshotView;
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    let view = Some(SnapshotView {
        gadget_id: "calculator".into(),
        view: "result".into(),
        title: Some("4".into()),
    });

    let on_view = snapshot_of(&launcher, cx);
    assert_eq!(on_view.inline_view, view);
    assert!(on_view.inline_view_selected);
    assert_eq!(on_view.selected_index, None, "no row is selected");

    cx.simulate_keystrokes("down");
    let on_row = snapshot_of(&launcher, cx);
    assert_eq!(on_row.inline_view, view);
    assert!(!on_row.inline_view_selected);
    assert_eq!(on_row.selected_index, Some(0));
}

#[gpui::test]
fn the_snapshot_reports_no_stale_view(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    type_query(&launcher, "ab", cx);

    let snapshot = snapshot_of(&launcher, cx);

    assert_eq!(snapshot.inline_view, None);
    assert!(!snapshot.inline_view_selected);
}

// =========================================================
// Pictures and markdown
// =========================================================

#[gpui::test]
fn a_search_inline_draws_its_package_picture_and_the_hosts_markdown(cx: &mut TestAppContext) {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(8, 6))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(3), Some(picture_inline(png)), cx);

    // The first frame measures the picture's box, the next asks for its
    // decode, and the decode's end draws it.
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    assert!(cx.debug_bounds("view-image-picture:/pic").is_some());
    assert!(cx.debug_bounds("markdown-paragraph").is_some());
}
