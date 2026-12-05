// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the launcher in both appearances, compared with the
//! references in `tests/references/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use torchsnap_gadget_ui::ui::layout::ROW_HEIGHT;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::session::LauncherWindow;
use super::{Launcher, WINDOW_WIDTH, unplaced_window_height};
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, InlineView, LauncherPort, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry,
};
use crate::shared::launcher_parts::slots::ALL_SLOTS;
use crate::test_support::settings::{
    MakeSettings, run_held_writes, settings_model, settings_model_held,
};
use torchsnap_gadget_ui_host::ValidateView as _;

/// Answers every query with the same fixed entries.
struct FixtureBackend(Vec<SourcedEntry>);

impl LauncherPort for FixtureBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Results {
            source: "fixture".into(),
            entries: self.0.clone(),
        });
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        _: &str,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &str,
        _: &str,
        _: u64,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A fixture port opens no view.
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

/// Answers every query with the same rows and the same inline view.
struct InlineFixtureBackend {
    entries: Vec<SourcedEntry>,
    view: InlineView,
}

impl LauncherPort for InlineFixtureBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Results {
            source: "fixture".into(),
            entries: self.entries.clone(),
        });
        sink(SearchMessage::Inline(Some(Box::new(self.view.clone()))));
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        _: &str,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &str,
        _: &str,
        _: u64,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A fixture port opens no view.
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

/// An inline view of the calculator with `content`, as the host's
/// validator passes it.
fn fixture_view(title: &str, content: torchsnap_gadget_ui_host::model::Content) -> InlineView {
    use torchsnap_gadget_ui_host::model::{Caps, validate_content};
    InlineView {
        owner: "calculator".into(),
        key: "result".into(),
        serial: 1,
        title: title.into(),
        score: 1000,
        actions: vec![
            Action::labeled(ActionSlot::Primary, "Copy to Clipboard"),
            Action::unlabeled(ActionSlot::Copy),
        ],
        content: validate_content(&content.encode(), &Caps::HOST)
            .expect("the fixture is valid")
            .value
            .map_icons(&mut |_| None),
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

/// The calculator's answer to `2+2`.
fn fixture_answer() -> InlineView {
    fixture_view("4", torchsnap_gadget_ui::ui::content::value("4", "2+2"))
}

/// A view whose text wraps past the tallest frame.
fn fixture_long_view() -> InlineView {
    use torchsnap_gadget_ui::ui;
    let content = ui::vstack()
        .gap(ui::Gap::Small)
        .child(ui::text("Definition").title())
        .child(ui::text(
            "A calculator is a device that performs arithmetic operations on numbers. \
             The simplest ones add, subtract, multiply and divide; others handle \
             square roots, logarithms, trigonometry and statistics, and some can \
             plot graphs or run programs written by their owners. Mechanical \
             calculators came first, with gears and levers; electronic ones \
             followed in the 1960s and fitted into a pocket a decade later. The \
             text goes on past the frame, so the frame clips it at its tallest \
             and the last lines of this paragraph never show.",
        ))
        .into();
    fixture_view("Definition", content)
}

/// The launcher with three rows under `view`, after typing "ca". `rows`
/// moves the selection that many rows down from the view.
fn launcher_inline(
    appearance: WindowAppearance,
    view: fn() -> InlineView,
    rows: usize,
) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let mut entries = fixture_entries();
            entries.truncate(3);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(InlineFixtureBackend {
                        entries,
                        view: view(),
                    }),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
            cx.run_until_parked();
            for _ in 0..rows {
                handle
                    .update(cx, |launcher, _, cx| {
                        launcher.move_selection(super::actions::Step::Next);
                        cx.notify();
                    })
                    .expect("the window is open");
            }
        },
        view: std::marker::PhantomData,
    })
}

// =========================================================
// Gadget views
// =========================================================

/// Opens the view a scene's query names, the calculator's behind `=`, an
/// emoji picker's behind `:` and a notes list behind `notes `, and keeps its
/// sink for the scene to deliver the view's messages.
#[derive(Default)]
struct ViewFixtureBackend {
    sink: std::sync::Mutex<Option<crate::ports::launcher::ViewSink>>,
}

impl ViewFixtureBackend {
    fn deliver(&self, message: crate::ports::launcher::ViewMessage) {
        let sink = self.sink.lock().expect("the scene holds the lock alone");
        sink.as_ref().expect("the view opened")(message);
    }
}

