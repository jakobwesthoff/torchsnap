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

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_core::console::{Level, Origin, Record, Value};
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::model::Step;
use super::{ClockZone, ConsoleWindow};
use crate::ports::console::ConsolePort;
use crate::test_support::console::FakeConsole;
use crate::test_support::gadgets::install_models;

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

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
    capture(Scene {
        size: size(px(900.), px(600.)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings());
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "clipboard", "emoji-picker"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    // The third record: the warning with an operation.
                    console.model.update(cx, |model, cx| {
                        for _ in 0..3 {
                            model.select(Step::Next, 10, cx);
                        }
                        // The fourth record, under the pointer.
                        model.set_hovered(4, true, cx);
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
        view: std::marker::PhantomData,
    })
}

#[test]
fn console_light() {
    assert_matches_reference(
        &references(),
        "console-light",
        &console_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn console_dark() {
    assert_matches_reference(
        &references(),
        "console-dark",
        &console_image(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

/// The rows that carry details: an error with a stack chip under the
/// pointer, with its copy button, one with two chips and a field, and a
/// plain one beside them.
fn details_fixture() -> Vec<Arc<Record>> {
    let with_details = |mut record: Record, names: &[&'static str]| {
        record.details = names
            .iter()
            .map(|name| torchsnap_core::console::Detail::text_named(*name, "text"))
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

fn details_image(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(details_fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene {
        size: size(px(900.), px(330.)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings());
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["clipboard"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        // The error, selected, and the warning under the pointer.
                        model.select(Step::Next, 10, cx);
                        model.select(Step::Next, 10, cx);
                        model.set_hovered(3, true, cx);
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
        view: std::marker::PhantomData,
    })
}

#[test]
fn console_details_light() {
    assert_matches_reference(
        &references(),
        "console-details-light",
        &details_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn console_details_dark() {
    assert_matches_reference(
        &references(),
        "console-details-dark",
        &details_image(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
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
    capture(Scene {
        size: size(px(900.), px(330.)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings());
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["clipboard"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        for _ in 0..3 {
                            model.select(Step::Next, 10, cx);
                        }
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
        view: std::marker::PhantomData,
    })
}

#[test]
fn console_midnight_light() {
    assert_matches_reference(
        &references(),
        "console-midnight-light",
        &midnight_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn console_midnight_dark() {
    assert_matches_reference(
        &references(),
        "console-midnight-dark",
        &midnight_image(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

/// The window at its minimum width with an operation filter and a selected
/// record that has an operation: all ten hints of the strip, on three
/// lines.
fn narrowed_image(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(fixture());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    capture(Scene {
        size: size(px(700.), px(500.)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings());
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "clipboard", "emoji-picker"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        // The warning with operation 5 is the first record
                        // the filter leaves, and it is the selected one.
                        model.set_operation(Some(5), cx);
                        model.select(Step::Next, 10, cx);
                    });
                })
                .expect("the window is open");
            cx.run_until_parked();
            drop(port);
        },
        view: std::marker::PhantomData,
    })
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
