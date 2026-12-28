// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the launcher in both appearances, compared with the
//! references in `tests/references/`.

mod dictionary;
mod docs_gallery;

use crate::ports::launcher::ResultSource;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_ui_kit::Slot;

use crate::test_support::ids::gid;
use crate::test_support::screenshots::{check_both, references};
use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, point, px,
    size,
};
use image::RgbaImage;
use torchsnap_gadget_services::host_api::views::ParsedMarkdown;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;
use torchsnap_ui_kit::components::{
    Accessory, Code, Column, DETAIL_PADDING, EmptyState, EntrySize, Fact, FactValue, Facts,
    FactsLayout, Grid, List, ListEntry, ListWithDetail, Share, Subtitle, code,
    column as kit_column, empty_state, facts, grid, horizontal_divider, list, list_entry,
    list_with_detail, scroll_area,
};
use torchsnap_ui_kit::primitives::{
    ActionableProps, Alt, DivProps, IconProps, ImageProps, ImageSource, Layout, Section, Sizing,
    TextProps,
};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::tokens::{
    Align, Axis, Color, IconSize, Justify, Look, Radius, Scale, Step, Style, TextSize, Weight,
};
use torchsnap_ui_kit::{
    Action as KitAction, Actions, Dimensions, Edges, Icon, Primitive, Size, Space,
};

use super::mascot_data::{MascotData, ORIGINAL};
use super::mascot_lifecycle::PreparedMascot;
use super::session::LauncherServices;
use super::{Launcher, WINDOW_WIDTH, unplaced_window_height};
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    Action, IconBytes, InlineView, LauncherPort, SearchHandle, SearchMessage, SearchSink,
    SourcedEntry, UpdateEntry, ViewMessage, ViewTree,
};
use crate::shared::launcher_parts::mascot::{self, MascotMode};
use crate::shared::launcher_parts::slots::ALL_SLOTS;
use crate::test_support::settings::{
    MakeSettings, run_held_writes, settings_model, settings_model_held,
};

/// Answers every query with the same fixed entries. Its one picture is
/// [`GRADIENT_ICON`]; every other asset icon fails to load.
struct FixtureBackend(Vec<SourcedEntry>);

/// The asset icon that loads as [`gradient_png`].
const GRADIENT_ICON: &str = "gradient.png";

impl LauncherPort for FixtureBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("fixture") },
            entries: self.0.clone(),
        });
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &EntryRef,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        match icon {
            Icon::AssetIcon(path) if path == GRADIENT_ICON => Some(IconBytes {
                format: crate::ports::launcher::IconFormat::Png,
                bytes: gradient_png(),
            }),
            _ => None,
        }
    }

    // A fixture port opens no view.
    fn open_view(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        None
    }

    fn activate(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: u64,
        _: &str,
        _: Slot,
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
            source: ResultSource::Gadget { id: gid("fixture") },
            entries: self.entries.clone(),
        });
        sink(SearchMessage::Inline(Some(Box::new(self.view.clone()))));
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &EntryRef,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &Icon) -> Option<IconBytes> {
        None
    }

    // A fixture port opens no view.
    fn open_view(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        None
    }

    fn activate(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: u64,
        _: &str,
        _: Slot,
        _: crate::views::activation::UserActivation,
    ) -> bool {
        false
    }

    fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

    fn close(&self, _: &crate::ports::launcher::ViewSession) {}
}

// =========================================================
// Trees as a gadget builds them
// =========================================================

type Tree = Primitive<String>;

fn line(text: &str) -> Line {
    Line::sanitized(text)
}

fn hero(name: &str) -> Icon {
    Icon::HeroIcon(name.into())
}

/// `content` as text in `size`, `weight` and `color`.
fn text(content: &str, size: TextSize, weight: Weight, color: Color) -> Tree {
    Tree::from(TextProps {
        text: Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

/// `children` one above the other, `gap` points apart, each as wide as
/// the stack.
fn stack(gap: f32, children: Vec<Tree>) -> DivProps<Tree> {
    DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    }
}

/// `child` inset by `x` points at the sides and `y` above and below.
fn inset(x: f32, y: f32, child: Tree) -> Tree {
    let mut frame = stack(0.0, vec![child]);
    frame.layout.padding = Edges {
        top: Space::Points(y),
        right: Space::Points(x),
        bottom: Space::Points(y),
        left: Space::Points(x),
    };
    Tree::from(frame)
}

/// `tree` as the host passes a tree its check took. The scenes hold no
/// markdown, and their icons are hero icons and emoji, which the renderer
/// draws without a picture.
fn checked(tree: Tree) -> Arc<ViewTree> {
    Arc::new(ViewTree::from_checked(
        tree,
        |_| ParsedMarkdown::default(),
        |_| HashMap::new(),
    ))
}

// =========================================================
// Inline views
// =========================================================

/// An inline view of the calculator showing `content`.
fn fixture_view(title: &str, content: Tree) -> InlineView {
    InlineView {
        owner: gid("calculator"),
        key: "result".into(),
        serial: 1,
        title: title.into(),
        score: 1000,
        actions: vec![
            Action::labeled(Slot::Primary, "Copy to Clipboard"),
            Action::unlabeled(Slot::Copy),
        ],
        content,
        icons: HashMap::new(),
        refreshed: false,
        markdown: HashMap::new(),
        images: Default::default(),
    }
}

/// The calculator's answer to `2+2`: the value large over the expression.
fn fixture_answer() -> InlineView {
    let content = stack(
        4.0,
        vec![
            text("4", TextSize::ThreeXl, Weight::Semibold, Color::Text),
            text("2+2", TextSize::Sm, Weight::Regular, Color::TextSecondary),
        ],
    );
    fixture_view("4", Tree::from(content))
}

/// A view whose text wraps past the tallest frame.
fn fixture_long_view() -> InlineView {
    let content = stack(
        4.0,
        vec![
            text("Definition", TextSize::Lg, Weight::Regular, Color::Text),
            text(
                "A calculator is a device that performs arithmetic operations on numbers. \
                 The simplest ones add, subtract, multiply and divide; others handle \
                 square roots, logarithms, trigonometry and statistics, and some can \
                 plot graphs or run programs written by their owners. Mechanical \
                 calculators came first, with gears and levers; electronic ones \
                 followed in the 1960s and fitted into a pocket a decade later. The \
                 text goes on past the frame, so the frame clips it at its tallest \
                 and the last lines of this paragraph never show.",
                TextSize::Base,
                Weight::Regular,
                Color::Text,
            ),
        ],
    );
    fixture_view("Definition", Tree::from(content))
}

/// The launcher with three rows under `view`, after typing "ca". `rows`
/// moves the selection that many rows down from the view.
fn launcher_inline(
    appearance: WindowAppearance,
    view: fn() -> InlineView,
    rows: usize,
) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let mut entries = fixture_entries();
            entries.truncate(3);
            let services = LauncherServices::without_gadgets(
                Arc::new(InlineFixtureBackend {
                    entries,
                    view: view(),
                }),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
            cx.run_until_parked();
            for _ in 0..rows {
                handle
                    .update(cx, |launcher, _, cx| {
                        launcher.move_selection(super::actions::ViewSelectionMove::Next);
                        cx.notify();
                    })
                    .expect("the window is open");
            }
        },
    ))
}

// =========================================================
// Gadget views
// =========================================================

