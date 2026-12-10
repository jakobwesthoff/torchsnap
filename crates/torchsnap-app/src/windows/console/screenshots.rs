// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the developer console in both appearances, compared with
//! the references in `tests/references/`. The fixture shows what the layout
//! has to hold: every level, a wrapping message, fields of several lengths
//! with a path that has no break point, operations, durations, sources of
//! different length, a selected row and a hovered one, each with its copy
//! icon, and the clock in a fixed zone, so the pictures do not depend on
//! the machine.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use crate::test_support::screenshots::{check_both, references};
use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_base::console::{Level, Origin, Record, ThreadKey, ThreadKind, Value};
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::model::RecordSelectionMove;
use super::{ClockZone, ConsoleWindow};
use crate::ports::console::ConsolePort;
use crate::test_support::console::FakeConsole;
use crate::test_support::gadgets::install_models;

/// One record at `seconds` after the epoch, with the fields and the
/// operation the fixture gives it.
fn record(
    seq: u64,
    seconds: u64,
    level: Level,
    gadget: Option<&str>,
    message: &str,
    fields: &[(&str, &str)],
) -> Arc<Record> {
    let mut record = Record::new(level, Origin::Host, "fixture", message);
    record.seq = seq;
    record.time = UNIX_EPOCH + Duration::from_millis(seconds * 1000 + 123 * seq);
    record.gadget = gadget.map(str::to_owned);
    record.fields = fields
        .iter()
        .map(|(key, value)| ((*key).to_owned(), Value::Text((*value).to_owned())))
        .collect();
    Arc::new(record)
}

fn fixture() -> Vec<Arc<Record>> {
    let long_path = format!(
        "/Users/someone/Library/Application Support/{}",
        "directory/".repeat(30)
    );
    let mut records = vec![
        record(
            1,
            50_400,
            Level::Info,
            None,
            "Torchsnap started",
            &[("version", "0.16.0"), ("profile", "default")],
        ),
        record(
            2,
            50_401,
            Level::Debug,
            Some("calculator"),
            "Loaded gadget",
            &[(
                "path",
                "/Users/someone/Library/Application Support/app.torchsnap/gadgets/calculator.wasm",
            )],
        ),
        record(
            3,
            50_402,
            Level::Warn,
            Some("clipboard"),
            "The clipboard history database is larger than the configured limit, so the oldest entries are removed first",
            &[("limit", "10 MiB"), ("size", "14 MiB")],
        ),
        record(
            4,
            50_403,
            Level::Error,
            Some("emoji-picker"),
            "Could not read the emoji data",
            &[("path", &long_path)],
        ),
        record(
            5,
            50_404,
            Level::Info,
            None,
            "Search finished",
            &[("query", "ca"), ("results", "12")],
        ),
        record(
            6,
            50_405,
            Level::Trace,
            Some("calculator"),
            "Evaluated the expression",
            &[],
        ),
    ];
    // Operations and durations, which sit on the first line after the message.
    records[2] = {
        let mut r = (*records[2]).clone();
        r.op = Some(5);
        Arc::new(r)
    };
    records[4] = {
        let mut r = (*records[4]).clone();
        r.op = Some(7);
        r.duration = Some(Duration::from_millis(120));
        Arc::new(r)
    };
    records[1] = {
        let mut r = (*records[1]).clone();
        r.duration = Some(Duration::from_millis(38));
        Arc::new(r)
    };
    records
}