impl LauncherPort for ViewFixtureBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        _: &str,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &str,
        _: &str,
        _: u64,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    fn route(&self, query: &str) -> crate::ports::launcher::Route {
        let (gadget, view, prefix) = if query.starts_with('=') {
            ("calculator", "calc", "=")
        } else if query.starts_with(':') {
            ("emoji-picker", "picker", ":")
        } else if query.starts_with("notes ") {
            ("notes", "list", "notes ")
        } else {
            return crate::ports::launcher::Route::Plain;
        };
        crate::ports::launcher::Route::View {
            gadget: gadget.into(),
            view: view.into(),
            prefix: prefix.into(),
        }
    }

    fn open_view(
        &self,
        request: crate::ports::launcher::OpenViewRequest,
        sink: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        *self.sink.lock().expect("the scene holds the lock alone") = Some(sink);
        Ok(crate::ports::launcher::ViewSession {
            gadget: request.gadget,
            id: 1,
        })
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_core::gadgets::UserStamp>,
    ) -> Option<u64> {
        Some(1)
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

/// What a view scene shows.
#[derive(Clone, Copy)]
enum ViewScene {
    /// The calculator's answer over its history.
    Calc,
    /// A list in two sections with accessories.
    Sections,
    /// An empty list's empty state.
    Empty,
    /// The open waited past the busy delay with no tree yet.
    Busy,
    /// The host refused the tree for a new query.
    Error,
    /// A destructive Delete waits for the user's confirmation.
    Confirm,
    /// A list of 10 000 scrolled to place 5 000, which the tree does not
    /// hold, past the wait before its stand-ins draw.
    Placeholders,
    /// An emoji grid with its third cell selected and named by the caption.
    Grid,
    /// A list of double-height rows with long subtitles.
    RowsDouble,
    /// The calculator behind a bare `=`: its hint over its history.
    CalcHint,
    /// The calculator's error for `=s` over its history.
    CalcError,
    /// Notes beside the detail of the selected one: its text in code.
    SplitText,
    /// Notes beside the detail of the selected one: a long wrapped text in
    /// code above its facts.
    SplitWrapped,
    /// Photos beside the detail of the selected one: its picture.
    SplitImage,
}

/// The query that opens the view `scene` shows.
fn scene_query(scene: ViewScene) -> &'static str {
    match scene {
        ViewScene::Calc | ViewScene::Busy | ViewScene::Error => "=2+2",
        ViewScene::Grid => ":sea",
        ViewScene::CalcHint => "=",
        ViewScene::CalcError => "=s",
        ViewScene::Sections
        | ViewScene::Empty
        | ViewScene::Confirm
        | ViewScene::Placeholders
        | ViewScene::RowsDouble
        | ViewScene::SplitText
        | ViewScene::SplitWrapped
        | ViewScene::SplitImage => "notes ",
    }
}

/// The calculator's view as its `view()` builds it, with the hint or the
/// error above the history. The rows carry no time accessory, whose
/// relative text would change with the day the test runs.
fn calculator_tree(error: Option<&str>) -> torchsnap_gadget_ui::ui::Node<String> {
    use torchsnap_gadget_ui::ui;
    let history = [("2+2", "4"), ("12*7", "84"), ("sqrt(144)", "12")];
    let current =
        error.map(|message| ui::inline("error", message, ui::content::error(message, "s")));
    ui::vstack()
        .gap(ui::Gap::Small)
        .when_some(current, |stack, inline| stack.child(inline))
        .when(error.is_none(), |stack| {
            stack.child(
                ui::text("Type a math expression, such as 2 + 3 * 4 or sqrt(144)")
                    .caption()
                    .muted(),
            )
        })
        .child(
            ui::list("History")
                .items(
                    &history,
                    |(expression, _)| *expression,
                    |(expression, value)| {
                        ui::item(*expression, *expression)
                            .subtitle(*value)
                            .icon(torchsnap_gadget_ui::Icon::HeroIcon("clock".into()))
                            .primary("Copy", format!("copy {value}"))
                    },
                )
                .filter_matcher()
                .empty(ui::empty("No calculations yet").description("Copied results show up here")),
        )
        .into()
}