/// Opens the view a scene's query names, the calculator's behind `=`, an
/// emoji picker's behind `:` and a notes list behind `notes `, and the
/// docs gallery's scenes behind their own prefixes.
/// It keeps its sink for the scene to deliver the view's messages.
#[derive(Default)]
struct ViewFixtureBackend {
    sink: std::sync::Mutex<Option<crate::ports::launcher::ViewSink>>,
    /// A query prefix that opens a view of its own, ahead of the gadgets'
    /// above. The docs gallery opens each scene's view by its own prefix.
    route_prefix: Option<&'static str>,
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
        _: &EntryRef,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        Ok(crate::ports::launcher::PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &Icon) -> Option<IconBytes> {
        None
    }

    fn route(&self, query: &str) -> crate::ports::launcher::Route {
        let (gadget, view, prefix) =
            if let Some(prefix) = self.route_prefix.filter(|prefix| query.starts_with(prefix)) {
                ("gallery", "scene", prefix)
            } else if query.starts_with('=') {
                ("calculator", "calc", "=")
            } else if query.starts_with(':') {
                ("emoji-picker", "picker", ":")
            } else if query.starts_with("dict ") {
                ("dictionary", "dictionary", "dict ")
            } else if query.starts_with("notes ") {
                ("notes", "list", "notes ")
            } else {
                return crate::ports::launcher::Route::Plain;
            };
        crate::ports::launcher::Route::View {
            gadget: gid(gadget),
            view: view.into(),
            prefix: prefix.into(),
        }
    }

    fn open_view(
        &self,
        gadget: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        sink: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        *self.sink.lock().expect("the scene holds the lock alone") = Some(sink);
        Ok(crate::ports::launcher::ViewSession {
            gadget: gadget.clone(),
            id: crate::ports::launcher::SessionId(1),
        })
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        Some(1)
    }

    fn activate(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: u64,
        _: &str,
        _: Slot,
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
    /// The calculator's answer as the first row of its history.
    Calc,
    /// A list in two sections with badges.
    Sections,
    /// An empty list's empty state.
    Empty,
    /// The open waited past the busy delay with no tree yet: the busy bar
    /// over the placeholder rows that stand in for the first tree.
    Busy,
    /// The host refused the tree for a new query.
    Error,
    /// A destructive Delete waits for the user's confirmation.
    Confirm,
    /// A list of 10 000 scrolled to place 5 000, which the tree does not
    /// hold, past the wait before its placeholders show.
    Placeholders,
    /// The list of [`ViewScene::Placeholders`] after Page Down moved the
    /// selection past the rows the tree holds, onto a placeholder.
    PlaceholderSelected,
    /// A list of notes in two sections, scrolled by the wheel to its end.
    ListEnd,
    /// An emoji grid with the seal selected and named in the caption
    /// under the grid, the query's letters marked in its shortcode.
    Grid,
    /// A grid of 96 emoji, more than its window shows, with the seal
    /// selected: the rows that fit fill the grid's height.
    GridFull,
    /// The grid of [`ViewScene::GridFull`] scrolled by the wheel to its
    /// end: the last row is whole.
    GridFullEnd,
    /// A list of double-height rows with long subtitles.
    RowsDouble,
    /// The calculator's history with the second row selected by the user:
    /// the search field shows that row's expression.
    CalcPreview,
    /// The calculator behind a bare `=`: its hint over its history.
    CalcHint,
    /// The calculator's error for `=s` over the history it matches.
    CalcError,
    /// Notes beside the detail of the selected one: its text in code.
    ListWithDetailText,
    /// Notes beside the detail of the selected one: a long wrapped text in
    /// code above its facts.
    ListWithDetailWrapped,
    /// Photos beside the detail of the selected one: its picture.
    ListWithDetailImage,
    /// The picture of [`ViewScene::ListWithDetailImage`] without the bytes
    /// the session never sent: the still placeholder in its box.
    ListWithDetailImageFailed,
    /// A state or layout of the dictionary gadget's view.
    Dictionary(dictionary::DictScene),
}

/// The query that opens the view `scene` shows.
fn scene_query(scene: ViewScene) -> &'static str {
    match scene {
        ViewScene::Calc | ViewScene::CalcPreview | ViewScene::Busy | ViewScene::Error => "=2+2",
        ViewScene::Grid | ViewScene::GridFull | ViewScene::GridFullEnd => ":sea",
        ViewScene::CalcHint => "=",
        ViewScene::CalcError => "=s",
        ViewScene::Dictionary(scene) => scene.query(),
        ViewScene::Sections
        | ViewScene::Empty
        | ViewScene::Confirm
        | ViewScene::Placeholders
        | ViewScene::PlaceholderSelected
        | ViewScene::ListEnd
        | ViewScene::RowsDouble
        | ViewScene::ListWithDetailText
        | ViewScene::ListWithDetailWrapped
        | ViewScene::ListWithDetailImage
        | ViewScene::ListWithDetailImageFailed => "notes ",
    }
}

/// A list entry keyed `key` with `icon`, `title` and `subtitle`, that runs
/// `actions`.
fn entry(
    key: &str,
    icon: Icon,
    title: &str,
    subtitle: &str,
    actions: Actions<String>,
) -> ListEntry<String> {
    ListEntry {
        icon: Some(icon),
        subtitle: Some(Subtitle::Text(line(subtitle))),
        actions,
        ..ListEntry::new(key, line(title))
    }
}

/// The calculator's history as rows keyed `h0` and on, each titled by its
/// expression over its value and copying the value. The rows carry no
/// time accessory, whose relative text would change with the day the test
/// runs.
fn history_rows(history: &[(&str, &str)]) -> Vec<Tree> {
    history
        .iter()
        .enumerate()
        .map(|(index, (expression, value))| {
            list_entry(entry(
                &format!("h{index}"),
                hero("clock"),
                expression,
                value,
                Actions::new().primary("Copy", format!("copy {value}")),
            ))
        })
        .collect()
}

fn history(rows: Vec<Tree>) -> Tree {
    list(List::new("history", line("History"), rows))
}

/// The calculator's view behind a bare `=`: its hint above the history.
fn calculator_hint() -> Tree {
    let history_rows = history_rows(&[("2+2", "4"), ("12*7", "84"), ("sqrt(144)", "12")]);
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            inset(
                16.0,
                12.0,
                text(
                    "Type a math expression, such as 2 + 3 * 4 or sqrt(144)",
                    TextSize::Sm,
                    Weight::Regular,
                    Color::TextSecondary,
                ),
            ),
            history(history_rows),
        ])
    })
}

/// The calculator's view for `=s`: why `s` has no value, above the
/// history the calculator matched against it, with the match marked.
fn calculator_error() -> Tree {
    let message = "Variable identifier is not bound to anything by context: \"s\".";
    let icon = Tree::from(IconProps {
        icon: hero("exclamation-circle"),
        size: IconSize::Md,
        color: Color::Danger(Step::of(9)),
        color_in: Default::default(),
        label: None,
    });
    let texts = stack(
        2.0,
        vec![
            text(message, TextSize::Base, Weight::Regular, Color::Text),
            text("s", TextSize::Sm, Weight::Regular, Color::TextSecondary),
        ],
    );
    let mut error = DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: Space::Points(10.0),
            ..Layout::default()
        },
        children: vec![icon, Tree::from(texts)],
        ..DivProps::default()
    };
    error.layout.padding = Edges {
        top: Space::Points(12.0),
        right: Space::Points(16.0),
        bottom: Space::Points(12.0),
        left: Space::Points(16.0),
    };
    let matched = list_entry(ListEntry {
        title_highlights: vec![0],
        ..entry(
            "h2",
            hero("clock"),
            "sqrt(144)",
            "12",
            Actions::new().primary("Copy", "copy 12".to_owned()),
        )
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![Tree::from(error), history(vec![matched])])
    })
}

