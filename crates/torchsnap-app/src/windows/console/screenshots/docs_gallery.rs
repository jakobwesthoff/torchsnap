// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Developer Tools picture of the docs site: the console window in a
//! macOS frame with the title bar the system draws for it, light and dark.
//!
//! The records are written for the picture and read like a short session
//! of a person who tries three gadgets: levels from debug to error, a
//! duration and an operation here and there, and two requests that
//! carry a thread. They name no folder of a person and only addresses that
//! exist.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_base::console::{Level, Origin, Record, ThreadKey, ThreadKind};
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;

use super::super::model::RecordSelectionMove;
use super::super::{ClockZone, ConsoleWindow, WINDOW_SIZE};
use super::record;
use crate::ports::console::ConsolePort;
use crate::test_support::console::FakeConsole;
use crate::test_support::docs_window::{TrafficLights, write_framed_samples};
use crate::test_support::gadgets::install_models;

/// The second of the day the session starts at, 12:38:07 in the fixed
/// zone of the pictures.
const START: u64 = 45_487;

/// The record with its optional duration (microseconds), operation and
/// threads.
fn detailed(
    base: Arc<Record>,
    duration_micros: Option<u64>,
    op: Option<u64>,
    threads: &[ThreadKey],
) -> Arc<Record> {
    let mut record = Arc::unwrap_or_clone(base);
    record.duration = duration_micros.map(Duration::from_micros);
    record.op = op;
    record.threads = threads.to_vec();
    Arc::new(record)
}

/// The record as the gadget itself wrote it, which the window marks by
/// leaving out the `host` tag.
fn by_the_gadget(record: Arc<Record>) -> Arc<Record> {
    let mut record = Arc::unwrap_or_clone(record);
    record.origin = Origin::Guest;
    Arc::new(record)
}

/// The session the picture shows, oldest first. Every record is one that
/// Torchsnap or the bundled gadget writes, with its fields and threads.
fn docs_records() -> Vec<Arc<Record>> {
    let request = ThreadKey::new(ThreadKind::Request, 1);
    let timer = ThreadKey::new(ThreadKind::Timer, "retention-cleanup");
    let at = |seq: u64| START + seq / 3;
    vec![
        record(
            1,
            at(1),
            Level::Info,
            None,
            "Started Torchsnap 0.19.0",
            &[("version", "0.19.0"), ("os", "macos"), ("arch", "aarch64")],
        ),
        detailed(
            record(
                2,
                at(2),
                Level::Info,
                Some("calculator"),
                "Enabled the gadget",
                &[],
            ),
            Some(3_200),
            Some(1),
            &[],
        ),
        detailed(
            record(
                3,
                at(3),
                Level::Info,
                Some("bangs"),
                "Enabled the gadget",
                &[],
            ),
            Some(193_900),
            Some(2),
            &[],
        ),
        detailed(
            record(
                4,
                at(4),
                Level::Debug,
                Some("bangs"),
                "Received status 503 for GET https://duckduckgo.com/bang.js",
                &[
                    ("method", "GET"),
                    ("url", "https://duckduckgo.com/bang.js"),
                    ("status", "503"),
                    ("took", "212.0 ms"),
                ],
            ),
            None,
            Some(2),
            std::slice::from_ref(&request),
        ),
        detailed(
            by_the_gadget(record(
                5,
                at(5),
                Level::Warn,
                Some("bangs"),
                "Could not refresh the bang database: DuckDuckGo returned HTTP 503",
                &[("reason", "DuckDuckGo returned HTTP 503")],
            )),
            None,
            Some(3),
            &[],
        ),
        detailed(
            record(
                6,
                at(6),
                Level::Debug,
                Some("bangs"),
                "Handled the answer to a request",
                &[("events", "completed")],
            ),
            Some(1_400),
            Some(3),
            &[request],
        ),
        detailed(
            by_the_gadget(record(
                7,
                at(7),
                Level::Debug,
                Some("calculator"),
                "Deleted 612 entries older than 30 days",
                &[("entries", "612"), ("days", "30")],
            )),
            None,
            Some(4),
            &[],
        ),
        detailed(
            by_the_gadget(record(
                8,
                at(8),
                Level::Error,
                Some("calculator"),
                "Could not clean up the history: vacuum: database or disk is full",
                &[("reason", "vacuum: database or disk is full")],
            )),
            None,
            Some(4),
            &[],
        ),
        detailed(
            record(
                9,
                at(9),
                Level::Debug,
                Some("calculator"),
                "Handled the timer retention-cleanup",
                &[("events", "tick retention-cleanup")],
            ),
            Some(48_000),
            Some(4),
            &[timer],
        ),
        record(
            10,
            at(10),
            Level::Debug,
            Some("open-url"),
            "Ran the entry torchsnap.app",
            &[("entry", "torchsnap.app"), ("slot", "Primary")],
        ),
    ]
}

/// The console window with `docs_records`, the warning selected.
fn console_picture(appearance: WindowAppearance) -> RgbaImage {
    let fake = FakeConsole::new();
    fake.hold(docs_records());
    let port: Arc<dyn ConsolePort> = fake;
    let build_port = port.clone();
    let (width, height) = WINDOW_SIZE;
    capture(Scene::new(
        size(px(width), px(height)),
        appearance,
        |cx: &mut App| {
            crate::test_support::app::on_test_executor(cx);
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(jiff::tz::Offset::UTC));
            crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "bangs", "open-url"], cx);
            let loaded = crate::app::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        for _ in 0..5 {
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
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_site_devtools_console() {
    write_framed_samples(
        &crate::test_support::screenshots::site_dir(
            &crate::test_support::screenshots::docs_gallery_dir(),
        ),
        "devtools-console",
        TrafficLights::standard(),
        console_picture,
    );
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;