/// The tree of `scene`, as the host's validator passes it.
fn scene_tree(scene: ViewScene) -> Arc<crate::ports::launcher::ViewTree> {
    use torchsnap_gadget_ui::ui;
    let history = [("2+2", "4"), ("12*7", "84"), ("sqrt(2)", "1.4142")];
    let node: ui::Node<String> = match scene {
        ViewScene::Calc | ViewScene::Busy | ViewScene::Error => ui::vstack()
            .child(
                ui::inline("result", "4", ui::content::value("4", "2+2"))
                    .primary("Copy to Clipboard", "copy".to_owned()),
            )
            .child(ui::list("History").items(
                &history,
                |(expression, _)| *expression,
                |(expression, value)| {
                    ui::item(*expression, *value)
                        .subtitle(*expression)
                        .primary("Copy", format!("copy {value}"))
                },
            ))
            .into(),
        ViewScene::Sections | ViewScene::Confirm => {
            let today = [("Standup notes", "Team"), ("Grocery list", "Home")];
            let older = [("Trip ideas", "Travel")];
            // The confirmation scene's notes delete after asking.
            let deletes = matches!(scene, ViewScene::Confirm);
            let row = |(title, tag): &(&str, &str)| {
                let row = ui::item(*title, *title)
                    .subtitle("Edited 2 hours ago")
                    .icon(torchsnap_gadget_ui::Icon::HeroIcon("document-text".into()))
                    .accessory(ui::Accessory::badge(*tag, ui::Tone::Accent))
                    .primary("Open", format!("open {title}"));
                if deletes {
                    row.delete(
                        torchsnap_gadget_ui::Action::new(format!("delete {title}")).destructive(),
                    )
                } else {
                    row
                }
            };
            ui::list("Notes")
                .section("Today", &today, |(title, _)| *title, row)
                .section("Older", &older, |(title, _)| *title, row)
                .into()
        }
        ViewScene::Placeholders => {
            let letters: Vec<String> = (0..10_000).map(|n| format!("Note {n}")).collect();
            let request = torchsnap_gadget_ui::window::WindowRequest {
                start: 0,
                count: 50,
                ..torchsnap_gadget_ui::window::WindowRequest::default()
            };
            let tree = torchsnap_gadget_ui::window::scope(request, || {
                let node: ui::Node<String> = ui::list("Notes")
                    .items(
                        &letters,
                        |name| name.as_str(),
                        |name| {
                            ui::item(name.as_str(), name.as_str())
                                .subtitle("Edited 2 hours ago")
                                .primary("Open", format!("open {name}"))
                        },
                    )
                    .into();
                node.validate_view_with(|message| Ok(message.clone()))
                    .expect("the fixture is valid")
                    .value
            });
            return Arc::new(tree.map_icons(&mut |_| None));
        }
        ViewScene::Grid => {
            let emoji = [
                ("🦀", "crab"),
                ("🐙", "octopus"),
                ("🦑", "squid"),
                ("🐠", "tropical fish"),
                ("🐡", "blowfish"),
                ("🐬", "dolphin"),
                ("🐳", "spouting whale"),
                ("🦭", "seal"),
                ("🐚", "spiral shell"),
                ("🪸", "coral"),
                ("🦐", "shrimp"),
                ("🦞", "lobster"),
                ("🐟", "fish"),
                ("🦈", "shark"),
            ];
            ui::grid("Emoji", ui::CellSize::Small, ui::Aspect::Square)
                .items(
                    &emoji,
                    |(glyph, _)| *glyph,
                    |(glyph, name)| {
                        ui::item(*glyph, format!(":{}:", name.replace(' ', "_")))
                            .subtitle(*name)
                            .icon(torchsnap_gadget_ui::Icon::Emoji((*glyph).to_owned()))
                            .primary("Copy to Clipboard", format!("copy {glyph}"))
                    },
                )
                .into()
        }
        ViewScene::RowsDouble => {
            let notes = [
                (
                    "Standup notes",
                    "Agenda for Thursday: the launcher views, the grid of emoji and what the detail pane shows",
                ),
                (
                    "Grocery list",
                    "Apples, oat milk, coffee beans, the good bread from the corner bakery",
                ),
                (
                    "Trip ideas",
                    "A week by the sea in May, or the mountains in September when it is quiet",
                ),
            ];
            ui::list("Notes")
                .rows(ui::RowSize::Double)
                .items(
                    &notes,
                    |(title, _)| *title,
                    |(title, body)| {
                        ui::item(*title, *title)
                            .subtitle(*body)
                            .icon(torchsnap_gadget_ui::Icon::HeroIcon("document-text".into()))
                            .primary("Open", format!("open {title}"))
                    },
                )
                .into()
        }
        ViewScene::Empty => {
            let nothing: [(&str, &str); 0] = [];
            ui::list("Notes")
                .items(
                    &nothing,
                    |(title, _)| *title,
                    |(title, _)| ui::item(*title, *title),
                )
                .empty(
                    ui::empty("No notes yet")
                        .description("Notes you write show here.")
                        .icon(torchsnap_gadget_ui::Icon::HeroIcon("document-text".into())),
                )
                .into()
        }
        ViewScene::CalcHint => calculator_tree(None),
        ViewScene::SplitText | ViewScene::SplitWrapped | ViewScene::SplitImage => split_tree(scene),
        ViewScene::CalcError => calculator_tree(Some(
            "Variable identifier is not bound to anything by context: \"s\".",
        )),
    };
    Arc::new(
        node.validate_view_with(|message| Ok(message.clone()))
            .expect("the fixture is valid")
            .value
            .map_icons(&mut |icon| match icon {
                torchsnap_gadget_ui::Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                torchsnap_gadget_ui::Icon::Emoji(glyph) => Some(EntryIcon::Emoji(glyph)),
                _ => None,
            }),
    )
}