/// A note of the notes list, edited two hours ago and tagged `tag`, that
/// opens and, in the confirmation scene, deletes after asking.
fn note_row(title: &str, tag: &str, deletes: bool) -> Tree {
    let actions = Actions::new().primary("Open", format!("open {title}"));
    let actions = if deletes {
        actions.delete(KitAction::new(format!("delete {title}")).destructive())
    } else {
        actions
    };
    list_entry(ListEntry {
        accessories: vec![Accessory::Badge {
            label: line(tag),
            scale: Scale::Accent,
        }],
        ..entry(
            &title.to_lowercase().replace(' ', "-"),
            hero("document-text"),
            title,
            "Edited 2 hours ago",
            actions,
        )
    })
}

/// A cell of the emoji grid: the emoji in the middle of a frame whose edge
/// turns to the accent while the cell is selected.
fn emoji_cell(glyph: &str, name: &str) -> Tree {
    let emoji = Tree::from(IconProps {
        icon: Icon::Emoji(glyph.to_owned()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let frame = DivProps {
        layout: Layout {
            align: Align::Center,
            justify: Justify::Center,
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(1.0),
                height: Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                border: Some(Color::Clear),
                border_width: Some(2.0),
                radius: Some(Radius::Lg),
                ..Style::default()
            },
            selected: Some(Style {
                border: Some(Color::Accent(Step::of(9))),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![emoji],
        ..DivProps::default()
    };
    let shortcode = name.replace(' ', "_");
    Tree::from(ActionableProps {
        key: shortcode.clone(),
        label: line(&format!(":{shortcode}:")),
        actions: Actions::new().primary("Copy to Clipboard", format!("copy {glyph}")),
        disabled: false,
        query_preview: None,
        child: Tree::from(frame),
    })
}

/// The emoji picker's line under its grid: the selected cell's shortcode,
/// then its name muted, each one `base` line with the query's matches
/// marked, as `gadgets/app-torchsnap-emoji-picker` draws it.
fn emoji_caption(
    shortcode: &str,
    shortcode_highlights: Vec<u32>,
    name: &str,
    name_highlights: Vec<u32>,
) -> Tree {
    let caption_line = |content: &str, color, highlights| {
        Tree::from(TextProps {
            text: Block::sanitized(content),
            size: TextSize::Base,
            color,
            max_lines: Some(1),
            highlights,
            ..TextProps::default()
        })
    };
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(8.0),
            padding: Edges {
                left: Space::Points(16.0),
                right: Space::Points(16.0),
                ..Edges::default()
            },
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(28.0),
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        children: vec![
            caption_line(shortcode, Color::Text, shortcode_highlights),
            caption_line(name, Color::TextMuted, name_highlights),
        ],
        ..DivProps::default()
    })
}

/// The picker's grid in a pane that grows into the room the caption
/// leaves, and gets shorter than the grid's content so the grid scrolls.
fn grid_pane(grid: Tree) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            ..Layout::default()
        },
        sizing: Sizing {
            grow: 1.0,
            min: Dimensions {
                width: Size::Auto,
                height: Size::Points(0.0),
            },
            ..Sizing::default()
        },
        children: vec![grid],
        ..DivProps::default()
    })
}

