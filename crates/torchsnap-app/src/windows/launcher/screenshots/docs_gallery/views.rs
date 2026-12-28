// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The views of the gadgets: the Calculator's history, the Emoji Picker's
//! grid and the clipboard history.
//!
//! The picture runs the launcher over a real gadget host, as the rows do,
//! and the window opens the view itself: it routes the typed prefix, or
//! takes the view a shortcut asks for, and the gadget sends the tree. What
//! a gadget holds before the view opens (a history) is written through the
//! gadget's own paths where there are any, so the tree is the one the gadget
//! builds from its own data.

use std::io::Cursor;
use std::time::{Duration, Instant};

use super::native_rows::{self, NativeLauncher};
use super::rows::{LauncherCapture, card_picture, launcher_capture};
use super::system_fixture::{SystemFixture, SystemSource};
use super::*;
use crate::test_support::builtin_launcher::{Native, Setup};
use crate::test_support::screenshots::write_site;
use crate::test_support::wasm_gadgets::{Edge, WasmGadget};
use torchsnap_builtin_gadgets::clipboard::SeededEntry;
use torchsnap_gadget_services::host_api::clipboard::ClipContent;

/// How the picture's view opens.
pub(super) enum Opening {
    /// The user typed the view's prefix, as the query says.
    Prefix,
    /// The view of a gadget that holds no prefix opens by a shortcut or
    /// from a row.
    Shortcut {
        gadget: &'static str,
        view: &'static str,
    },
}

/// What the gallery shows of a gadget's view.
pub(super) struct ViewScene {
    /// The file stem of the pictures, as the docs site names them.
    pub name: &'static str,
    /// What the user typed. It stands in the search field.
    pub query: &'static str,
    pub opening: Opening,
    /// What the launcher runs.
    pub setup: fn() -> Result<Setup, String>,
    /// Takes the gadgets' data to what the picture shows, once they run.
    pub seed: fn(&NativeLauncher) -> Result<(), String>,
    /// How the selection moves from where the view puts it: a step and how
    /// often to take it.
    pub moves: &'static [(ViewSelectionMove, usize)],
    /// Which Snappy stands on the card, and how.
    pub figure: FigureSpec,
}

/// How long the gallery waits for a view's tree to arrive and settle.
const TREE_TIMEOUT: Duration = Duration::from_secs(60);

/// How many polls in a row the tree must stay the same before it is the one
/// the picture shows. A gadget may follow its first tree with others, such
/// as the history it reads after the view opened.
const STABLE_POLLS: u32 = 8;

/// How often the window is drawn and the tree looked at.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

// =========================================================
// The scenes
// =========================================================

pub(super) const GADGET_CALCULATOR: ViewScene = ViewScene {
    name: "gadget-calculator",
    query: "=42+23",
    opening: Opening::Prefix,
    setup: calculator_setup,
    seed: seed_calculator_history,
    moves: &[],
    figure: FigureSpec::DEFAULT,
};

pub(super) const GADGET_EMOJI_PICKER: ViewScene = ViewScene {
    name: "gadget-emoji-picker",
    query: ":",
    opening: Opening::Prefix,
    setup: emoji_picker_setup,
    seed: |_| Ok(()),
    moves: &[],
    figure: FigureSpec::DEFAULT,
};

/// The month of the day the picture is rendered on, as the gadget reads
/// the host's clock.
pub(super) const GADGET_CALENDAR: ViewScene = ViewScene {
    name: "gadget-calendar",
    query: "cal ",
    opening: Opening::Prefix,
    setup: calendar_setup,
    seed: |_| Ok(()),
    moves: &[],
    figure: FigureSpec::DEFAULT,
};