/// A list of three entries beside the detail of the first, which the
/// launcher selects when the view opens.
fn split_tree(scene: ViewScene) -> torchsnap_gadget_ui::ui::Node<String> {
    use torchsnap_gadget_ui::ui;
    let entries = [
        ("Meeting notes", "Copied 2 minutes ago"),
        ("Grocery list", "Copied yesterday"),
        ("Address", "Copied last week"),
    ];
    let detail = match scene {
        ViewScene::SplitImage => ui::detail(
            "Meeting notes",
            ui::vstack()
                .gap(ui::Gap::Medium)
                .child(ui::image(
                    ui::ImageRef::key("photo"),
                    ui::Alt::text("A gradient"),
                ))
                .child(ui::facts([("Size", "64 x 48")])),
        ),
        ViewScene::SplitWrapped => ui::detail(
            "Meeting notes",
            ui::vstack()
                .gap(ui::Gap::Medium)
                .child(
                    ui::code(
                        "The agenda for the planning meeting has three parts. First we go \
                         through what shipped last week and what is still open, then we \
                         decide what the team takes on next, and last we agree on who \
                         answers the questions that came up in the review. Bring the \
                         numbers from your own area, since the notes of the last meeting \
                         were thin and nobody could say afterwards why the second item \
                         was dropped. The room is booked for an hour, so the three parts \
                         get twenty minutes each and anything left over moves to the \
                         channel.\n\nOne more thing before we start: the review of the \
                         detail pane is still open. Whoever picks it up should read the \
                         thread first, because the numbers in the first post were \
                         corrected twice and the final ones are only in the last reply. \
                         If something does not add up, say so in the channel instead of \
                         fixing it quietly, so that everyone works from the same figures \
                         when we meet again next week and decide what ships.",
                    )
                    .wrap(true)
                    .key("text"),
                )
                .child(ui::divider())
                .child(ui::facts([("Type", "Text"), ("Copied", "2 minutes ago")])),
        ),
        _ => ui::detail(
            "Meeting notes",
            ui::vstack()
                .gap(ui::Gap::Medium)
                .child(ui::text("Meeting notes").title())
                .child(
                    ui::code("- ship the detail pane\n- review the grid\n- write the docs")
                        .key("text"),
                ),
        ),
    };
    ui::with_detail(
        ui::list("History").items(
            &entries,
            |(title, _)| *title,
            |(title, subtitle)| {
                ui::item(*title, *title)
                    .subtitle(*subtitle)
                    .icon(torchsnap_gadget_ui::Icon::HeroIcon("document-text".into()))
                    .primary("Copy", format!("copy {title}"))
            },
        ),
        Some(detail),
    )
    .into()
}