fn console_image(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene::new(
        size(px(900.), px(600.)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "clipboard", "emoji-picker"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    // The third record: the warning with an operation.
                    console.model.update(cx, |model, cx| {
                        for _ in 0..3 {
                            model.select(RecordSelectionMove::Next, 10, cx);
                        }
                        // The fourth record, under the pointer.
                        model.set_hovered(4, true, cx);
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
    ))
}

#[test]
fn console() {
    check_both("console", console_image);
}

/// The text of the detail named `name` in the fixture.
fn detail_text(name: &str) -> &'static str {
    match name {
        "stack" => {
            "torchsnap::models::gadgets::GadgetsModel::apply\n  at crates/torchsnap-app/src/models/gadgets.rs:212\ntorchsnap::shell::registry::open\n  at crates/torchsnap-app/src/shell/registry.rs:88"
        }
        _ => "GET /search?q=clipboard\nHost: localhost",
    }
}

/// The rows that carry details: an error with a stack chip under the
/// pointer, with its copy button, one with two chips and a field, and a
/// plain one beside them.
fn details_fixture() -> Vec<Arc<Record>> {
    let with_details = |mut record: Record, names: &[&'static str]| {
        record.details = names
            .iter()
            .map(|name| torchsnap_base::console::Detail::text_named(*name, detail_text(name)))
            .collect();
        Arc::new(record)
    };
    vec![
        record(1, 50_400, Level::Info, None, "Torchsnap started", &[]),
        with_details(
            (*record(
                2,
                50_401,
                Level::Error,
                None,
                "RefCell already borrowed",
                &[],
            ))
            .clone(),
            &["stack"],
        ),
        with_details(
            (*record(
                3,
                50_402,
                Level::Warn,
                Some("clipboard"),
                "The clipboard history is larger than the limit",
                &[("size", "14 MiB")],
            ))
            .clone(),
            &["stack", "request"],
        ),
    ]
}

/// The details scene. With `expanded`, the warning's row shows its details
/// and the window is taller to hold them.
fn details_image(appearance: WindowAppearance, expanded: bool) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(details_fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene::new(
        size(px(900.), px(if expanded { 450. } else { 330. })),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["clipboard"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        // The error, selected, and the warning under the pointer.
                        model.select(RecordSelectionMove::Next, 10, cx);
                        model.select(RecordSelectionMove::Next, 10, cx);
                        model.set_hovered(3, true, cx);
                        if expanded {
                            model.toggle_details(3, cx);
                        }
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
    ))
}

#[test]
fn console_details() {
    check_both("console-details", |appearance| {
        details_image(appearance, false)
    });
}

#[test]
fn console_details_expanded() {
    check_both("console-details-expanded", |appearance| {
        details_image(appearance, true)
    });
}

/// Records on both sides of midnight, the first one after it selected, so
/// the picture shows that the divider is no part of the row's fill.
fn midnight_fixture() -> Vec<Arc<Record>> {
    vec![
        record(1, 86_397, Level::Info, None, "Torchsnap started", &[]),
        record(
            2,
            86_399,
            Level::Warn,
            Some("clipboard"),
            "The clipboard history is larger than the limit",
            &[("size", "14 MiB")],
        ),
        record(3, 86_401, Level::Info, None, "Search finished", &[]),
        record(4, 86_402, Level::Debug, None, "Loaded gadget", &[]),
    ]
}

fn midnight_image(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(midnight_fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene::new(
        size(px(900.), px(330.)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["clipboard"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        for _ in 0..3 {
                            model.select(RecordSelectionMove::Next, 10, cx);
                        }
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
    ))
}

#[test]
fn console_midnight() {
    check_both("console-midnight", midnight_image);
}

/// The window at its minimum width with an operation filter and a selected
/// record that has an operation, a thread and details: all twelve hints.
fn narrowed_image(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(
        fixture()
            .into_iter()
            .map(|record| {
                if record.op != Some(5) {
                    return record;
                }
                let mut record = Arc::unwrap_or_clone(record);
                record.threads = vec![ThreadKey::new(ThreadKind::Request, 12)];
                record.details = vec![torchsnap_base::console::Detail::text_named(
                    "request",
                    detail_text("request"),
                )];
                Arc::new(record)
            })
            .collect(),
    );
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene::new(
        size(px(700.), px(500.)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "clipboard", "emoji-picker"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        // The warning with operation 5 is the first record
                        // the filter leaves, and it is the selected one.
                        model.set_operation(Some(5), cx);
                        model.select(RecordSelectionMove::Next, 10, cx);
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
    ))
}

#[test]
fn console_narrowed_light() {
    assert_matches_reference(
        &references(),
        "console-narrowed-light",
        &narrowed_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

/// Records of two threads that interleave (request 12 of the clipboard and
/// session 3 of the calculator), one record in both, and one in neither.
fn threads_fixture() -> Vec<Arc<Record>> {
    let request = ThreadKey::new(ThreadKind::Request, 12);
    let session = ThreadKey::new(ThreadKind::Session, 3);
    let threaded =
        |seq, seconds, level, gadget, message, fields: &[(&str, &str)], threads: &[&ThreadKey]| {
            let mut record =
                Arc::unwrap_or_clone(record(seq, seconds, level, gadget, message, fields));
            record.threads = threads.iter().map(|thread| (*thread).clone()).collect();
            record
        };
    let mut answered = threaded(
        5,
        50_404,
        Level::Warn,
        Some("clipboard"),
        "The request was answered after a long wait",
        &[("status", "200")],
        &[&request, &session],
    );
    answered.duration = Some(Duration::from_millis(4200));
    vec![
        Arc::new(threaded(
            1,
            50_400,
            Level::Info,
            Some("clipboard"),
            "Started the request",
            &[("url", "https://example.org/feed")],
            &[&request],
        )),
        Arc::new(threaded(
            2,
            50_401,
            Level::Info,
            Some("calculator"),
            "Opened the history view",
            &[("view", "history")],
            &[&session],
        )),
        Arc::new(threaded(
            3,
            50_402,
            Level::Debug,
            Some("clipboard"),
            "Waiting for the network",
            &[("timeout", "5 s")],
            &[&request],
        )),
        Arc::new(threaded(
            4,
            50_403,
            Level::Info,
            Some("calculator"),
            "Changed the precision",
            &[],
            &[&session],
        )),
        Arc::new(answered),
        Arc::new(threaded(
            6,
            50_405,
            Level::Info,
            None,
            "Search finished",
            &[("results", "12")],
            &[],
        )),
        Arc::new(threaded(
            7,
            50_406,
            Level::Info,
            Some("calculator"),
            "Closed the history view",
            &[],
            &[&session],
        )),
    ]
}

/// The thread fixture, with the record that is in both threads selected so
/// that the strip offers the thread key. `filter` sets the thread filter,
/// which puts its chip into the toolbar.
fn threads_image(appearance: WindowAppearance, filter: Option<ThreadKey>) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(threads_fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene::new(
        size(px(900.), px(520.)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "clipboard"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        model.set_thread(filter.clone(), cx);
                        // The fifth record is the one in two threads. With
                        // the session filter it is the third row left.
                        let records = if filter.is_some() { 3 } else { 5 };
                        for _ in 0..records {
                            model.select(RecordSelectionMove::Next, 10, cx);
                        }
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
    ))
}

#[test]
fn console_threads() {
    check_both("console-threads", |appearance| {
        threads_image(appearance, None)
    });
}

#[test]
fn console_threads_filtered() {
    check_both("console-threads-filtered", |appearance| {
        threads_image(appearance, Some(ThreadKey::new(ThreadKind::Session, 3)))
    });
}

#[cfg(test)]
mod docs_gallery;
