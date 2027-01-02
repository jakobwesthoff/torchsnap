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

use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use crate::test_support::ids::gid;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::{
    Alt, DivProps, ImageProps, ImageSource, Layout, MarkdownProps, TextProps,
};
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::tokens::{Align, Axis, Color, TextSize};

use super::*;
use crate::ports::launcher::LauncherPort;
use crate::ports::launcher::{Action, IconBytes, SearchSink};
use crate::windows::launcher::components::inline_view::FRAME_ID;
use crate::windows::launcher::lifecycle::LauncherServices;
use crate::windows::launcher::slots::ALL_SLOTS;

// =========================================================
// A port the test answers for
// =========================================================

/// Hands every search's sink to the test and records what ran.
#[derive(Default)]
struct InlinePort {
    sinks: Mutex<Vec<SearchSink>>,
    /// The rows that ran, by id and slot.
    rows: Mutex<Vec<(String, Slot)>>,
    /// The inline actions that ran, by owner, key, serial and slot.
    inlines: Mutex<Vec<(String, String, u64, Slot)>>,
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
        entry: &EntryRef,
        slot: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        self.rows
            .lock()
            .expect("no test thread panics while holding the lock")
            .push((entry.item.to_string(), slot));
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        self.inlines
            .lock()
            .expect("no test thread panics while holding the lock")
            .push((owner.to_string(), key.to_owned(), serial, slot));
        if key == "failing" {
            return Err(torchsnap_base::error::SharedError::msg("boom"));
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
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<Box<dyn crate::ports::launcher::ViewHandle>, crate::ports::launcher::OpenRefused>
    {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }
}

impl InlinePort {
    fn rows_run(&self) -> Vec<(String, Slot)> {
        std::mem::take(&mut *self.rows.lock().expect("not poisoned"))
    }