/// A PNG of a 64 by 48 gradient, the picture of the image scene.
fn gradient_png() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(64, 48, |x, y| {
        image::Rgba([(x * 4) as u8, (y * 5) as u8, 160, 255])
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

fn scene_update(
    version: u64,
    tree: Option<Arc<crate::ports::launcher::ViewTree>>,
    refused: Option<&str>,
    covered: u64,
) -> crate::ports::launcher::ViewMessage {
    crate::ports::launcher::ViewMessage::Update {
        session: 1,
        version,
        tree,
        refused: refused.map(str::to_owned),
        failed: None,
        covered,
        effects: Vec::new(),
        stamp: None,
        gadget_initiated: false,
        entry: crate::ports::launcher::UpdateEntry::OpenUser,
        subscribes_selection: false,
        images: Default::default(),
        markdown: Default::default(),
    }
}

/// The launcher on the view `scene` shows, opened by its query.
fn launcher_view(appearance: WindowAppearance, scene: ViewScene) -> RgbaImage {
    let backend = Arc::new(ViewFixtureBackend::default());
    let in_setup = Arc::clone(&backend);
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            // The confirmation scene asks, as a user who turned that on.
            settings.update(cx, |settings, cx| {
                settings.set::<torchsnap_core::settings::keys::ConfirmDestructive>(true, cx);
            });
            cx.set_global(
                LauncherWindow::new(
                    in_setup,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query(scene_query(scene), window, cx);
                })
                .expect("the window is open");
            cx.run_until_parked();
            match scene {
                ViewScene::Busy => {
                    handle
                        .update(cx, |launcher, _, cx| {
                            let long_ago =
                                cx.background_executor().now() - super::view::BUSY_AFTER * 2;
                            if let Some(open) = launcher.view.as_mut() {
                                open.outstanding = super::view::Outstanding::opened(long_ago);
                            }
                            cx.notify();
                        })
                        .expect("the window is open");
                }
                ViewScene::Error => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    cx.run_until_parked();
                    handle
                        .update(cx, |launcher, window, cx| {
                            launcher.set_query("=2+2*", window, cx);
                        })
                        .expect("the window is open");
                    cx.run_until_parked();
                    backend.deliver(scene_update(
                        1,
                        None,
                        Some("the tree nests deeper than 12"),
                        1,
                    ));
                }
                ViewScene::Calc
                | ViewScene::Sections
                | ViewScene::Empty
                | ViewScene::RowsDouble
                | ViewScene::CalcHint
                | ViewScene::CalcError
                | ViewScene::SplitText
                | ViewScene::SplitWrapped => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                }
                ViewScene::SplitImage => {
                    let crate::ports::launcher::ViewMessage::Update {
                        session,
                        version,
                        tree,
                        refused,
                        failed,
                        covered,
                        effects,
                        stamp,
                        gadget_initiated,
                        entry,
                        subscribes_selection,
                        markdown,
                        ..
                    } = scene_update(1, Some(scene_tree(scene)), None, 0)
                    else {
                        unreachable!("built as an update");
                    };
                    let images = std::collections::HashMap::from([(
                        torchsnap_gadget_ui_host::model::ImageSource::Key("photo".into()),
                        std::sync::Arc::<[u8]>::from(gradient_png()),
                    )]);
                    backend.deliver(crate::ports::launcher::ViewMessage::Update {
                        session,
                        version,
                        tree,
                        refused,
                        failed,
                        covered,
                        effects,
                        stamp,
                        gadget_initiated,
                        entry,
                        subscribes_selection,
                        images: Arc::new(images),
                        markdown,
                    });
                    // One frame measures the picture's box, the next asks
                    // for its decode, whose end draws it.
                    for _ in 0..3 {
                        cx.run_until_parked();
                        handle
                            .update(cx, |_, window, cx| {
                                window.simulate_next_frame(cx);
                            })
                            .expect("the window is open");
                    }
                }
                ViewScene::Placeholders => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    cx.run_until_parked();
                    handle
                        .update(cx, |launcher, _, cx| {
                            launcher.scroll_view(5_000.0 * ROW_HEIGHT, cx);
                        })
                        .expect("the window is open");
                    cx.run_until_parked();
                    // As the busy scene does, the wait lies in the past.
                    handle
                        .update(cx, |launcher, _, cx| {
                            let long_ago =
                                cx.background_executor().now() - super::view::STAND_IN_AFTER * 2;
                            if let Some(open) = launcher.view.as_mut() {
                                open.missing_since = Some(long_ago);
                            }
                            cx.notify();
                        })
                        .expect("the window is open");
                }
                ViewScene::Grid => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    cx.run_until_parked();
                    for _ in 0..2 {
                        handle
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(
                                    Box::new(super::actions::MoveSelection(
                                        super::actions::Step::Right,
                                    )),
                                    cx,
                                );
                            })
                            .expect("the window is open");
                        cx.run_until_parked();
                    }
                }
                ViewScene::Confirm => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    cx.run_until_parked();
                    // The tree has to be painted before its action runs.
                    handle
                        .update(cx, |_, window, _| window.refresh())
                        .expect("the window is open");
                    cx.run_until_parked();
                    // The key, not the action, so the window knows the
                    // keyboard moved focus and the action's button draws
                    // its ring. The window, not the launcher, takes the key,
                    // as the launcher's handlers update it.
                    cx.update_window((*handle).into(), |_, window, cx| {
                        window.dispatch_keystroke(
                            gpui::Keystroke::parse("cmd-backspace")
                                .expect("cmd-backspace is a valid key"),
                            cx,
                        );
                    })
                    .expect("the window is open");
                    cx.run_until_parked();
                    // The dialog takes focus once its first frame is drawn.
                    handle
                        .update(cx, |_, window, _| window.refresh())
                        .expect("the window is open");
                }
            }
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

fn fixture_entries() -> Vec<SourcedEntry> {
    [
        ("Safari", "Web browser", "globe-alt"),
        ("Calculator", "Do the math", "calculator"),
        ("Calendar", "Plan the week", "calendar"),
        ("Activity Monitor", "Processes and memory", "cpu-chip"),
    ]
    .iter()
    .enumerate()
    .map(|(index, (title, subtitle, icon))| SourcedEntry {
        source: "fixture".into(),
        id: (*title).into(),
        title: (*title).into(),
        subtitle: Some((*subtitle).into()),
        icon: Some(EntryIcon::HeroIcon((*icon).into())),
        score: 1000 - index as u32,
        title_positions: vec![0, 1],
        subtitle_positions: Vec::new(),
        actions: ALL_SLOTS.iter().map(|s| Action::unlabeled(*s)).collect(),
    })
    .collect()
}

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