/// The tree of `scene`, as the host passes it.
fn scene_tree(scene: ViewScene) -> Arc<ViewTree> {
    let tree = match scene {
        ViewScene::Calc | ViewScene::CalcPreview | ViewScene::Busy | ViewScene::Error => {
            let result = list_entry(entry(
                "result",
                hero("calculator"),
                "4",
                "2+2",
                Actions::new().primary("Copy to Clipboard", "copy".to_owned()),
            ));
            let mut rows = vec![result];
            rows.extend(history_rows(&[
                ("2+2", "4"),
                ("12*7", "84"),
                ("sqrt(2)", "1.4142"),
            ]));
            if matches!(scene, ViewScene::CalcPreview) {
                // As the calculator's history rows carry their expression.
                for row in rows.iter_mut().skip(1) {
                    if let Primitive::Actionable(props) = row {
                        props.query_preview = Some(props.label.clone());
                    }
                }
            }
            history(rows)
        }
        ViewScene::Sections | ViewScene::Confirm => {
            let deletes = matches!(scene, ViewScene::Confirm);
            list(List {
                sections: vec![
                    Section {
                        title: line("Today"),
                        first: 0,
                    },
                    Section {
                        title: line("Older"),
                        first: 2,
                    },
                ],
                ..List::new(
                    "notes",
                    line("Notes"),
                    vec![
                        note_row("Standup notes", "Team", deletes),
                        note_row("Grocery list", "Home", deletes),
                        note_row("Trip ideas", "Travel", deletes),
                    ],
                )
            })
        }
        ViewScene::Placeholders | ViewScene::PlaceholderSelected => {
            let rows: Vec<_> = (0..10_000)
                .map(|n| {
                    let name = format!("Note {n}");
                    list_entry(entry(
                        &format!("note-{n}"),
                        hero("document-text"),
                        &name,
                        "Edited 2 hours ago",
                        Actions::new().primary("Open", format!("open {name}")),
                    ))
                })
                .collect();
            let mut notes = list(List::new("notes", line("Notes"), rows));
            // The tree holds only the first 50 rows, so that the scenes can
            // walk the selection and the wheel onto places it does not
            // hold. A first excerpt with no ask would hold what the node
            // budget takes, which is more than a few pages.
            torchsnap_gadget_ui::excerpt::cut(
                &mut notes,
                &torchsnap_gadget_ui::excerpt::Asks {
                    excerpts: vec![torchsnap_gadget_ui::excerpt::ExcerptAsk {
                        count: 50,
                        ..torchsnap_gadget_ui::excerpt::ExcerptAsk::default_for("notes")
                    }],
                    opening: true,
                    ..Default::default()
                },
                torchsnap_gadget_ui::excerpt::MAX_EXCERPT_NODES,
            );
            notes
        }
        ViewScene::ListEnd => {
            let tags = ["Team", "Home", "Travel"];
            let rows: Vec<_> = (0..16)
                .map(|n| note_row(&format!("Note {n}"), tags[n % tags.len()], false))
                .collect();
            list(List {
                sections: vec![
                    Section {
                        title: line("Today"),
                        first: 0,
                    },
                    Section {
                        title: line("Older"),
                        first: 6,
                    },
                ],
                ..List::new("notes", line("Notes"), rows)
            })
        }
        ViewScene::Grid | ViewScene::GridFull | ViewScene::GridFullEnd => {
            let few = [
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
            let many = [
                ("🦀", "crab"),
                ("🐙", "octopus"),
                ("🦑", "squid"),
                ("🐠", "tropical fish"),
                ("🐡", "blowfish"),
                ("🐬", "dolphin"),
                ("🐳", "spouting whale"),
                ("🐚", "spiral shell"),
                ("🪸", "coral"),
                ("🦐", "shrimp"),
                ("🦞", "lobster"),
                ("🐟", "fish"),
                ("🦭", "seal"),
                ("🦈", "shark"),
                ("🐋", "whale"),
                ("🐢", "turtle"),
                ("🐊", "crocodile"),
                ("🦦", "otter"),
                ("🦩", "flamingo"),
                ("🦆", "duck"),
                ("🐧", "penguin"),
                ("🦢", "swan"),
                ("🐸", "frog"),
                ("🦎", "lizard"),
                ("🐍", "snake"),
                ("🐉", "dragon"),
                ("🦕", "sauropod"),
                ("🦖", "t-rex"),
                ("🐘", "elephant"),
                ("🦏", "rhinoceros"),
                ("🦛", "hippopotamus"),
                ("🐪", "camel"),
                ("🦒", "giraffe"),
                ("🦘", "kangaroo"),
                ("🦬", "bison"),
                ("🐂", "ox"),
                ("🐄", "cow"),
                ("🐎", "horse"),
                ("🐖", "pig"),
                ("🐏", "ram"),
                ("🐑", "ewe"),
                ("🦙", "llama"),
                ("🐐", "goat"),
                ("🦌", "deer"),
                ("🐕", "dog"),
                ("🐩", "poodle"),
                ("🐈", "cat"),
                ("🐓", "rooster"),
                ("🦃", "turkey"),
                ("🦚", "peacock"),
                ("🦜", "parrot"),
                ("🦅", "eagle"),
                ("🐇", "rabbit"),
                ("🦝", "raccoon"),
                ("🦨", "skunk"),
                ("🦡", "badger"),
                ("🐁", "mouse"),
                ("🐀", "rat"),
                ("🐿️", "chipmunk"),
                ("🦔", "hedgehog"),
                ("🦇", "bat"),
                ("🐻", "bear"),
                ("🐨", "koala"),
                ("🐼", "panda"),
                ("🦥", "sloth"),
                ("🦫", "beaver"),
                ("🦄", "unicorn"),
                ("🐺", "wolf"),
                ("🦊", "fox"),
                ("🦁", "lion"),
                ("🐯", "tiger"),
                ("🐆", "leopard"),
                ("🐒", "monkey"),
                ("🦍", "gorilla"),
                ("🦧", "orangutan"),
                ("🐗", "boar"),
                ("🐃", "water buffalo"),
                ("🦓", "zebra"),
                ("🦤", "dodo"),
                ("🦉", "owl"),
                ("🐝", "honeybee"),
                ("🐞", "lady beetle"),
                ("🦋", "butterfly"),
                ("🐌", "snail"),
                ("🐛", "bug"),
                ("🐜", "ant"),
                ("🦗", "cricket"),
                ("🦂", "scorpion"),
                ("🦟", "mosquito"),
                ("🪲", "beetle"),
                ("🪱", "worm"),
                ("🐣", "hatching chick"),
                ("🐥", "front-facing chick"),
                ("🐦", "bird"),
                ("🐲", "dragon face"),
                ("🐾", "paw prints"),
            ];
            let emoji: &[(&str, &str)] = match scene {
                ViewScene::Grid => &few,
                _ => &many,
            };
            let grid = grid(Grid::new(
                "emoji",
                line("Emoji"),
                64.0,
                1.0,
                emoji
                    .iter()
                    .map(|(glyph, name)| emoji_cell(glyph, name))
                    .collect::<Vec<_>>(),
            ));
            let pane = grid_pane(grid);
            // `sea` matches the seal's shortcode, so its letters are marked
            // after the colon; a shortcode match leaves the name unmarked.
            let caption = emoji_caption(":seal:", vec![1, 2, 3], "seal", Vec::new());
            kit_column(Column {
                fill: true,
                ..Column::new(vec![pane, caption])
            })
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
            let rows: Vec<_> = notes
                .iter()
                .enumerate()
                .map(|(index, (title, body))| {
                    list_entry(ListEntry {
                        size: EntrySize::Double,
                        ..entry(
                            &format!("note-{index}"),
                            hero("document-text"),
                            title,
                            body,
                            Actions::new().primary("Open", format!("open {title}")),
                        )
                    })
                })
                .collect();
            list(List {
                size: EntrySize::Double,
                ..List::new("notes", line("Notes"), rows)
            })
        }
        // A gadget shows the empty state in the list's place.
        ViewScene::Empty => empty_state(EmptyState {
            icon: Some(hero("document-text")),
            description: Some(line("Notes you write show here.")),
            ..EmptyState::new(line("No notes yet"))
        }),
        ViewScene::CalcHint => calculator_hint(),
        ViewScene::CalcError => calculator_error(),
        ViewScene::Dictionary(scene) => dictionary::tree(scene),
        ViewScene::ListWithDetailText
        | ViewScene::ListWithDetailWrapped
        | ViewScene::ListWithDetailImage
        | ViewScene::ListWithDetailImageFailed => list_with_detail_tree(scene),
    };
    checked(tree)
}

/// A list of three entries beside the detail of the first, which the
/// launcher selects when the view opens.
fn list_with_detail_tree(scene: ViewScene) -> Tree {
    let entries = [
        ("meeting-notes", "Meeting notes", "Copied 2 minutes ago"),
        ("grocery-list", "Grocery list", "Copied yesterday"),
        ("address", "Address", "Copied last week"),
    ];
    let fact = |label: &str, value: &str| Fact {
        label: line(label),
        value: FactValue::Text(line(value)),
    };
    let (content, detail_facts) = match scene {
        ViewScene::ListWithDetailImage | ViewScene::ListWithDetailImageFailed => (
            // A picture alone takes the content's full width, as high as
            // its 4:3 asks.
            vec![Primitive::from(DivProps {
                sizing: Sizing {
                    size: Dimensions {
                        width: Size::Fraction(1.0),
                        height: Size::Auto,
                    },
                    shrink: 0.0,
                    aspect: Some(64.0 / 48.0),
                    ..Sizing::default()
                },
                children: vec![Primitive::from(ImageProps {
                    source: ImageSource::Key("photo".into()),
                    alt: Alt::Text(line("A gradient")),
                    fit: Default::default(),
                })],
                ..DivProps::default()
            })],
            vec![fact("Size", "64 × 48")],
        ),
        ViewScene::ListWithDetailWrapped => (
            vec![code(Code {
                wrap: true,
                ..Code::new(
                    "text",
                    Block::sanitized(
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
                     when we meet again next week and decide what ships.\n\nThe minutes \
                     go to the channel by Friday. Whoever takes them writes down every \
                     decision with the name of the person who owns it and the date it is \
                     due, and links the tickets that come out of it, so the next meeting \
                     starts from the list of what was promised instead of from memory.",
                    ),
                )
            })],
            vec![fact("Type", "Text"), fact("Copied", "2 minutes ago")],
        ),
        _ => (
            vec![
                text("Meeting notes", TextSize::Lg, Weight::Regular, Color::Text),
                code(Code::new(
                    "text",
                    Block::sanitized("- ship the detail pane\n- review the grid\n- write the docs"),
                )),
            ],
            Vec::new(),
        ),
    };
    let rows: Vec<Tree> = entries
        .iter()
        .map(|(key, title, subtitle)| {
            list_entry(entry(
                key,
                hero("document-text"),
                title,
                subtitle,
                Actions::new().primary("Copy", format!("copy {title}")),
            ))
        })
        .collect();
    // The detail as the clipboard history lays it out: over the pane's
    // whole height, the content in a scroll area, and under it the facts,
    // or without facts the room they would take below the content.
    let padding = |left, right, top, bottom| Edges {
        top,
        right,
        bottom,
        left,
    };
    let bottom = if detail_facts.is_empty() {
        DETAIL_PADDING
    } else {
        0.0
    };
    let content = kit_column(Column {
        gap: 12.0,
        padding: padding(DETAIL_PADDING, DETAIL_PADDING, DETAIL_PADDING, bottom),
        ..Column::new(content)
    });
    let mut parts =
        vec![scroll_area("detail-meeting-notes", vec![content]).scrolled_by_search_field()];
    if !detail_facts.is_empty() {
        parts.push(kit_column(Column {
            gap: 12.0,
            padding: padding(DETAIL_PADDING, DETAIL_PADDING, 12.0, DETAIL_PADDING),
            ..Column::new(vec![
                horizontal_divider(),
                facts(Facts {
                    layout: FactsLayout::Cells,
                    ..Facts::new(detail_facts)
                }),
            ])
        }));
    }
    let detail = kit_column(Column {
        fill: true,
        ..Column::new(parts)
    });
    list_with_detail(ListWithDetail {
        share: Share::TwoFifths,
        ..ListWithDetail::new(List::new("history", line("History"), rows), Some(detail))
    })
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

/// The session's update of `version`, with `tree`, or with the reason
/// the host refused one, covering the inputs up to `covered`.
fn scene_update(
    version: u64,
    tree: Option<Arc<ViewTree>>,
    refused: Option<&str>,
    covered: u64,
) -> ViewMessage {
    ViewMessage::Update {
        session: crate::ports::launcher::SessionId(1),
        version,
        tree,
        refused: refused.map(str::to_owned),
        failed: None,
        covered,
        effects: Vec::new(),
        stamp: None,
        gadget_initiated: false,
        entry: UpdateEntry::OpenUser,
        subscribes_selection: false,
        images: Default::default(),
    }
}

/// Draws `count` frames, each after the tasks the one before started: the
/// renderer lays a tree out in one frame, a list or grid takes its size
/// in the next, and the launcher's keys and image requests go by the
/// report of a frame already drawn.
fn draw_frames(cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>, count: usize) {
    for _ in 0..count {
        cx.run_until_parked();
        handle
            .update(cx, |_, window, cx| {
                window.simulate_next_frame(cx);
            })
            .expect("the window is open");
    }
    cx.run_until_parked();
}

/// The launcher on the view `scene` shows, opened by its query.
fn launcher_view(appearance: WindowAppearance, scene: ViewScene) -> RgbaImage {
    let backend = Arc::new(ViewFixtureBackend::default());
    let in_setup = Arc::clone(&backend);
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            // The confirmation scene asks, as a user who turned that on.
            settings.update(cx, |settings, cx| {
                settings.set::<torchsnap_base::settings::keys::ConfirmDestructive>(true, cx);
            });
            let services =
                LauncherServices::without_gadgets(in_setup, launcher_session, settings, cx)
                    .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query(scene_query(scene), window, cx);
                })
                .expect("the window is open");
            cx.run_until_parked();
            match scene {
                ViewScene::Busy => {
                    // The placeholder rows start their wait in the first
                    // frame that draws them; the busy delay is as long.
                    draw_frames(cx, handle, 1);
                    cx.advance_clock(
                        super::view::BUSY_DELAY.max(torchsnap_ui::loading::LOADING_DELAY),
                    );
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
                ViewScene::CalcPreview => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    draw_frames(cx, handle, 3);
                    // Down twice: onto the first, then the second history
                    // row, whose expression the field then shows.
                    for _ in 0..2 {
                        handle
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(
                                    Box::new(super::actions::MoveSelection(
                                        super::actions::ViewSelectionMove::Next,
                                    )),
                                    cx,
                                );
                            })
                            .expect("the window is open");
                        draw_frames(cx, handle, 1);
                    }
                    draw_frames(cx, handle, 2);
                }
                ViewScene::Calc
                | ViewScene::Sections
                | ViewScene::Empty
                | ViewScene::RowsDouble
                | ViewScene::CalcHint
                | ViewScene::CalcError
                | ViewScene::ListWithDetailText
                | ViewScene::ListWithDetailWrapped => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                }
                ViewScene::Dictionary(_) => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    // The footer names the selected actionable once frames
                    // have drawn it.
                    draw_frames(cx, handle, 3);
                }
                ViewScene::ListWithDetailImageFailed => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    // One frame lays out the picture's box, the next finds
                    // that the session holds no bytes for it.
                    draw_frames(cx, handle, 3);
                }
                ViewScene::PlaceholderSelected => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    draw_frames(cx, handle, 3);
                    // A page at a time, past the 50 rows the tree holds.
                    for _ in 0..8 {
                        handle
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(
                                    Box::new(super::actions::MoveSelection(
                                        super::actions::ViewSelectionMove::PageDown,
                                    )),
                                    cx,
                                );
                            })
                            .expect("the window is open");
                        draw_frames(cx, handle, 1);
                    }
                    draw_frames(cx, handle, 2);
                    cx.advance_clock(torchsnap_ui::loading::LOADING_DELAY);
                }
                ViewScene::ListWithDetailImage => {
                    let ViewMessage::Update {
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
                        ..
                    } = scene_update(1, Some(scene_tree(scene)), None, 0)
                    else {
                        unreachable!("built as an update");
                    };
                    let images = HashMap::from([(
                        ImageSource::Key("photo".into()),
                        Arc::<[u8]>::from(gradient_png()),
                    )]);
                    backend.deliver(ViewMessage::Update {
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
                    });
                    // One frame lays out the picture's box, the next asks
                    // for its decode, whose end draws it.
                    draw_frames(cx, handle, 3);
                }
                ViewScene::Placeholders => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    draw_frames(cx, handle, 3);
                    // The wheel over the list, down to the row at place
                    // 5 000, far past the 50 rows the tree holds.
                    let rows = 5_000.0 * EntrySize::Single.height();
                    handle
                        .update(cx, |_, window, cx| {
                            window.dispatch_event(
                                gpui::InputEvent::to_platform_input(gpui::ScrollEvent {
                                    position: point(px(WINDOW_WIDTH / 2.0), px(450.0)),
                                    delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-rows))),
                                    ..Default::default()
                                }),
                                cx,
                            );
                        })
                        .expect("the window is open");
                    // The placeholders start their wait in the first frame
                    // that draws them and show once it is over.
                    draw_frames(cx, handle, 2);
                    cx.advance_clock(torchsnap_ui::loading::LOADING_DELAY);
                }
                ViewScene::ListEnd => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    draw_frames(cx, handle, 3);
                    // Far more lines down than the list holds rows.
                    handle
                        .update(cx, |_, window, cx| {
                            window.dispatch_event(
                                gpui::InputEvent::to_platform_input(gpui::ScrollEvent {
                                    position: point(px(WINDOW_WIDTH / 2.0), px(450.0)),
                                    delta: gpui::ScrollDelta::Lines(point(0.0, -100.0)),
                                    ..Default::default()
                                }),
                                cx,
                            );
                        })
                        .expect("the window is open");
                    draw_frames(cx, handle, 2);
                }
                ViewScene::Grid | ViewScene::GridFull | ViewScene::GridFullEnd => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    // The keys take the grid's columns from a drawn frame.
                    draw_frames(cx, handle, 3);
                    // From the crab to the seal, which the caption names:
                    // the eighth cell of the short grid, the thirteenth of
                    // the long one.
                    let to_the_seal = if matches!(scene, ViewScene::Grid) {
                        7
                    } else {
                        12
                    };
                    for _ in 0..to_the_seal {
                        handle
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(
                                    Box::new(super::actions::MoveSelection(
                                        super::actions::ViewSelectionMove::Right,
                                    )),
                                    cx,
                                );
                            })
                            .expect("the window is open");
                        draw_frames(cx, handle, 1);
                    }
                    if matches!(scene, ViewScene::GridFullEnd) {
                        // Far more lines down than the grid holds rows.
                        handle
                            .update(cx, |_, window, cx| {
                                window.dispatch_event(
                                    gpui::InputEvent::to_platform_input(gpui::ScrollEvent {
                                        position: point(px(WINDOW_WIDTH / 2.0), px(450.0)),
                                        delta: gpui::ScrollDelta::Lines(point(0.0, -100.0)),
                                        ..Default::default()
                                    }),
                                    cx,
                                );
                            })
                            .expect("the window is open");
                        draw_frames(cx, handle, 3);
                    }
                }
                ViewScene::Confirm => {
                    backend.deliver(scene_update(1, Some(scene_tree(scene)), None, 0));
                    // The tree has to be painted before its action runs.
                    draw_frames(cx, handle, 3);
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
                    // The dialog takes focus once its first frame is drawn.
                    draw_frames(cx, handle, 2);
                }
            }
            cx.run_until_parked();
        },
    ))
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
        source: gid("fixture"),
        id: (*title).into(),
        title: (*title).into(),
        subtitle: Some((*subtitle).into()),
        icon: Some(Icon::HeroIcon((*icon).into())),
        score: 1000 - index as u32,
        title_positions: vec![0, 1],
        subtitle_positions: Vec::new(),
        actions: ALL_SLOTS.iter().map(|s| Action::unlabeled(*s)).collect(),
    })
    .collect()
}