    fn inlines_run(&self) -> Vec<(String, String, u64, Slot)> {
        std::mem::take(&mut *self.inlines.lock().expect("not poisoned"))
    }
}

// =========================================================
// Fixtures
// =========================================================

/// A row of source "test" that fills `slots`. Scores fall with the index,
/// so the list keeps the given order.
fn row(index: usize, title: &str, slots: &[Slot]) -> SourcedEntry {
    SourcedEntry {
        source: gid("test"),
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
        .map(|index| row(index, &format!("row{index:02}"), &[Slot::Primary]))
        .collect()
}

type Tree = Primitive<String>;

/// A text of `size`, in `color`.
fn text_in(content: &str, size: TextSize, color: Color) -> Tree {
    Tree::from(TextProps {
        text: Block::sanitized(content),
        size,
        color,
        ..TextProps::default()
    })
}

fn text(content: &str) -> Tree {
    text_in(content, TextSize::Base, Color::Text)
}

/// `content` limited to `lines` lines.
fn max_lines(content: &str, lines: u16) -> Tree {
    Tree::from(TextProps {
        text: Block::sanitized(content),
        max_lines: Some(lines),
        ..TextProps::default()
    })
}

/// `children` in a column, `gap` points apart, aligned as `align` says.
fn column(children: Vec<Tree>, gap: f32, align: Align) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align,
            gap: torchsnap_ui_kit::Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

/// A `div` keyed `key` around `child`.
fn keyed(key: &str, child: Tree) -> Tree {
    Tree::from(DivProps {
        key: Some(key.into()),
        children: vec![child],
        ..DivProps::default()
    })
}

/// An answer as a calculator draws it: the value large, over its caption.
fn value(title: &str, caption: &str) -> Tree {
    column(
        vec![
            text_in(title, TextSize::ThreeXl, Color::Text),
            text_in(caption, TextSize::Sm, Color::TextSecondary),
        ],
        4.0,
        Align::Start,
    )
}

/// The calculator's answer `4` to `2+2`, shown as `serial`, with the
/// slots `slots`.
fn answer(key: &str, serial: u64, slots: &[Slot]) -> InlineView {
    InlineView {
        owner: gid("calculator"),
        key: key.into(),
        serial,
        title: "4".into(),
        score: 1000,
        actions: slots.iter().map(|slot| Action::unlabeled(*slot)).collect(),
        content: value("4", "2+2"),
        icons: Default::default(),
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

/// An inline of the package picture `pic.png` keyed `pic` above a note
/// keyed `note`, with the bytes and the host's parse that come with it.
fn picture_inline(png: Vec<u8>) -> InlineView {
    let mut view = answer("picture", 1, &[Slot::Primary]);
    let picture = Tree::from(ImageProps {
        source: ImageSource::Asset("pic.png".into()),
        alt: Alt::Text(torchsnap_ui_kit::text::Line::sanitized("A red picture")),
        fit: Default::default(),
    });
    let note = Tree::from(MarkdownProps {
        source: Block::sanitized("See [docs](https://example.com)"),
    });
    view.content = column(
        vec![keyed("pic", picture), keyed("note", note)],
        4.0,
        Align::Stretch,
    );
    view.images = Arc::new(std::collections::HashMap::from([(
        ImageSource::Asset("pic.png".into()),
        crate::ports::launcher::Picture::Held(Arc::from(png)),
    )]));
    view.markdown = std::collections::HashMap::from([(
        "/#0/note/#0".to_owned(),
        Arc::new(torchsnap_markdown::parse("See docs")),
    )]);
    view
}

fn calculator(serial: u64) -> InlineView {
    let mut view = answer("result", serial, &[Slot::Primary]);
    view.actions = vec![
        Action::labeled(Slot::Primary, "Copy to Clipboard"),
        Action::unlabeled(Slot::Copy),
    ];
    view
}

/// A launcher over `port` in a test window.
fn launcher<'a>(
    port: &Arc<InlinePort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::tests::test_settings(cx);
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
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
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries),
        },
        cx,
    );
    send(port, SearchMessage::Inline(view.map(Box::new)), cx);
    cx.executor().advance_clock(CHANGE_DELAY);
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
            Slot::Primary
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
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(Vec::new()),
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
        assert!(launcher.list.wheel(1, count));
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

/// Swipes the trackpad by `down` points towards the end of the list, with
/// the pointer on the view as in [`wheel_over_the_view`].
fn swipe_over_the_view(down: f32, cx: &mut VisualTestContext) {
    let frame = cx.debug_bounds(FRAME_ID).expect("the view is drawn");
    cx.simulate_mouse_move(frame.center(), None, Modifiers::none());
    cx.simulate_event(ScrollEvent {
        position: frame.center(),
        delta: ScrollDelta::Pixels(point(gpui::px(0.), gpui::px(-down))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn trackpad_deltas_short_of_a_row_scroll_the_rows_once_they_make_one(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    let part = results::ROW_HEIGHT * 0.4;
    swipe_over_the_view(part, cx);
    swipe_over_the_view(part, cx);
    assert_eq!(window_start(&launcher, 12, cx), 0, "0.8 rows move nothing");
    swipe_over_the_view(part, cx);
    assert_eq!(window_start(&launcher, 12, cx), 1, "1.2 rows move one");
}

#[gpui::test]
fn a_fast_swipe_scrolls_the_rows_it_covers(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    swipe_over_the_view(results::ROW_HEIGHT * 3.5, cx);
    assert_eq!(window_start(&launcher, 12, cx), 3);
}

#[gpui::test]
fn the_wheel_scrolls_a_row_per_line(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(12), Some(calculator(1)), cx);
    wheel_over_the_view(3.0, cx);
    assert_eq!(window_start(&launcher, 12, cx), 3);
}

/// Moves the pointer into the strip along the right edge of the rows,
/// where their scrollbar shows.
fn hover_the_scrollbar_strip(cx: &mut VisualTestContext) {
    let rows = cx.debug_bounds("results-rows").expect("the rows are drawn");
    // The first row's height: the selection is on it, so the pointer
    // arriving there moves nothing.
    let strip = point(
        rows.right() - gpui::px(torchsnap_ui::scroll::scrollbar::TRACK_WIDTH / 2.),
        rows.top() + gpui::px(results::ROW_HEIGHT / 2.),
    );
    cx.simulate_mouse_move(strip, None, Modifiers::none());
}

fn scrollbar_thumb(cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
}

#[gpui::test]
fn rows_past_the_page_show_a_scrollbar_while_the_pointer_is_in_the_edge_strip(
    cx: &mut TestAppContext,
) {
    for hides in [false, true] {
        let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(hides);
        let port = Arc::new(InlinePort::default());
        let (_, cx) = answered(&port, rows(12), None, cx);
        assert!(
            scrollbar_thumb(cx).is_none(),
            "no bar at rest, system hiding {hides}"
        );
        hover_the_scrollbar_strip(cx);
        let thumb = scrollbar_thumb(cx).expect("12 rows in a page of 8 need a thumb");
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        assert!(thumb.right() <= card.right(), "{thumb:?} in {card:?}");
    }
}

/// The width of the area of the rows of a launcher whose search answered
/// `count` rows, on a system that hides idle scrollbars or not.
fn rows_width(count: usize, hides: bool, cx: &mut TestAppContext) -> f32 {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(hides);
    let port = Arc::new(InlinePort::default());
    let (_, cx) = answered(&port, rows(count), None, cx);
    let rows = cx.debug_bounds("results-rows").expect("the rows are drawn");
    f32::from(rows.size.width)
}

#[gpui::test]
fn rows_past_the_page_keep_their_width_whatever_the_system_shows(cx: &mut TestAppContext) {
    for hides in [false, true] {
        let whole = rows_width(3, hides, cx);
        assert_eq!(rows_width(12, hides, cx), whole, "system hiding {hides}");
    }
}

/// An inline view of a `div` 100 points high that scrolls twenty rows of
/// 20 points upright.
fn scrolling_inline() -> InlineView {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let rows = (0..20)
        .map(|_| {
            let mut row = DivProps::default();
            row.sizing.size.height = torchsnap_ui_kit::Size::Points(20.0);
            row.sizing.shrink = 0.0;
            Tree::from(row)
        })
        .collect();
    let mut pane = DivProps {
        key: Some("log".into()),
        children: rows,
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Auto,
        },
        ..DivProps::default()
    };
    pane.layout.axis = Axis::Vertical;
    pane.sizing.size.height = torchsnap_ui_kit::Size::Points(100.0);
    let mut view = calculator(1);
    view.content = Tree::from(pane);
    view
}

#[gpui::test]
fn a_scrolling_div_of_an_inline_view_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let port = Arc::new(InlinePort::default());
    let (_, cx) = answered(&port, rows(3), Some(scrolling_inline()), cx);
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    assert!(cx.debug_bounds("log").is_some(), "the inline view is drawn");
    assert!(scrollbar_thumb(cx).is_none());
}

#[gpui::test]
fn rows_that_fit_show_no_scrollbar(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_, cx) = answered(&port, rows(3), None, cx);
    assert!(
        cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
            .is_none()
    );
}

#[gpui::test]
fn dragging_the_scrollbar_scrolls_the_rows_and_the_selection_with_them(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(&port, rows(24), None, cx);
    let page = page_of(&launcher, cx);
    hover_the_scrollbar_strip(cx);
    let thumb = scrollbar_thumb(cx).expect("24 rows need a thumb");
    let grab = thumb.center();
    // Down to the end of the track: the last page.
    let to = point(grab.x, grab.y + gpui::px(10_000.));
    cx.simulate_mouse_down(grab, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(window_start(&launcher, 24, cx), 24 - page);
    // As with the wheel, the selection keeps its place in the window.
    assert_eq!(selection(&launcher, cx), Some(24 - page));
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
            Slot::Primary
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
    let footer = launcher.read_with(cx, |launcher, _| {
        launcher.footer_state(gpui::OperatingSystem::Mac)
    });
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
        ("enter", Slot::Primary),
        ("cmd-enter", Slot::Secondary),
        ("cmd-c", Slot::Copy),
        ("cmd-shift-r", Slot::Reveal),
        ("cmd-backspace", Slot::Delete),
        ("cmd-,", Slot::OpenSettings),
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
        Some(answer("result", 1, &[Slot::Primary])),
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
            ("copyable".to_owned(), Slot::Copy),
            ("copyable".to_owned(), Slot::Primary)
        ]
    );
}