fn launcher_image(appearance: WindowAppearance) -> RgbaImage {
    launcher_scene(appearance, "ca", None)
}

/// The launcher after typing `query`, with the mascot info overlay showing
/// `mascot_info` when given. Reduced motion shows the overlay without its
/// fade.
fn launcher_scene(
    appearance: WindowAppearance,
    query: &'static str,
    mascot_info: Option<&'static str>,
) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query(query, window, cx);
                    if let Some(text) = mascot_info {
                        launcher
                            .mascot_info
                            .update(cx, |overlay, cx| overlay.show(text, cx));
                    }
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

/// The launcher asking before it empties the trash: a one-row list, the
/// shortest card a question opens over.
fn launcher_row_confirm(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            settings.update(cx, |settings, cx| {
                settings.set::<torchsnap_core::settings::keys::ConfirmDestructive>(true, cx);
            });
            let empty_trash = SourcedEntry {
                source: "fixture".into(),
                id: "empty-trash".into(),
                title: "Empty Trash".into(),
                subtitle: Some("System command".into()),
                icon: Some(EntryIcon::HeroIcon("trash".into())),
                score: 1000,
                title_positions: (0..5).collect(),
                subtitle_positions: Vec::new(),
                actions: vec![Action::labeled(ActionSlot::Primary, "Empty").destructive()],
            };
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(vec![empty_trash])),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("Empty", window, cx);
                })
                .expect("the window is open");
            cx.run_until_parked();
            // The key, so the action's button draws its ring.
            cx.update_window((*handle).into(), |_, window, cx| {
                window.dispatch_keystroke(
                    gpui::Keystroke::parse("enter").expect("enter is a valid key"),
                    cx,
                );
            })
            .expect("the window is open");
            cx.run_until_parked();
            // The dialog takes focus once its first frame is drawn.
            handle
                .update(cx, |_, window, _| window.refresh())
                .expect("the window is open");
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

#[test]
fn launcher_row_confirm_light() {
    assert_matches_reference(
        &references(),
        "launcher-row-confirm-light",
        &launcher_row_confirm(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_row_confirm_dark() {
    assert_matches_reference(
        &references(),
        "launcher-row-confirm-dark",
        &launcher_row_confirm(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

/// The launcher with results under the notice about a damaged
/// `settings.json`.
fn launcher_startup_notice(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            launcher_session.update(cx, |session, cx| {
                session.set_settings_recovery(
                    PathBuf::from("/Users/ada/Library/Application Support/app.torchsnap/settings.json.broken-20261117-101500"),
                    cx,
                );
            });
            let settings = super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

/// The launcher with results under the notice about gadgets that crashed
/// and were turned off, one `(id, cause)` per gadget.
fn launcher_crash_notice(
    appearance: WindowAppearance,
    crashed: &'static [(&'static str, &'static str)],
) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: move |cx: &mut App| {
            use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let fake = FakeGadgets::new(vec![
                native("clipboard-manager", "Clipboard"),
                native("app-launcher", "App Launcher"),
            ]);
            fake.set_crashes(crashed.iter().copied());
            let gadgets = gadgets_model(fake, settings.clone(), cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor()
                .with_gadgets(gadgets),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

const ONE_CRASH: &[(&str, &str)] = &[(
    "app-launcher",
    "call the gadget's search(): wasm trap: wasm `unreachable` instruction executed",
)];

const TWO_CRASHES: &[(&str, &str)] = &[
    (
        "app-launcher",
        "call the gadget's search(): wasm trap: wasm `unreachable` instruction executed",
    ),
    (
        "clipboard-manager",
        "call the gadget's execute(): wasm trap: wasm `unreachable` instruction executed",
    ),
];

/// The launcher with results under the notice about settings that could
/// not be saved.
fn launcher_save_failed(appearance: WindowAppearance) -> RgbaImage {
    launcher_save_scene(appearance, false)
}

/// [`launcher_save_failed`], or with `retrying` while a Retry of the save
/// runs. The held settings model keeps the Retry's write until the picture
/// is taken.
fn launcher_save_scene(appearance: WindowAppearance, retrying: bool) -> RgbaImage {
    let make_settings: MakeSettings = if retrying {
        settings_model_held
    } else {
        settings_model
    };
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let store = crate::test_support::settings::FakeSettings::new([]);
            store.fail_saves();
            let settings = make_settings(store, cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
            let settings = cx.update(|cx| super::session::session(cx).settings.clone());
            cx.update(|cx| {
                settings.update(cx, |settings, cx| {
                    settings.set_raw("frecency.enabled", serde_json::json!(false), cx);
                    settings.flush(cx);
                });
            });
            if retrying {
                run_held_writes();
                cx.run_until_parked();
                cx.update(|cx| settings.update(cx, |settings, cx| settings.retry_save(cx)));
            }
        },
        view: std::marker::PhantomData,
    })
}

/// The launcher with results and `line` in the footer, as a gadget's
/// `show-message` or the dropped key press of a changed row leaves it.
fn launcher_footer_line(
    appearance: WindowAppearance,
    line: fn() -> super::FooterLine,
) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
            // A query change clears the footer, so the line comes after it.
            cx.run_until_parked();
            handle
                .update(cx, |launcher, _, cx| {
                    launcher.footer_line = Some(line());
                    cx.notify();
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

/// The launcher with results and a mascot, held at `alpha` of its fade.
fn launcher_faded(appearance: WindowAppearance, alpha: f32) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(FixtureBackend(fixture_entries())),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        build: |window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut launcher = Launcher::new(window, cx);
                launcher.mascot = Some(fixture_mascot());
                launcher
            })
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx);
                    torchsnap_ui::motion::hold_alpha(window, alpha, cx);
                })
                .expect("the window is open");
        },
        view: std::marker::PhantomData,
    })
}