pub(super) const GADGET_CLIPBOARD_MANAGER: ViewScene = ViewScene {
    name: "gadget-clipboard-manager",
    query: "",
    opening: Opening::Shortcut {
        gadget: "app-torchsnap-clipboard-manager",
        view: "history",
    },
    setup: clipboard_setup,
    seed: |_| Ok(()),
    moves: &[(ViewSelectionMove::Next, 4)],
    figure: FigureSpec::DEFAULT,
};

/// The Emoji Picker for `:happy`, with the dinosaur on it, for the
/// showcase picture in `assets/showcase/`. Every emoji it shows has a
/// glyph in Apple Color Emoji on macOS 27.
pub(super) const SHOWCASE_EMOJI_PICKER: ViewScene = ViewScene {
    name: "showcase-emoji-picker",
    query: ":happy",
    figure: FigureSpec::new("dino-kigurumi", MascotMode::Center),
    ..GADGET_EMOJI_PICKER
};

// =========================================================
// The view's height (ADR 49)
// =========================================================
//
// No docs pictures: they show how tall the card is for a view shorter than
// the area, for one that takes the whole area, and before a view's first
// tree, and land in the gallery directory itself.

/// The Emoji Picker on a query with a few matches: fewer rows than the six
/// of the whole area. The picker matches the letters in order, so a short
/// query such as `wave` matches hundreds.
pub(super) const VIEW_HEIGHT_EMOJI_FEW: ViewScene = ViewScene {
    name: "view-height-emoji-few",
    query: ":hibiscus",
    ..GADGET_EMOJI_PICKER
};

/// The Calculator with a result and no history: a card of one row.
pub(super) const VIEW_HEIGHT_CALCULATOR_FRESH: ViewScene = ViewScene {
    name: "view-height-calculator-fresh",
    query: "=2^32-1",
    seed: |_| Ok(()),
    ..GADGET_CALCULATOR
};

/// The clipboard history with three entries, whose root asks for the
/// whole area.
pub(super) const VIEW_HEIGHT_CLIPBOARD_SHORT: ViewScene = ViewScene {
    name: "view-height-clipboard-short",
    setup: short_clipboard_setup,
    moves: &[],
    ..GADGET_CLIPBOARD_MANAGER
};

fn short_clipboard_setup() -> Result<Setup, String> {
    let mut history = clipboard_history();
    history.truncate(3);
    Ok(Setup {
        native: Native::SeededClipboard(history),
        ..Setup::native()
    })
}

pub(super) fn calculator_setup() -> Result<Setup, String> {
    Ok(Setup {
        native: Native::None,
        wasm: vec![WasmGadget::bundled("app-torchsnap-calculator", Edge::Host)?],
        ..Setup::native()
    })
}

pub(super) fn emoji_picker_setup() -> Result<Setup, String> {
    Ok(Setup {
        native: Native::None,
        wasm: vec![WasmGadget::bundled(
            "app-torchsnap-emoji-picker",
            Edge::Host,
        )?],
        ..Setup::native()
    })
}

pub(super) fn calendar_setup() -> Result<Setup, String> {
    Ok(Setup {
        native: Native::None,
        wasm: vec![WasmGadget::bundled("app-torchsnap-calendar", Edge::Host)?],
        ..Setup::native()
    })
}

fn clipboard_setup() -> Result<Setup, String> {
    Ok(Setup {
        native: Native::SeededClipboard(clipboard_history()),
        ..Setup::native()
    })
}

// =========================================================
// What the gadgets hold
// =========================================================

/// What the user calculated before, and how many minutes ago. The view lists
/// the history that matches what is typed, best match first, so the picture
/// of `=42+23` shows earlier sums that contain it, in the order the view
/// ranks them. The ages grow along that order and stay within the half hour
/// that lists as minutes: a time further back reads as "yesterday" when the
/// picture is rendered shortly after midnight.
pub(super) const CALCULATOR_HISTORY: [(&str, u32); 5] = [
    ("42+23*2", 1),
    ("42+23+8", 4),
    ("420+23", 9),
    ("(42+23)/5", 17),
    ("142+23", 26),
];