#[gpui::test]
fn the_footer_names_the_views_actions_while_it_is_selected(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let view = calculator(1);
    let (launcher, cx) = answered(&port, rows(1), Some(view.clone()), cx);

    let footer = launcher.read_with(cx, |launcher, _| {
        launcher.footer_state(gpui::OperatingSystem::Mac)
    });

    assert_eq!(
        footer,
        FooterState::for_entry(&view.actions, &view.title, gpui::OperatingSystem::Mac)
    );
}

#[gpui::test]
fn a_failing_view_action_names_the_view_in_the_footer(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(
        &port,
        rows(1),
        Some(answer("failing", 1, &[Slot::Primary])),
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
        Some(answer("opening", 1, &[Slot::Primary])),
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
            owner: gid("calculator"),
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
    next.content = value("5", "2+3");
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
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(rows(12)),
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
fn drawn_frame(content: Tree, cx: &mut TestAppContext) -> f32 {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[Slot::Primary]);
    view.content = content;
    let (_launcher, cx) = answered(&port, Vec::new(), Some(view), cx);
    frame_height(cx)
}

const LONG: &str = "The quick brown fox jumps over the lazy dog, again and again, \
    while the launcher keeps its frame and wraps the words into as many lines as \
    the width allows, until the frame reaches its tallest and clips the rest of \
    this sentence, which goes on for a while longer than any frame could hold.";

#[gpui::test]
fn a_short_view_is_as_tall_as_the_smallest_frame(cx: &mut TestAppContext) {
    assert_eq!(drawn_frame(text("4"), cx), 56.0);
}

#[gpui::test]
fn a_tall_view_is_clipped_at_the_tallest_frame(cx: &mut TestAppContext) {
    let display = |content: &str| text_in(content, TextSize::ThreeXl, Color::Text);
    let tall = column(
        vec![
            display("one"),
            display("two"),
            display("three"),
            display("four"),
        ],
        4.0,
        Align::Start,
    );
    assert_eq!(drawn_frame(tall, cx), 140.0);
}

#[gpui::test]
fn a_long_text_wraps_into_a_taller_frame(cx: &mut TestAppContext) {
    let short = drawn_frame(text("A short line"), cx);
    let long = drawn_frame(text(LONG), cx);
    assert!(long > short, "{long} is not taller than {short}");
}

#[gpui::test]
fn max_lines_keeps_a_long_text_to_its_lines(cx: &mut TestAppContext) {
    let one_line = drawn_frame(max_lines(LONG, 1), cx);
    assert_eq!(one_line, 56.0);
}

#[gpui::test]
fn the_launcher_measures_the_frame_it_drew(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[Slot::Primary]);
    view.content = text(LONG);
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

/// The frame's and its content's bounds for a view of `content`, which
/// the view holds in a column keyed `content` to find it by.
fn frame_and_content(
    content: Tree,
    cx: &mut TestAppContext,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let port = Arc::new(InlinePort::default());
    let mut view = answer("result", 1, &[Slot::Primary]);
    let mut holder = column(vec![content], 0.0, Align::Stretch);
    if let Primitive::Div(holder) = &mut holder {
        holder.key = Some("content".into());
    }
    view.content = holder;
    let (_launcher, cx) = answered(&port, Vec::new(), Some(view), cx);
    cx.run_until_parked();
    (
        cx.debug_bounds(FRAME_ID).expect("the frame is drawn"),
        cx.debug_bounds("content").expect("the content is drawn"),
    )
}

/// The selected view fills its whole frame with the selection; once a row
/// takes the selection, the frame draws none.
#[gpui::test]
fn the_selected_view_fills_its_frame_with_the_selection(cx: &mut TestAppContext) {
    let port = Arc::new(InlinePort::default());
    let (_launcher, cx) = answered(&port, rows(2), Some(calculator(1)), cx);
    cx.run_until_parked();
    let frame = cx.debug_bounds(FRAME_ID).expect("the view is drawn");
    let fills_frame = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let selection = torchsnap_ui::theme::palette(cx).selection;
            let scale = window.scale_factor();
            torchsnap_ui::test_support::quads::painted_quads(window)
                .iter()
                .any(|quad| {
                    quad.background.as_solid() == Some(selection)
                        && (quad.bounds.origin.y.0 / scale - f32::from(frame.origin.y)).abs() < 0.5
                        && (quad.bounds.size.height.0 / scale - f32::from(frame.size.height)).abs()
                            < 0.5
                })
        })
    };
    assert!(fills_frame(cx), "the selected view draws its selection");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert!(!fills_frame(cx), "a row has the selection");
}

