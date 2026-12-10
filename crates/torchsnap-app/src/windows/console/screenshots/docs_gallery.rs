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
use crate::shell::spec::WindowId;
use crate::test_support::console::FakeConsole;
use crate::test_support::docs_window::{TrafficLights, with_title_bar, write_framed_samples};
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

/// The session the picture shows, oldest first.
fn docs_records() -> Vec<Arc<Record>> {
    let request = ThreadKey::new(ThreadKind::Request, 12);
    let session = ThreadKey::new(ThreadKind::Session, 3);
    let at = |seq: u64| START + seq / 3;
    vec![
        record(
            1,
            at(1),
            Level::Info,
            None,
            "Torchsnap started",
            &[("version", "0.17.0"), ("profile", "default")],
        ),
        by_the_gadget(record(
            2,
            at(2),
            Level::Info,
            Some("calculator"),
            "Calculator enabled",
            &[],
        )),
        detailed(
            record(
                3,
                at(3),
                Level::Debug,
                Some("calculator"),
                "Evaluated the expression",
                &[("expression", "42+23"), ("result", "65")],
            ),
            Some(180),
            Some(4),
            std::slice::from_ref(&session),
        ),
        detailed(
            record(
                4,
                at(4),
                Level::Debug,
                Some("calculator"),
                "Saved the history entry",
                &[("entries", "128")],
            ),
            Some(9_400),
            Some(4),
            &[session],
        ),
        detailed(
            by_the_gadget(record(
                5,
                at(5),
                Level::Info,
                Some("bangs"),
                "Bangs enabled (imported the bundled bang list)",
                &[("bangs", "14215")],
            )),
            Some(193_900),
            Some(5),
            &[],
        ),
        detailed(
            record(
                6,
                at(6),
                Level::Debug,
                Some("open-url"),
                "Fetched the page title",
                &[("url", "https://torchsnap.app"), ("title", "Torchsnap")],
            ),
            Some(212_000),
            Some(7),
            std::slice::from_ref(&request),
        ),
        detailed(
            record(
                7,
                at(7),
                Level::Warn,
                Some("open-url"),
                "The favicon is larger than the 64 KiB limit, so it was not stored",
                &[("url", "https://torchsnap.app"), ("size", "71 KiB")],
            ),
            None,
            Some(7),
            &[request],
        ),
        detailed(
            record(
                8,
                at(8),
                Level::Info,
                None,
                "Search finished",
                &[("query", "ca"), ("results", "12")],
            ),
            Some(38_000),
            Some(9),
            &[],
        ),
        detailed(
            record(
                9,
                at(9),
                Level::Error,
                Some("bangs"),
                "Could not download the bang list",
                &[
                    ("url", "https://duckduckgo.com/bang.js"),
                    ("error", "connection timed out"),
                ],
            ),
            Some(5_002_000),
            Some(11),
            &[],
        ),
        by_the_gadget(record(
            10,
            at(10),
            Level::Info,
            Some("bangs"),
            "Kept the bundled bang list",
            &[("bangs", "14215")],
        )),
        detailed(
            record(
                11,
                at(11),
                Level::Debug,
                Some("calculator"),
                "Evaluated the expression",
                &[("expression", "sqrt(2)"), ("result", "1.41421356")],
            ),
            Some(120),
            Some(12),
            &[],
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
            Theme::set_reduce_motion(true, cx);
            cx.set_global(ClockZone::Fixed(
                chrono::FixedOffset::east_opt(0).expect("zero is an offset"),
            ));
            cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = install_models(&["calculator", "bangs", "open-url"], cx);
            let loaded = crate::app_state::models(cx).gadgets;
            drop(gadgets);
            cx.new(|cx| ConsoleWindow::with_port(build_port, loaded, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<ConsoleWindow>| {
            cx.run_until_parked();
            handle
                .update(cx, |console, _, cx| {
                    console.model.update(cx, |model, cx| {
                        for _ in 0..7 {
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
        |appearance| {
            let window = console_picture(appearance);
            with_title_bar(&window, WindowId::Console.title(), appearance)
        },
    );
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;