fn launcher_image(appearance: WindowAppearance) -> RgbaImage {
    launcher_scene(appearance, "ca", None, false)
}

/// One row of each kind of icon: a Heroicon, an emoji, a picture, a
/// picture that does not load, and a row whose title and subtitle are too
/// long for it.
fn icon_kind_entries() -> Vec<SourcedEntry> {
    let rows = [
        (
            "Calculator",
            "A Heroicon",
            Icon::HeroIcon("calculator".into()),
        ),
        ("Calendar", "An emoji", Icon::Emoji("📅".into())),
        (
            "Camera roll",
            "A picture",
            Icon::AssetIcon(GRADIENT_ICON.into()),
        ),
        (
            "Cache cleaner",
            "A picture that does not load",
            Icon::AssetIcon("missing.png".into()),
        ),
        (
            "Captain's log of the long voyage around the cape, with every stop and every storm on the way",
            "A title and a subtitle too long for the row: both end in an ellipsis where the row ends, \
             and neither wraps onto a second line",
            Icon::HeroIcon("book-open".into()),
        ),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(index, (title, subtitle, icon))| SourcedEntry {
            source: gid("fixture"),
            id: title.into(),
            title: title.into(),
            subtitle: Some(subtitle.into()),
            icon: Some(icon),
            score: 1000 - index as u32,
            title_positions: vec![0, 1],
            subtitle_positions: Vec::new(),
            actions: vec![Action::unlabeled(Slot::Primary)],
        })
        .collect()
}