#[gpui::test]
fn a_stretched_stack_draws_with_the_height_of_its_children(cx: &mut TestAppContext) {
    let stretched = column(vec![text("4"), text("2+2")], 4.0, Align::Stretch);
    let (_, content) = frame_and_content(stretched, cx);
    let line = f32::from(
        torchsnap_ui::theme::Metrics::standard()
            .text_base
            .line_height,
    );
    assert_eq!(f32::from(content.size.height), 2.0 * line + 4.0);
}

#[gpui::test]
fn a_clipped_view_keeps_its_beginning_and_loses_its_end(cx: &mut TestAppContext) {
    let title = text_in(&format!("{LONG} {LONG}"), TextSize::Lg, Color::Text);
    let (frame, content) = frame_and_content(title, cx);
    assert!(
        content.size.height > frame.size.height,
        "the content of {:?} overflows the frame of {:?}",
        content.size.height,
        frame.size.height
    );
    // The frame's padding above its content.
    assert_eq!(f32::from(content.origin.y - frame.origin.y), 12.0);
}

#[gpui::test]
fn a_view_below_the_smallest_frame_sits_in_its_middle(cx: &mut TestAppContext) {
    let (frame, content) = frame_and_content(text_in("4", TextSize::Sm, Color::TextSecondary), cx);
    let above = f32::from(content.origin.y - frame.origin.y);
    let below = f32::from(frame.bottom() - content.bottom());
    assert!((above - below).abs() < 1.0, "{above} above, {below} below");
    assert!(above > 12.0, "more than the frame's padding");
}