/// Calculates each expression of the history through the launcher, which
/// copies the result and has the gadget record it, as when the user presses
/// Enter on it. The gadget stamps a record with the moment it makes it, so
/// each is dated back to the age it has in the list.
fn seed_calculator_history(gadgets: &NativeLauncher) -> Result<(), String> {
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    for (expression, _) in CALCULATOR_HISTORY.iter().rev() {
        let answer = gadgets.search_until(expression, |messages| {
            messages
                .iter()
                .any(|message| matches!(message, SearchMessage::Inline(Some(_))))
        })?;
        let Some(inline) = answer.iter().find_map(|message| match message {
            SearchMessage::Inline(Some(inline)) => Some(inline),
            _ => None,
        }) else {
            return Err(format!("the calculator offered no result for {expression}"));
        };
        gadgets
            .launcher
            .execute_inline(
                &inline.owner,
                &inline.key,
                inline.serial,
                Slot::Primary,
                stamp,
            )
            .map_err(|error| format!("copy the result of {expression}: {error}"))?;
    }

    let calculator = WasmGadget::bundled("app-torchsnap-calculator", Edge::Host)?;
    let database = calculator
        .database(gadgets.workspace())
        .map_err(|error| format!("{error:#}"))?;
    for (expression, minutes_ago) in CALCULATOR_HISTORY {
        let dated = database
            .execute(
                "UPDATE calc_history
                 SET computed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2)
                 WHERE expression = ?1",
                &[expression.into(), format!("-{minutes_ago} minutes").into()],
            )
            .map_err(|error| format!("date {expression} back: {error:#}"))?;
        if dated != 1 {
            return Err(format!(
                "the calculator's history holds {dated} records of {expression}, not one: its \
                 copy no longer records the result"
            ));
        }
    }
    Ok(())
}

/// The clipboard history of the picture, newest first, with ages within the
/// half hour that lists as minutes. Everything in it is made up: the texts,
/// the colour, the link to the project's own site and the picture, which is
/// drawn here.
pub(super) fn clipboard_history() -> Vec<SeededEntry> {
    let code = "fn total(prices: &[f64]) -> f64 {\n    prices.iter().sum()\n}";
    let text_entry = |text: &str, minutes_ago: u32| SeededEntry {
        display_text: text.to_owned(),
        contents: vec![ClipContent::Text(text.to_owned())],
        minutes_ago,
    };
    let headline = "Strike a key, light the way.";
    vec![
        text_entry("Lunch moved to Thursday 12:30", 1),
        text_entry("https://torchsnap.app", 3),
        text_entry(code, 6),
        text_entry("#F26B1D", 9),
        SeededEntry {
            display_text: String::new(),
            contents: vec![ClipContent::Image(sunrise_png())],
            minutes_ago: 14,
        },
        // A line copied from a web page carries its markup beside the text.
        SeededEntry {
            display_text: headline.to_owned(),
            contents: vec![
                ClipContent::Text(headline.to_owned()),
                ClipContent::Html(format!("<h1>{headline}</h1>")),
            ],
            minutes_ago: 22,
        },
        text_entry("Pick up the parcel before 17:00", 28),
    ]
}

/// A picture of a sunrise over a hill: a sky that fades from violet to
/// orange, a sun and a dark slope, drawn pixel by pixel.
pub(super) fn sunrise_png() -> Vec<u8> {
    // The pixel grid of the picture, which is not a size on screen.
    const COLUMNS: u32 = 640;
    const ROWS: u32 = 400;
    let image = image::RgbaImage::from_fn(COLUMNS, ROWS, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let slope = 300.0 + 40.0 * (x / 120.0).sin();
        if y > slope {
            return image::Rgba([34, 30, 52, 255]);
        }
        let sun = ((x - 430.0).powi(2) + (y - 250.0).powi(2)).sqrt();
        if sun < 46.0 {
            return image::Rgba([255, 226, 150, 255]);
        }
        let fade = y / slope;
        let channel = |from: f32, to: f32| (from + (to - from) * fade).round() as u8;
        image::Rgba([
            channel(92.0, 244.0),
            channel(70.0, 140.0),
            channel(160.0, 80.0),
            255,
        ])
    });
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("an image in memory encodes as PNG");
    png.into_inner()
}