/// The launcher over [`icon_kind_entries`], once the picture is decoded.
fn launcher_icon_kinds(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(icon_kind_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx);
                })
                .expect("the window is open");
            // The rows ask for their pictures, the decodes finish, and the
            // rows draw what they got.
            draw_frames(cx, handle, 3);
        },
    ))
}

#[test]
fn launcher_icon_kinds_screenshot() {
    check_both("launcher-icon-kinds", launcher_icon_kinds);
}

/// The launcher after typing `query`, with the mascot info overlay showing
/// `mascot_info` when given and, for `over_the_footer`, the pointer on the
/// footer's right end, where the list of the hidden hints opens. Reduced
/// motion shows the overlay without its fade.
fn launcher_scene(
    appearance: WindowAppearance,
    query: &'static str,
    mascot_info: Option<&'static str>,
    over_the_footer: bool,
) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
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
            if over_the_footer {
                cx.run_until_parked();
                let card = handle
                    .update(cx, |launcher, _, _| launcher.card_bounds.get())
                    .expect("the window is open")
                    .expect("the card was drawn");
                let position = gpui::point(card.right() - px(40.), card.bottom() - px(20.));
                cx.update_window((*handle).into(), |_, window, cx| {
                    window.dispatch_event(
                        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers: gpui::Modifiers::none(),
                        }),
                        cx,
                    );
                })
                .expect("the window is open");
                cx.run_until_parked();
            }
        },
    ))
}

/// The launcher asking before it empties the trash: a one-row list, the
/// shortest card a question opens over.
fn launcher_row_confirm(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            settings.update(cx, |settings, cx| {
                settings.set::<torchsnap_base::settings::keys::ConfirmDestructive>(true, cx);
            });
            let empty_trash = SourcedEntry {
                source: gid("fixture"),
                id: "empty-trash".into(),
                title: "Empty Trash".into(),
                subtitle: Some("System command".into()),
                icon: Some(Icon::HeroIcon("trash".into())),
                score: 1000,
                title_positions: (0..5).collect(),
                subtitle_positions: Vec::new(),
                actions: vec![Action::labeled(Slot::Primary, "Empty").destructive()],
            };
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(vec![empty_trash])),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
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
    ))
}

#[test]
fn launcher_row_confirm_screenshot() {
    check_both("launcher-row-confirm", launcher_row_confirm);
}

/// The launcher with results under the notice about a damaged
/// `settings.json`.
fn launcher_startup_notice(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            launcher_session.update(cx, |session, cx| {
                session.set_settings_recovery(
                    PathBuf::from("/Users/ada/Library/Application Support/app.torchsnap/settings.json.broken-20261117-101500"),
                    cx,
                );
            });
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
        },
    ))
}

/// The launcher with results under the notice about gadgets that crashed
/// and were turned off, one `(id, cause)` per gadget. Without `with_results`
/// no entry answers the query.
fn launcher_crash_notice(
    appearance: WindowAppearance,
    crashed: &'static [(&'static str, &'static str)],
    with_results: bool,
) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let fake = FakeGadgets::new(vec![
                native("clipboard-manager", "Clipboard"),
                native("app-launcher", "App Launcher"),
                native("weather", "Weather"),
                native("notes", "Notes"),
            ]);
            fake.set_crashes(crashed.iter().copied());
            let gadgets = gadgets_model(fake, settings.clone(), cx);
            cx.set_global(
                LauncherServices::new(
                    Arc::new(FixtureBackend(if with_results {
                        fixture_entries()
                    } else {
                        Vec::new()
                    })),
                    launcher_session,
                    settings,
                    gadgets,
                )
                .on_test_executor(),
            );
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
        },
    ))
}

const ONE_CRASH: &[(&str, &str)] = &[(
    "app-launcher",
    "call the gadget's search(): wasm trap: wasm `unreachable` instruction executed",
)];

const FOUR_CRASHES: &[(&str, &str)] = &[
    ("app-launcher", "wasm trap"),
    ("clipboard-manager", "wasm trap"),
    ("notes", "wasm trap"),
    ("weather", "wasm trap"),
];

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
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let store = crate::test_support::settings::FakeSettings::new([]);
            store.fail_saves();
            let settings = make_settings(store, cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx)
                })
                .expect("the window is open");
            let settings = cx.update(|cx| super::session::services(cx).settings.clone());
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
    ))
}