/// A flat disc standing in for a mascot, drawn in a colour that tells it
/// from the card.
fn fixture_mascot() -> super::mascot_lifecycle::PreparedMascot {
    use crate::shared::launcher_parts::mascot::MascotMode;
    const EDGE: u32 = 192;
    let centre = f64::from(EDGE) / 2.0;
    let pixels = RgbaImage::from_fn(EDGE, EDGE, |x, y| {
        let (dx, dy) = (f64::from(x) - centre, f64::from(y) - centre);
        if dx * dx + dy * dy < centre * centre {
            image::Rgba([230, 90, 40, 255])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    super::mascot_lifecycle::PreparedMascot {
        mode: MascotMode::Sidekick,
        variant: "fixture".into(),
        info: None,
        image: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
        file_size: EDGE,
        random: false,
    }
}

#[test]
#[should_panic(expected = "of the pixels differ")]
fn a_changed_rendering_fails_against_its_reference() {
    let mut image = launcher_image(WindowAppearance::Light);
    image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
    assert_matches_reference(&references(), "launcher-light", &image, Tolerance::EXACT);
}

#[test]
fn the_tolerance_admits_a_changed_pixel() {
    let mut image = launcher_image(WindowAppearance::Light);
    image.put_pixel(300, 500, image::Rgba([0, 0, 255, 255]));
    let tolerance = Tolerance {
        channel: 0,
        pixel_fraction: 0.001,
    };
    assert_matches_reference(&references(), "launcher-light", &image, tolerance);
}

#[test]
fn launcher_light() {
    assert_matches_reference(
        &references(),
        "launcher-light",
        &launcher_image(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_dark() {
    assert_matches_reference(
        &references(),
        "launcher-dark",
        &launcher_image(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_startup_notice_light() {
    assert_matches_reference(
        &references(),
        "launcher-startup-notice-light",
        &launcher_startup_notice(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_startup_notice_dark() {
    assert_matches_reference(
        &references(),
        "launcher-startup-notice-dark",
        &launcher_startup_notice(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_crash_notice_light() {
    assert_matches_reference(
        &references(),
        "launcher-crash-notice-light",
        &launcher_crash_notice(WindowAppearance::Light, ONE_CRASH),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_crash_notice_dark() {
    assert_matches_reference(
        &references(),
        "launcher-crash-notice-dark",
        &launcher_crash_notice(WindowAppearance::Dark, ONE_CRASH),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_crash_notice_plural_light() {
    assert_matches_reference(
        &references(),
        "launcher-crash-notice-plural-light",
        &launcher_crash_notice(WindowAppearance::Light, TWO_CRASHES),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_crash_notice_plural_dark() {
    assert_matches_reference(
        &references(),
        "launcher-crash-notice-plural-dark",
        &launcher_crash_notice(WindowAppearance::Dark, TWO_CRASHES),
        Tolerance::EXACT,
    );
}

fn gadget_message() -> super::FooterLine {
    super::FooterLine::error("Calculator: the lookup of the exchange rates failed")
}

fn changed_row_notice() -> super::FooterLine {
    super::FooterLine::warning(super::CHANGED_NOTICE)
}

#[test]
fn launcher_gadget_message_light() {
    assert_matches_reference(
        &references(),
        "launcher-gadget-message-light",
        &launcher_footer_line(WindowAppearance::Light, gadget_message),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_gadget_message_dark() {
    assert_matches_reference(
        &references(),
        "launcher-gadget-message-dark",
        &launcher_footer_line(WindowAppearance::Dark, gadget_message),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_changed_row_notice_light() {
    assert_matches_reference(
        &references(),
        "launcher-changed-row-notice-light",
        &launcher_footer_line(WindowAppearance::Light, changed_row_notice),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_changed_row_notice_dark() {
    assert_matches_reference(
        &references(),
        "launcher-changed-row-notice-dark",
        &launcher_footer_line(WindowAppearance::Dark, changed_row_notice),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_save_failed_light() {
    assert_matches_reference(
        &references(),
        "launcher-save-failed-light",
        &launcher_save_failed(WindowAppearance::Light),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_save_failed_dark() {
    assert_matches_reference(
        &references(),
        "launcher-save-failed-dark",
        &launcher_save_failed(WindowAppearance::Dark),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_save_retrying_light() {
    assert_matches_reference(
        &references(),
        "launcher-save-retrying-light",
        &launcher_save_scene(WindowAppearance::Light, true),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_save_retrying_dark() {
    assert_matches_reference(
        &references(),
        "launcher-save-retrying-dark",
        &launcher_save_scene(WindowAppearance::Dark, true),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_mascot_info_light() {
    assert_matches_reference(
        &references(),
        "launcher-mascot-info-light",
        &launcher_scene(WindowAppearance::Light, "", Some(super::tests::LONG_ALT)),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_mascot_info_over_results_dark() {
    assert_matches_reference(
        &references(),
        "launcher-mascot-info-dark",
        &launcher_scene(WindowAppearance::Dark, "ca", Some(super::tests::LONG_ALT)),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_half_faded_light() {
    assert_matches_reference(
        &references(),
        "launcher-fade-half-light",
        &launcher_faded(WindowAppearance::Light, 0.5),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_half_faded_dark() {
    assert_matches_reference(
        &references(),
        "launcher-fade-half-dark",
        &launcher_faded(WindowAppearance::Dark, 0.5),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_light() {
    assert_matches_reference(
        &references(),
        "launcher-inline-light",
        &launcher_inline(WindowAppearance::Light, fixture_answer, 0),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_dark() {
    assert_matches_reference(
        &references(),
        "launcher-inline-dark",
        &launcher_inline(WindowAppearance::Dark, fixture_answer, 0),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_row_selected_light() {
    assert_matches_reference(
        &references(),
        "launcher-inline-row-selected-light",
        &launcher_inline(WindowAppearance::Light, fixture_answer, 1),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_row_selected_dark() {
    assert_matches_reference(
        &references(),
        "launcher-inline-row-selected-dark",
        &launcher_inline(WindowAppearance::Dark, fixture_answer, 1),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_long_light() {
    assert_matches_reference(
        &references(),
        "launcher-inline-long-light",
        &launcher_inline(WindowAppearance::Light, fixture_long_view, 0),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_inline_long_dark() {
    assert_matches_reference(
        &references(),
        "launcher-inline-long-dark",
        &launcher_inline(WindowAppearance::Dark, fixture_long_view, 0),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_placeholders_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-placeholders-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Placeholders),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_placeholders_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-placeholders-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Placeholders),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_grid_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-grid-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Grid),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_grid_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-grid-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Grid),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_rows_double_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-rows-double-light",
        &launcher_view(WindowAppearance::Light, ViewScene::RowsDouble),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_rows_double_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-rows-double-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::RowsDouble),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Calc),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Calc),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_sections_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-sections-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Sections),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_sections_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-sections-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Sections),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_empty_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-empty-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Empty),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_empty_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-empty-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Empty),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_busy_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-busy-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Busy),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_busy_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-busy-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Busy),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_confirm_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-confirm-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Confirm),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_confirm_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-confirm-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Confirm),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_error_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-error-light",
        &launcher_view(WindowAppearance::Light, ViewScene::Error),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_error_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-error-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::Error),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_hint_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-hint-light",
        &launcher_view(WindowAppearance::Light, ViewScene::CalcHint),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_hint_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-hint-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::CalcHint),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_error_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-error-light",
        &launcher_view(WindowAppearance::Light, ViewScene::CalcError),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_calc_error_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-calc-error-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::CalcError),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_text_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-text-light",
        &launcher_view(WindowAppearance::Light, ViewScene::SplitText),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_text_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-text-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::SplitText),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_wrapped_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-wrapped-light",
        &launcher_view(WindowAppearance::Light, ViewScene::SplitWrapped),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_wrapped_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-wrapped-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::SplitWrapped),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_image_light() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-image-light",
        &launcher_view(WindowAppearance::Light, ViewScene::SplitImage),
        Tolerance::EXACT,
    );
}

#[test]
fn launcher_view_split_image_dark() {
    assert_matches_reference(
        &references(),
        "launcher-view-split-image-dark",
        &launcher_view(WindowAppearance::Dark, ViewScene::SplitImage),
        Tolerance::EXACT,
    );
}