// =========================================================
// The picture
// =========================================================

/// Writes the pictures of `scene` into the site folder, light and dark. A
/// scene whose gadget has no build, or that does not settle, fails.
pub(super) fn write(scene: &ViewScene) {
    let gadgets = start(scene)
        .unwrap_or_else(|why| panic!("docs gallery: {} cannot be drawn: {why}", scene.name));
    let backend = std::sync::Arc::clone(&gadgets.launcher);
    write_site(scene.name, |appearance| {
        picture(appearance, scene, std::sync::Arc::clone(&backend))
    });
}

/// Writes the pictures of `scene` into the gallery directory itself, light
/// and dark, for a scene that is no picture of the docs site.
pub(super) fn write_in_gallery(scene: &ViewScene) {
    let gadgets = start(scene)
        .unwrap_or_else(|why| panic!("docs gallery: {} cannot be drawn: {why}", scene.name));
    let backend = std::sync::Arc::clone(&gadgets.launcher);
    write_both(&docs_gallery_dir(), scene.name, |appearance| {
        picture(appearance, scene, std::sync::Arc::clone(&backend))
    });
}

/// Writes `name`, the launcher with the view of `scene` open and its first
/// tree still on its way, into the gallery directory, light and dark, past
/// the loading wait, so the placeholder and the busy bar show.
///
/// A gadget answers within a frame or two, too fast to catch. So the view
/// opens and settles as for its picture, and then the launcher is put
/// back into the state it had before the first update: no tree, and the
/// open as the call the view has not answered, which the busy bar goes by.
pub(super) fn write_waiting(scene: &ViewScene, name: &str) {
    let gadgets =
        start(scene).unwrap_or_else(|why| panic!("docs gallery: {name} cannot be drawn: {why}"));
    let backend = std::sync::Arc::clone(&gadgets.launcher);
    write_both(&docs_gallery_dir(), name, |appearance| {
        card_picture(launcher_capture(
            appearance,
            std::sync::Arc::clone(&backend),
            scene.query,
            scene.figure,
            |cx, handle| {
                wait_for_tree(cx, handle, None);
                handle
                    .update(cx, |launcher, _, cx| {
                        let now = cx.background_executor().now();
                        let open = launcher.view.as_mut().expect("the view is open");
                        open.tree = None;
                        open.outstanding = super::super::super::view::Outstanding::opened(now);
                        cx.notify();
                    })
                    .expect("the window is open");
                // The first frame starts the placeholder's loading wait and
                // the second draws it past the wait.
                draw_frames(cx, handle, 1);
                cx.advance_clock(torchsnap_ui::loading::LOADING_DELAY + Duration::from_millis(50));
                draw_frames(cx, handle, 1);
            },
        ))
    });
}

/// The scene's gadgets, running and holding the data the picture shows.
pub(super) fn start(scene: &ViewScene) -> Result<NativeLauncher, String> {
    let source = SystemSource::stand_in(&SystemFixture::EMPTY, Vec::new());
    let gadgets = native_rows::start(&SystemFixture::EMPTY, &source, (scene.setup)()?)?;
    match &scene.opening {
        Opening::Prefix => gadgets.wait_for_view(scene.query)?,
        Opening::Shortcut { gadget, view } => gadgets.wait_for_view_to_open(gadget, view)?,
    }
    (scene.seed)(&gadgets)?;
    Ok(gadgets)
}