// =========================================================
// A view that changes under the selection
// =========================================================

/// The calculator's view answered again by a refresh, with `title`.
fn refreshed(serial: u64, title: &str) -> InlineView {
    let mut view = calculator(serial);
    view.title = title.into();
    view.content = value(title, "2+2");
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
            Slot::Primary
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
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(rows(2)),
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

    assert_eq!(port.rows_run(), [("row00".to_owned(), Slot::Primary)]);
}

// =========================================================
// A note about a refused view
// =========================================================

fn note(text: &str) -> SearchMessage {
    SearchMessage::Note {
        gadget: gid("calculator"),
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
        gadget_id: gid("calculator"),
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
    let view = picture_inline(png);
    let (launcher, cx) = answered(&port, rows(3), Some(view.clone()), cx);

    // The first frame measures the picture's box, the next asks for its
    // decode, and the decode's end draws it.
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    let scale = cx.update(|window, _| window.scale_factor());
    let decoded = launcher.read_with(cx, |launcher, cx| {
        let requests =
            crate::components::gadget_view::owner::image_requests(&launcher.inline_report, scale);
        let shown = launcher
            .content_images
            .read(cx)
            .shown(&view.owner, &view.images);
        let (path, request) = requests
            .iter()
            .find(|(path, _)| path.ends_with("/pic/#0"))
            .expect("the picture was drawn")
            .clone();
        let pictures = crate::components::gadget_view::owner::FramePictures::new(requests, shown);
        (path.clone(), pictures.get(&path, &request.source))
    });
    assert!(
        matches!(decoded.1, torchsnap_ui::primitive::Picture::Ready(_)),
        "the picture at {} is decoded for the box it is drawn in: {:?}",
        decoded.0,
        decoded.1
    );
    assert!(cx.debug_bounds("markdown-paragraph").is_some());
}

/// An 8 by 8 picture of one `colour`, as PNG bytes: square, unlike the
/// 80 by 60 point cells that show it, so a decoded picture that grew its
/// cell would change the box it is decoded for in every frame.
fn png_of(colour: [u8; 4]) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba(colour)))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    png
}

/// The package pictures `files` in unkeyed 80 by 60 point cells, one above
/// the other, so each cell's path is its position.
fn pictures_inline(files: &[&str], images: &[(&str, &[u8])]) -> InlineView {
    use torchsnap_ui_kit::primitives::Sizing;
    use torchsnap_ui_kit::{Dimensions, Size};

    let mut view = answer("pictures", 1, &[Slot::Primary]);
    let cell = |file: &str| {
        Tree::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(80.0),
                    height: Size::Points(60.0),
                },
                ..Sizing::default()
            },
            children: vec![Tree::from(ImageProps {
                source: ImageSource::Asset(file.into()),
                alt: Alt::Text(torchsnap_ui_kit::text::Line::sanitized("A picture")),
                fit: Default::default(),
            })],
            ..DivProps::default()
        })
    };
    view.content = column(
        files.iter().map(|file| cell(file)).collect(),
        4.0,
        Align::Start,
    );
    view.images = Arc::new(
        images
            .iter()
            .map(|(file, bytes)| {
                (
                    ImageSource::Asset((*file).into()),
                    crate::ports::launcher::Picture::Held(Arc::from(*bytes)),
                )
            })
            .collect(),
    );
    view
}