/// The launcher with results and `line` in the footer, as a gadget's
/// `show-message` or the dropped key press of a changed row leaves it.
fn launcher_footer_line(
    appearance: WindowAppearance,
    line: fn() -> super::FooterLine,
) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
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
    ))
}

/// The launcher with results and a mascot, held at `alpha` of its fade.
fn launcher_faded(appearance: WindowAppearance, alpha: f32) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut launcher = Launcher::new(window, cx);
                launcher.mascot = Some(fixture_mascot());
                launcher
            })
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx);
                    torchsnap_ui::motion::hold_alpha(window, alpha, cx);
                })
                .expect("the window is open");
        },
    ))
}

/// A flat disc standing in for a mascot, drawn in a colour that tells it
/// from the card.
fn fixture_mascot() -> PreparedMascot {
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
    PreparedMascot {
        mode: MascotMode::Sidekick,
        variant: "fixture".into(),
        info: None,
        image: Arc::new(torchsnap_ui::image::render_image_from_rgba(pixels)),
        file_size: EDGE,
        random: false,
    }
}

/// The plain Snappy at `scale`, as the launcher decodes it.
fn snappy(mode: MascotMode, scale: f32) -> PreparedMascot {
    let store = crate::test_support::mascot_set::dir_store();
    let data = MascotData::load(&store).expect("the checkout has the export");
    let file_size = mascot::file_size_for(mode.size(), scale);
    let name = mascot::image_name(ORIGINAL, file_size);
    PreparedMascot {
        mode,
        variant: ORIGINAL.into(),
        info: data.info(ORIGINAL).cloned(),
        image: mascot::decode(&store, &name, mode == MascotMode::Sidekick)
            .expect("the export has the file"),
        file_size,
        random: false,
    }
}

/// The empty launcher `seconds` after its opening number `openings` of a
/// winter, or `leaving_for` seconds into its close after that.
fn launcher_in_snow(
    appearance: WindowAppearance,
    mode: MascotMode,
    openings: u32,
    seconds: f32,
    leaving_for: Option<f32>,
) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(fixture_entries())),
                launcher_session,
                settings.clone(),
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
            let january = || {
                "2027-01-10T20:00:00+01:00[+01:00]"
                    .parse()
                    .expect("a valid time")
            };
            super::snow::init(settings, Arc::default(), january, cx);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    let scale = window.scale_factor();
                    launcher.mascot = Some(snappy(mode, scale));
                    for _ in 0..openings {
                        let figure = launcher.mascot.as_ref().map(super::window::standing);
                        launcher.snow = super::snow::begin(figure, scale, window, cx);
                    }
                })
                .expect("the window is open");
            cx.advance_clock(std::time::Duration::from_secs_f32(seconds));
            if let Some(seconds) = leaving_for {
                handle
                    .update(cx, |launcher, _, cx| {
                        launcher.snow.as_mut().expect("it snows").leave(cx)
                    })
                    .expect("the window is open");
                cx.advance_clock(std::time::Duration::from_secs_f32(seconds));
            }
            handle
                .update(cx, |_, _, cx| cx.notify())
                .expect("the window is open");
        },
    ))
}

#[test]
fn launcher_snow() {
    check_both("launcher-snow", |appearance| {
        launcher_in_snow(appearance, MascotMode::Center, 9, 6.0, None)
    });
}

#[test]
fn launcher_snow_sidekick() {
    check_both("launcher-snow-sidekick", |appearance| {
        launcher_in_snow(appearance, MascotMode::Sidekick, 12, 6.0, None)
    });
}

/// Full snow on its way over the card's sides.
#[test]
fn launcher_snow_slides() {
    check_both("launcher-snow-slides", |appearance| {
        launcher_in_snow(appearance, MascotMode::Center, 12, 6.0, Some(0.36))
    });
}