/// The launcher on the view `scene` shows.
fn picture(
    appearance: WindowAppearance,
    scene: &ViewScene,
    backend: std::sync::Arc<dyn LauncherPort>,
) -> RgbaImage {
    card_picture(capture_window(appearance, scene, backend))
}

/// The window of [`picture`], uncropped.
pub(super) fn capture_window(
    appearance: WindowAppearance,
    scene: &ViewScene,
    backend: std::sync::Arc<dyn LauncherPort>,
) -> LauncherCapture {
    let (opening, moves) = (&scene.opening, scene.moves);
    let (gadget, view) = match opening {
        Opening::Prefix => (None, None),
        Opening::Shortcut { gadget, view, .. } => (Some(*gadget), Some(*view)),
    };
    // A view that opens by a shortcut leaves the field empty.
    let typed = match opening {
        Opening::Prefix => scene.query,
        Opening::Shortcut { .. } => "",
    };
    launcher_capture(
        appearance,
        backend,
        typed,
        scene.figure,
        move |cx, handle| {
            if let (Some(gadget), Some(view)) = (gadget, view) {
                open_by_shortcut(cx, handle, gadget, view);
            }
            wait_for_tree(cx, handle, None);
            let before_moves = shown_version(cx, handle);
            for &(step, times) in moves {
                for _ in 0..times {
                    handle
                        .update(cx, |_, window, cx| {
                            window.dispatch_action(Box::new(MoveSelection(step)), cx);
                        })
                        .expect("the window is open");
                    draw_frames(cx, handle, 1);
                }
            }
            // Where the selection rests, the view may draw a detail the
            // gadget sends in answer, as a new tree. The launcher tells the
            // view once the selection rested for a moment.
            if !moves.is_empty() {
                cx.advance_clock(super::super::super::view::SELECTION_DELAY);
                draw_frames(cx, handle, 1);
                wait_for_tree(cx, handle, Some(before_moves));
            }
        },
    )
}

/// Opens `view` of `gadget` as a global shortcut asks.
fn open_by_shortcut(
    cx: &mut HeadlessAppContext,
    handle: &WindowHandle<Launcher>,
    gadget: &str,
    view: &str,
) {
    use super::super::super::view_stack::{OpenOrigin, RequestedView};
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    let request = RequestedView {
        gadget: gid(gadget),
        view: view.to_owned(),
        argument: None,
        query: String::new(),
    };
    handle
        .update(cx, |launcher, window, cx| {
            launcher.open_requested_view(request, OpenOrigin::Shortcut, stamp, window, cx);
        })
        .expect("the window is open");
}

/// The version of the tree the window shows.
fn shown_version(cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>) -> u64 {
    version_of(cx, handle).expect("the window shows a tree")
}

fn version_of(cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>) -> Option<u64> {
    handle
        .update(cx, |launcher, _, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.tree.as_ref())
                .map(|(version, _)| *version)
        })
        .expect("the window is open")
}

/// Draws the window until a tree is in that is newer than `after`, if
/// given, and stays the same for [`STABLE_POLLS`] polls. The gadget runs on
/// threads of its own, so its tree arrives some time after the view opened
/// or the selection moved.
#[expect(
    clippy::disallowed_methods,
    reason = "the gallery waits for a gadget that answers on a thread of its own, bounded by TREE_TIMEOUT"
)]
fn wait_for_tree(cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>, after: Option<u64>) {
    let started = Instant::now();
    let mut seen = None;
    let mut stable = 0;
    loop {
        draw_frames(cx, handle, 1);
        let version =
            version_of(cx, handle).filter(|version| after.is_none_or(|after| *version > after));
        if version.is_some() && version == seen {
            stable += 1;
            if stable >= STABLE_POLLS {
                return;
            }
        } else {
            seen = version;
            stable = 0;
        }
        assert!(
            started.elapsed() < TREE_TIMEOUT,
            "the view sent no settled tree within {TREE_TIMEOUT:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}