/// As a view's owner does, the inline view's owner hands out the new
/// source's decode in the first frame of a view whose cell shows another
/// picture than the frame before.
#[gpui::test]
fn an_inline_cell_swapped_to_another_decoded_picture_draws_it_in_the_frame_of_the_swap(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui::primitive::{Picture, TreeOwner as _};

    let (red, blue) = (png_of([255, 0, 0, 255]), png_of([0, 0, 255, 255]));
    let images: [(&str, &[u8]); 2] = [("a.png", &red), ("b.png", &blue)];
    let port = Arc::new(InlinePort::default());
    let view = pictures_inline(&["a.png", "b.png"], &images);
    let (launcher, cx) = answered(&port, rows(3), Some(view), cx);
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();

    // The new view brings its bytes in new buffers, as a gadget's answer
    // does.
    let swapped = pictures_inline(&["b.png"], &images);
    let drawn = launcher.update_in(cx, |launcher, window, cx| {
        let shown = launcher.inline.as_ref().expect("the view shows");
        let requests = crate::components::gadget_view::owner::image_requests(
            &launcher.inline_report,
            window.scale_factor(),
        );
        let held = launcher
            .content_images
            .read(cx)
            .shown(&shown.view.owner, &shown.view.images);
        let [(first, _), (_, b)] = &requests[..] else {
            panic!("two pictures drawn: {requests:?}");
        };
        let decoded = match held.get(b) {
            Some(crate::components::gadget_view::owner::ShownImage::Ready(picture)) => {
                Arc::clone(picture)
            }
            _ => panic!("b is decoded"),
        };
        let swapped = ShownInline {
            tree: Arc::new(crate::windows::launcher::components::inline_view::tree(
                &swapped,
            )),
            icons: Arc::default(),
            view: Arc::new(swapped),
            stale: false,
        };
        let owner = launcher.inline_owner(&swapped, false, window, cx);
        let drawn = owner.image(first, &ImageSource::Asset("b.png".into()));
        (drawn, decoded, format!("{requests:?}"))
    });
    let (drawn, decoded, requests) = drawn;
    assert!(
        matches!(&drawn, Picture::Ready(picture) if Arc::ptr_eq(picture, &decoded)),
        "the first cell draws b's decode, not a's: {drawn:?}, drawn before: {requests}"
    );
}

/// A gadget that answers the next search with the same pictures sends a
/// new inline view, whose bytes come in new buffers. Its first
/// frame draws the pictures the launcher decoded for the view before.
#[gpui::test]
fn an_unchanged_picture_of_a_new_inline_view_draws_in_its_first_frame(cx: &mut TestAppContext) {
    use torchsnap_ui::primitive::{Picture, TreeOwner as _};

    let red = png_of([255, 0, 0, 255]);
    let images: [(&str, &[u8]); 1] = [("a.png", &red)];
    let port = Arc::new(InlinePort::default());
    let (launcher, cx) = answered(
        &port,
        rows(3),
        Some(pictures_inline(&["a.png"], &images)),
        cx,
    );
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();

    let again = pictures_inline(&["a.png"], &images);
    let (drawn, decoded) = launcher.update_in(cx, |launcher, window, cx| {
        let shown = launcher.inline.as_ref().expect("the view shows");
        assert!(
            !Arc::ptr_eq(
                shown.view.images[&ImageSource::Asset("a.png".into())]
                    .held()
                    .expect("held bytes"),
                again.images[&ImageSource::Asset("a.png".into())]
                    .held()
                    .expect("held bytes")
            ),
            "the new view's bytes are in a new buffer"
        );
        let requests = crate::components::gadget_view::owner::image_requests(
            &launcher.inline_report,
            window.scale_factor(),
        );
        let held = launcher
            .content_images
            .read(cx)
            .shown(&shown.view.owner, &shown.view.images);
        let [(path, a)] = &requests[..] else {
            panic!("one picture drawn: {requests:?}");
        };
        let decoded = match held.get(a) {
            Some(crate::components::gadget_view::owner::ShownImage::Ready(picture)) => {
                Arc::clone(picture)
            }
            _ => panic!("a is decoded"),
        };
        let again = ShownInline {
            tree: Arc::new(crate::windows::launcher::components::inline_view::tree(
                &again,
            )),
            icons: Arc::default(),
            view: Arc::new(again),
            stale: false,
        };
        let owner = launcher.inline_owner(&again, false, window, cx);
        (
            owner.image(path, &ImageSource::Asset("a.png".into())),
            decoded,
        )
    });
    assert!(
        matches!(&drawn, Picture::Ready(picture) if Arc::ptr_eq(picture, &decoded)),
        "the first frame draws the picture decoded before: {drawn:?}"
    );
}