/// GPUI draws a frame as BGRA, so the disc must reach the renderer the way
/// a decoded mascot does, or its orange is drawn blue.
#[test]
fn the_fixture_mascot_is_drawn_in_its_own_colour() {
    let mascot = fixture_mascot();
    let pixels = torchsnap_ui::image::rgba_from_render_image(&mascot.image)
        .expect("the fixture has one frame");
    let centre = pixels.width() / 2;
    assert_eq!(
        pixels.get_pixel(centre, centre),
        &image::Rgba([230, 90, 40, 255])
    );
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
fn launcher() {
    check_both("launcher", launcher_image);
}

#[test]
fn launcher_hints_open() {
    check_both("launcher-hints-open", |appearance| {
        launcher_scene(appearance, "ca", None, true)
    });
}

#[test]
fn launcher_startup_notice_screenshot() {
    check_both("launcher-startup-notice", launcher_startup_notice);
}

#[test]
fn launcher_crash_notice_screenshot() {
    check_both("launcher-crash-notice", |appearance| {
        launcher_crash_notice(appearance, ONE_CRASH, true)
    });
}

/// The notice is the last row of the card when nothing matches: its bottom
/// edge is the card's rounded one.
#[test]
fn launcher_crash_notice_without_results() {
    check_both("launcher-crash-notice-no-results", |appearance| {
        launcher_crash_notice(appearance, ONE_CRASH, false)
    });
}

#[test]
fn launcher_crash_notice_plural() {
    check_both("launcher-crash-notice-plural", |appearance| {
        launcher_crash_notice(appearance, TWO_CRASHES, true)
    });
}

/// More notices than have rows: the third row counts the rest.
#[test]
fn launcher_crash_notice_more() {
    check_both("launcher-crash-notice-more", |appearance| {
        launcher_crash_notice(appearance, FOUR_CRASHES, true)
    });
}

fn gadget_message() -> super::FooterLine {
    super::FooterLine::error("Calculator: the lookup of the exchange rates failed")
}

fn changed_row_notice() -> super::FooterLine {
    super::FooterLine::warning(super::CHANGED_NOTICE)
}

#[test]
fn launcher_gadget_message() {
    check_both("launcher-gadget-message", |appearance| {
        launcher_footer_line(appearance, gadget_message)
    });
}

#[test]
fn launcher_changed_row_notice() {
    check_both("launcher-changed-row-notice", |appearance| {
        launcher_footer_line(appearance, changed_row_notice)
    });
}

#[test]
fn launcher_save_failed_screenshot() {
    check_both("launcher-save-failed", launcher_save_failed);
}

#[test]
fn launcher_save_retrying() {
    check_both("launcher-save-retrying", |appearance| {
        launcher_save_scene(appearance, true)
    });
}

/// The overlay over a card full of result rows, in both themes with the
/// same query so the pair compares.
#[test]
fn launcher_mascot_info() {
    check_both("launcher-mascot-info", |appearance| {
        launcher_scene(appearance, "ca", Some(super::tests::LONG_ALT), false)
    });
}

#[test]
fn launcher_half_faded() {
    check_both("launcher-fade-half", |appearance| {
        launcher_faded(appearance, 0.5)
    });
}

/// The calculator's answer above the rows, selected.
#[test]
fn launcher_inline_screenshot() {
    check_both("launcher-inline", |appearance| {
        launcher_inline(appearance, fixture_answer, 0)
    });
}

/// The calculator's answer above the rows, with the first row selected.
#[test]
fn launcher_inline_row_selected() {
    check_both("launcher-inline-row-selected", |appearance| {
        launcher_inline(appearance, fixture_answer, 1)
    });
}

/// An inline view taller than the frame, clipped at its tallest.
#[test]
fn launcher_inline_long() {
    check_both("launcher-inline-long", |appearance| {
        launcher_inline(appearance, fixture_long_view, 0)
    });
}

#[test]
fn launcher_view_placeholders() {
    check_both("launcher-view-placeholders", |appearance| {
        launcher_view(appearance, ViewScene::Placeholders)
    });
}

#[test]
fn launcher_view_placeholder_selected() {
    check_both("launcher-view-placeholder-selected", |appearance| {
        launcher_view(appearance, ViewScene::PlaceholderSelected)
    });
}

#[test]
fn launcher_view_list_with_detail_image_failed() {
    check_both(
        "launcher-view-list-with-detail-image-failed",
        |appearance| launcher_view(appearance, ViewScene::ListWithDetailImageFailed),
    );
}

#[test]
fn launcher_view_list_end() {
    check_both("launcher-view-list-end", |appearance| {
        launcher_view(appearance, ViewScene::ListEnd)
    });
}

#[test]
fn launcher_view_grid() {
    check_both("launcher-view-grid", |appearance| {
        launcher_view(appearance, ViewScene::Grid)
    });
}

#[test]
fn launcher_view_grid_full() {
    check_both("launcher-view-grid-full", |appearance| {
        launcher_view(appearance, ViewScene::GridFull)
    });
}

#[test]
fn launcher_view_grid_full_end() {
    check_both("launcher-view-grid-full-end", |appearance| {
        launcher_view(appearance, ViewScene::GridFullEnd)
    });
}

/// The scene's caption keeps the picker's sizes, which
/// `gadgets/app-torchsnap-emoji-picker` tests on its own tree: `base` lines in a row
/// of 28 points.
#[test]
fn the_grid_scenes_caption_has_the_pickers_sizes() {
    let Primitive::Div(caption) = emoji_caption(":seal:", Vec::new(), "seal", Vec::new()) else {
        panic!("the caption is a row");
    };
    assert_eq!(caption.sizing.size.height, Size::Points(28.0));
    let sizes: Vec<_> = caption
        .children
        .iter()
        .map(|line| match line {
            Primitive::Text(text) => text.size,
            other => panic!("a caption line is a text, got {other:?}"),
        })
        .collect();
    assert_eq!(sizes, [TextSize::Base, TextSize::Base]);
}

#[test]
fn launcher_view_rows_double() {
    check_both("launcher-view-rows-double", |appearance| {
        launcher_view(appearance, ViewScene::RowsDouble)
    });
}

#[test]
fn launcher_view_calc() {
    check_both("launcher-view-calc", |appearance| {
        launcher_view(appearance, ViewScene::Calc)
    });
}

#[test]
fn launcher_view_calc_preview() {
    check_both("launcher-view-calc-preview", |appearance| {
        launcher_view(appearance, ViewScene::CalcPreview)
    });
}

#[test]
fn launcher_view_sections() {
    check_both("launcher-view-sections", |appearance| {
        launcher_view(appearance, ViewScene::Sections)
    });
}

#[test]
fn launcher_view_empty() {
    check_both("launcher-view-empty", |appearance| {
        launcher_view(appearance, ViewScene::Empty)
    });
}

#[test]
fn launcher_view_busy() {
    check_both("launcher-view-busy", |appearance| {
        launcher_view(appearance, ViewScene::Busy)
    });
}

#[test]
fn launcher_view_confirm() {
    check_both("launcher-view-confirm", |appearance| {
        launcher_view(appearance, ViewScene::Confirm)
    });
}

#[test]
fn launcher_view_error() {
    check_both("launcher-view-error", |appearance| {
        launcher_view(appearance, ViewScene::Error)
    });
}

#[test]
fn launcher_view_calc_hint() {
    check_both("launcher-view-calc-hint", |appearance| {
        launcher_view(appearance, ViewScene::CalcHint)
    });
}

#[test]
fn launcher_view_calc_error() {
    check_both("launcher-view-calc-error", |appearance| {
        launcher_view(appearance, ViewScene::CalcError)
    });
}

#[test]
fn launcher_view_list_with_detail_text() {
    check_both("launcher-view-list-with-detail-text", |appearance| {
        launcher_view(appearance, ViewScene::ListWithDetailText)
    });
}

#[test]
fn launcher_view_list_with_detail_wrapped() {
    check_both("launcher-view-list-with-detail-wrapped", |appearance| {
        launcher_view(appearance, ViewScene::ListWithDetailWrapped)
    });
}

#[test]
fn launcher_view_list_with_detail_image() {
    check_both("launcher-view-list-with-detail-image", |appearance| {
        launcher_view(appearance, ViewScene::ListWithDetailImage)
    });
}

// The dictionary gadget's launcher view.

#[test]
fn launcher_view_dictionary_not_installed() {
    check_both("launcher-view-dictionary-not-installed", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::NotInstalled),
        )
    });
}

#[test]
fn launcher_view_dictionary_importing() {
    check_both("launcher-view-dictionary-importing", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::Importing),
        )
    });
}

#[test]
fn launcher_view_dictionary_downloading() {
    check_both("launcher-view-dictionary-downloading", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::Downloading),
        )
    });
}

#[test]
fn launcher_view_dictionary_import_failed() {
    check_both("launcher-view-dictionary-import-failed", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::ImportFailed),
        )
    });
}

#[test]
fn launcher_view_dictionary_hint() {
    check_both("launcher-view-dictionary-hint", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::Hint),
        )
    });
}

#[test]
fn launcher_view_dictionary_no_hit() {
    check_both("launcher-view-dictionary-no-hit", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::NoHit),
        )
    });
}

#[test]
fn launcher_view_dictionary_laufen() {
    check_both("launcher-view-dictionary-laufen", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::Laufen),
        )
    });
}

#[test]
fn launcher_view_dictionary_run() {
    check_both("launcher-view-dictionary-run", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::Run),
        )
    });
}

#[test]
fn launcher_view_dictionary_more_hits() {
    check_both("launcher-view-dictionary-more-hits", |appearance| {
        launcher_view(
            appearance,
            ViewScene::Dictionary(dictionary::DictScene::MoreHits),
        )
    });
}

/// Two results that run nothing, such as a gadget's "service not running"
/// notice, so the card has no footer under them.
fn informational_entries() -> Vec<SourcedEntry> {
    let mut entries = icon_kind_entries();
    entries.truncate(2);
    for entry in &mut entries {
        entry.actions = Vec::new();
    }
    entries
}

/// The launcher over [`informational_entries`] with the last row
/// selected, which then stands in the card's bottom corners.
fn launcher_last_row_without_footer(appearance: WindowAppearance) -> RgbaImage {
    capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::tests::test_settings(cx);
            let services = LauncherServices::without_gadgets(
                Arc::new(FixtureBackend(informational_entries())),
                launcher_session,
                settings,
                cx,
            )
            .on_test_executor();
            cx.set_global(services);
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query("ca", window, cx);
                })
                .expect("the window is open");
            draw_frames(cx, handle, 3);
            handle
                .update(cx, |launcher, _, cx| {
                    launcher.list.move_by(1, 2);
                    cx.notify();
                })
                .expect("the window is open");
            draw_frames(cx, handle, 3);
        },
    ))
}

#[test]
fn launcher_last_row_without_footer_screenshot() {
    check_both(
        "launcher-last-row-without-footer",
        launcher_last_row_without_footer,
    );
}
