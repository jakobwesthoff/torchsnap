// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher view: search row, result list, footer and mascot on one
//! card, the card at the top of a transparent window with room for the
//! tallest card, its shadow and the mascot. The window keeps its frame
//! while it shows; only the card inside changes.
//!
//! Behaviour follows the React launcher (`src/launcher/Launcher.tsx` and
//! its hooks, at `7181e771`); the measurements follow its Tailwind classes, noted next to
//! each block here and in the components (`crate::shared::launcher_parts`) the view
//! is built from. The view's `render` only reads: the list's page and
//! icon decodes follow the content from an observer, and the frame signal
//! for the control channel comes from a next-frame callback.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui_kit::{Icon, Slot};

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, KeyContext, MouseButton, OperatingSystem,
    Pixels, ScrollEvent, Subscription, Task, Window, canvas, prelude::*, px,
};

use torchsnap_control::snapshot::{LauncherSnapshot, SnapshotEntry, SnapshotView};

use self::root::LauncherRoot;
use torchsnap_base::settings::keys;
use torchsnap_gadget_runtime::manifest::{EntryRef, GadgetId};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::layout::{Card, HintAction, SearchRow};
use torchsnap_ui::motion;

use crate::app_state::AppState;
use crate::location::TimezoneCoordinates;
use crate::models::gadgets::{
    GadgetsModel, crash_notice_plural_text, crash_notice_text, load_failure_text,
};
use crate::models::launcher_jobs::IconLoad;
use crate::models::launcher_session::LauncherSession;
use crate::models::opener_jobs::OpenerJobs;
use crate::models::settings::{SaveState, SettingsModel};
use crate::ports::launcher::{
    Action, InlineView, LauncherPort, PostAction, SearchHandle, SearchMessage, SourcedEntry,
};
use crate::shared::launcher_parts::icons::{IconCache, IconKey, template_icon_file};
use crate::shared::launcher_parts::mascot;
use crate::shared::launcher_parts::mascot_info_overlay::MascotInfoOverlay;
use crate::shared::launcher_parts::slots::{self, FooterState};
use crate::shared::launcher_parts::{
    LauncherFooter, LauncherMascot, LauncherNotice, ResultRow, search_row,
};
use crate::shell::registry::{self, LauncherControl};
use crate::shell::spec::WindowId;
use crate::view_trace::{self, Detail, Step};
use mascot_lifecycle::PreparedMascot;
use results::{HoverGate, ListState, PAGE_SIZE, ResultSet};
use torchsnap_ui::text::text_field::{TextField, TextFieldEvent};
use torchsnap_ui::text::time_format::{SystemClock, TimeSource};
use torchsnap_ui::theme;
use torchsnap_ui_kit::components::MAX_CARD_HEIGHT;

mod actions;
mod announce;
mod confirm;
mod escape;
mod gadget_effects;
mod inline_owner;
#[cfg(test)]
mod inline_tests;
mod inline_view;
#[cfg(test)]
mod jobs_tests;
mod mascot_data;
mod mascot_lifecycle;
mod notice_bar;
pub mod placement;
pub mod results;
mod results_panel;
mod root;
#[cfg(test)]
mod row_confirm_tests;
#[cfg(test)]
mod screenshots;
pub mod session;
mod snow;
mod view;
mod view_excerpts;
mod view_handler;
mod view_panel;
mod view_stack;
mod window;

pub(crate) use actions::DETAIL_OVERFLOW;
pub use actions::bindings;
use actions::{LAUNCHER_CONTEXT, LEFT_RIGHT_TAKEN};
pub use gadget_effects::apply as apply_gadget_effects;
pub use view_stack::show_with_view;

// =========================================================
// Geometry (analysis section 4.3, `src/launcher/layout.ts` at `7181e771`)
// =========================================================

/// `w-[680px]`.
pub const CARD_WIDTH: f32 = 680.0;
/// Room beside and below the card for its shadow.
const SHADOW_PADDING: f32 = 64.0;
pub const WINDOW_WIDTH: f32 = CARD_WIDTH + 2.0 * SHADOW_PADDING;
/// Headroom above the card for the 192 px mascot whose feet reach 10.1 px
/// into the card, and 16 px of air above it for the snow on its head.
pub const CARD_TOP_OFFSET: f32 = 192.0 - 10.1 + 16.0;

/// A card with `rows` result rows, a footer and a notice of `notice`
/// points. The footer is one line high whatever its hints.
fn full_page_card(notice: f32, rows: usize) -> f32 {
    SearchRow::HEIGHT + notice + 1.0 + rows as f32 * ResultRow::HEIGHT + LauncherFooter::HEIGHT
}

/// The window's height before it is placed on a screen: room for a card
/// with a full page of rows, which is the size of ADR 11.
fn unplaced_window_height() -> f32 {
    CARD_TOP_OFFSET + full_page_card(0.0, PAGE_SIZE) + SHADOW_PADDING
}

/// The built-in entry that opens the console, as the core's commands
/// gadget names it.
const DEVELOPER_TOOLS_SOURCE: &str = "app-torchsnap-builtin-commands";
const DEVELOPER_TOOLS_ID: &str = "devtools";

/// The "Developer Tools" entry, which has no console to open while the dev
/// console is off.
fn is_developer_tools(entry: &SourcedEntry) -> bool {
    entry.source.as_str() == DEVELOPER_TOOLS_SOURCE && entry.id.as_str() == DEVELOPER_TOOLS_ID
}

/// The icon cache holds about four screens of rows.
const ICON_CACHE_CAPACITY: usize = 4 * PAGE_SIZE;

// =========================================================
// State
// =========================================================

/// What the footer says when a key press meant for a row or an inline
/// view that changed under the selection was dropped.
const CHANGED_NOTICE: &str = "Changed, press again";

/// How long a row or inline view that changed under the selection is not
/// run. A key press that was meant for what was there before lands
/// within this time.
const CHANGE_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// How long the footer shows a gadget's note, unless a key clears it
/// first.
const NOTE_DURATION: std::time::Duration = std::time::Duration::from_secs(4);

/// Whether `a` and `b` show the user the same inline view: what they read
/// and what they can do with it. The serial names a showing, not a view.
fn same_view(a: &InlineView, b: &InlineView) -> bool {
    a.owner == b.owner
        && a.key == b.key
        && a.title == b.title
        && a.actions == b.actions
        && a.content == b.content
}

/// Whether `a` and `b` show the user the same row: what they read and what
/// they can do with it.
fn same_row(a: &SourcedEntry, b: &SourcedEntry) -> bool {
    a.source == b.source
        && a.id == b.id
        && a.title == b.title
        && a.subtitle == b.subtitle
        && a.actions == b.actions
}

/// The running search: dropping it drops the pump (stale batches never
/// apply) and the backend handle (the backend stops working on it).
struct ActiveSearch {
    _pump: Task<()>,
    _handle: SearchHandle,
}

/// The inline view on screen. A new query keeps the previous query's view
/// until the new search names its own or ends, so typing does not flash
/// the frame away; until then the view is `stale` and cannot be selected
/// or run.
struct ShownInline {
    view: Arc<InlineView>,
    /// What the renderer draws of the view (`inline_view::tree`), built
    /// once and shared with each frame, so drawing does not copy the
    /// content.
    tree: Arc<torchsnap_ui_kit::Primitive<String>>,
    /// The picture icons of the content with the sides they are drawn at,
    /// walked once for the frames that draw it.
    icons: Arc<[(torchsnap_ui_kit::Icon, f32)]>,
    stale: bool,
}

/// Where the selection is: on the inline view, or on the row
/// `ListState::selected` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Inline,
    Row,
}

/// The inline frame's height as GPUI last laid it out, and the view it was
/// laid out for.
#[derive(Debug, Clone, PartialEq)]
struct InlineMeasure {
    owner: GadgetId,
    key: String,
    height: f32,
}

/// What an action runs on: a row, or the inline view in the showing the
/// key press meant.
#[derive(Debug, Clone)]
enum Address {
    Row {
        entry: EntryRef,
    },
    Inline {
        owner: GadgetId,
        key: String,
        serial: u64,
    },
}

/// A row or the inline view, as far as running one of its actions goes.
#[derive(Debug, Clone)]
struct Runnable {
    address: Address,
    /// What the footer names it by when its action fails.
    title: String,
    actions: Vec<Action>,
    /// The row as the user saw it, which a click carries from the frame
    /// that drew it.
    shown: Option<SourcedEntry>,
}

impl Runnable {
    fn row(entry: &SourcedEntry) -> Self {
        Self {
            address: Address::Row {
                entry: entry.entry_ref(),
            },
            title: entry.title.clone(),
            actions: entry.actions.clone(),
            shown: Some(entry.clone()),
        }
    }

    fn inline(view: &InlineView) -> Self {
        Self {
            address: Address::Inline {
                owner: view.owner.clone(),
                key: view.key.clone(),
                serial: view.serial,
            },
            title: view.title.clone(),
            actions: view.actions.clone(),
            shown: None,
        }
    }
}

/// How the footer's line asks for attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FooterLevel {
    /// Something did not work.
    Error,
    /// The user has to do something again.
    Warning,
}

/// The line the footer shows in place of the hints, until the next key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FooterLine {
    level: FooterLevel,
    text: String,
}

impl FooterLine {
    fn error(text: impl Into<String>) -> Self {
        Self {
            level: FooterLevel::Error,
            text: text.into(),
        }
    }

    fn warning(text: impl Into<String>) -> Self {
        Self {
            level: FooterLevel::Warning,
            text: text.into(),
        }
    }
}

/// A gadget the launcher notice reports.
struct GadgetProblem {
    /// What dismissing the notice remembers the problem by.
    key: String,
    line: String,
    kind: ProblemKind,
}

/// What went wrong with a gadget the notice reports.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProblemKind {
    /// Its start failed.
    Start,
    /// It crashed and was turned off.
    Crash,
    /// The loader skipped it.
    Load,
}

pub struct Launcher {
    focus_handle: FocusHandle,
    /// Keeps Tab and Shift+Tab among the card's controls: the field, a
    /// notice's buttons and what a view's content offers.
    trap: torchsnap_ui::overlay::focus_trap::FocusTrap,
    /// The destructive action that waits for the user's confirmation.
    confirm: Option<confirm::Confirmation>,
    /// Whether the last frame drew a confirmation. The frame after it
    /// closed, however it closed, gives focus back to the field.
    confirmation_drawn: bool,
    /// The keyboard of the waiting confirmation's dialog: the selected
    /// button and the focus of the two.
    confirm_keys: confirm::ConfirmKeys,
    input: Entity<TextField>,
    /// The text the current search runs for.
    query: String,
    results: ResultSet,
    list: ListState,
    /// What the wheel over the results has moved short of a whole row.
    row_steps: torchsnap_ui::scroll::RowSteps,
    /// The gadget-drawn view above the rows, if a gadget offers one.
    inline: Option<ShownInline>,
    /// The gadget's view that shows in the result list's place, while the
    /// field starts with its prefix.
    view: Option<view::OpenedView>,
    /// How the result list came about: a typed search prefix or none.
    search_activation: escape::Activation,
    /// What Escape goes back to from a view an action or a view opened.
    stack: Vec<view_stack::StackLevel>,
    /// The row to select when a Back's search brings it again.
    remembered_row: Option<EntryRef>,
    stop: Stop,
    /// The user moved the selection since the query last changed. Until
    /// then the selection follows the best answer: the inline view when
    /// there is one, else the first row.
    user_moved: bool,
    inline_measure: Option<InlineMeasure>,
    /// The last frame of the inline view's content, which holds the boxes
    /// its pictures are decoded for.
    inline_report: torchsnap_ui::primitive::report::FrameReport,
    /// The pictures the inline view's last frame drew, by path, against
    /// which the next frame tells a picture it drew on its way although
    /// the launcher held it.
    inline_drawn_images: HashMap<gpui::SharedString, crate::views::content_images::ImageRequest>,
    /// Where the inline view's times read the present.
    time_source: Arc<dyn TimeSource>,
    /// The tallest card the window holds, fixed when the window is
    /// placed. `None` until then, and then the list shows a full page.
    card_height: Option<f64>,
    hover: HoverGate,
    /// A search was started and its `Done` has not arrived.
    searching: bool,
    search: Option<ActiveSearch>,
    /// The footer's line in place of the hints: an error for the last
    /// action that did not run to an end, `<title> failed: <message>` (ADR
    /// 0006), a view's trouble, or a gadget's message; a warning for a key press
    /// that was dropped because what it meant had just changed.
    footer_line: Option<FooterLine>,
    /// When a refresh last changed the row that is selected, so an Enter
    /// meant for the old row does not run the new one.
    rows_changed_at: Option<std::time::Instant>,
    /// When a refresh changed the inline view under the selection: gave
    /// it other content, or brought it in place of the selected row. A key
    /// press meant for what was selected before runs nothing. A view the
    /// search itself answers follows the user's key and holds nothing back.
    inline_changed_at: Option<std::time::Instant>,
    /// Takes the note in the footer away after [`NOTE_DURATION`]. A newer note
    /// replaces it, and with it the older note's timer.
    note_timer: Option<Task<()>>,
    /// The line that names gadgets which failed to start, until the
    /// user dismisses it. `None` while no gadget has failed.
    notice: Option<String>,
    /// Where the damaged `settings.json` of this start was moved to, until
    /// the user dismisses the notice about it. It takes the notice's place
    /// before the gadgets' one. The session model keeps it across windows.
    recovery: Option<PathBuf>,
    /// Why the settings could not be saved and whether a Retry runs, until
    /// a save succeeds or the user dismisses the notice. It comes after the
    /// recovery notice and before the gadgets' one.
    save_failure: Option<SaveState>,
    session: Option<Entity<LauncherSession>>,
    /// Where the failed gadgets come from; absent without the model.
    gadgets: Option<Entity<GadgetsModel>>,
    icons: IconCache,
    /// The icon loads in flight. A launcher that closes drops them, and a
    /// load that has not started its job by then never starts it.
    icon_tasks: HashMap<IconKey, Task<()>>,
    /// The decoded pictures of the open view's image nodes.
    content_images: Entity<crate::views::content_images::ContentImages>,
    /// Icons marked loading in `icons` that no task is loading: the image
    /// pool had no room or kept the job waiting, or the row left the view
    /// before the load ended. The next `request_visible_icons` starts them
    /// again for the rows in view. The cache cannot take a key back out of
    /// the loading state, so the key stays there, and the row shows the
    /// fallback icon.
    icons_to_ask_again: HashSet<IconKey>,
    /// A frame was drawn since the last `prepare_show`. The control
    /// channel's `content_visible` waits for it.
    rendered_since_show: bool,
    /// The mascot this window shows. The window owns the decoded image, so
    /// it is dropped with the window, however the window goes away.
    mascot: Option<PreparedMascot>,
    /// What this opening shows of the winter's snow.
    snow: Option<snow::Snow>,
    /// The alt text of the mascot, shown over the card after a double
    /// click on it.
    mascot_info: Entity<MascotInfoOverlay>,
    /// Where the last frame drew the card, in window coordinates: the area
    /// a view's overlay darkens, search row and footer included. A frame
    /// is laid out only after its tree is built, so the overlay takes the
    /// card of the frame before.
    card_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The icon in the control channel's `<kind>:<value>` form.
fn snapshot_icon(icon: &Icon) -> String {
    match icon {
        Icon::HeroIcon(name) => format!("heroicon:{name}"),
        Icon::AssetIcon(path) => format!("asset:{path}"),
        Icon::Emoji(emoji) => format!("emoji:{emoji}"),
        Icon::DataUrl(url) => url.clone(),
        Icon::AppIcon(identifier) => format!("app-icon:{identifier}"),
    }
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The window has no titlebar, so the title is only what assistive
        // technology reads when the panel appears.
        window.set_window_title(WindowId::Launcher.title());
        let launcher = cx.weak_entity();
        let input = cx.new(|cx| {
            let mut field = TextField::new("launcher-query", "Search", window, cx);
            field.set_placeholder("Type to search", cx);
            // The field shows the selected entry's `query_preview` in place
            // of the query while the open view allows it. The source reads
            // the launcher when the field paints or is edited, never inside
            // an update of the launcher.
            let launcher = launcher.clone();
            field.set_preview_source(move |text, window, cx| {
                launcher
                    .read_with(cx, |launcher, _| {
                        let open = launcher.view.as_ref()?;
                        open.query_preview(text, Some(window))
                    })
                    .ok()
                    .flatten()
            });
            field
        });

        let input_changed = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &TextFieldEvent, window, cx| {
                if *event != TextFieldEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_string();
                if text != this.query {
                    view_trace::record(Step::TextChanged, || Detail {
                        query: Some(text.clone()),
                        ..Detail::default()
                    });
                    this.query_changed(text, window, cx);
                }
            },
        );

        // Focus loss hides the launcher, like `tauri://blur` does.
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            // A window that is fading out has already been hidden.
            if !window.is_window_active() && session::is_visible(cx) {
                cx.defer(session::dismiss_after_focus_loss);
            }
        });

        // Any key other than a bare modifier clears the footer error. The
        // observer runs after dispatch, so the key that starts a failing
        // action clears the old error before the new one arrives. GPUI
        // reports a modifier pressed and released on its own as a key
        // named after the modifier.
        let keystrokes = cx.observe_keystrokes(|this, event, _, cx| {
            let lone_modifier = matches!(
                event.keystroke.key.as_str(),
                "shift" | "control" | "alt" | "platform" | "function"
            );
            if !lone_modifier && this.footer_line.take().is_some() {
                cx.notify();
            }
        });

        // The list's page and the visible rows' icons follow the content.
        // Every change of results, selection, footer or notice ends in a
        // notify, and GPUI hands a notify outside a draw to observers, so
        // this one subscription keeps both in step without a call at each
        // mutation, and render only reads.
        let content_changed = cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
            this.apply_card_height();
            this.request_visible_icons(window, cx);
        });

        let gadgets = cx
            .try_global::<session::LauncherWindow>()
            .and_then(|window| window.gadgets.clone());
        let gadgets_changed = gadgets
            .as_ref()
            .map(|model| cx.observe(model, |this, _, cx| this.refresh_notice(cx)));
        let session_model = cx
            .try_global::<session::LauncherWindow>()
            .map(|window| window.session.clone());
        let session_changed = session_model.as_ref().map(|model| {
            cx.observe(model, |this, _, cx| {
                this.refresh_recovery(cx);
                this.refresh_save_failure(cx);
                this.refresh_notice(cx);
            })
        });
        // The settings model notifies on every change; the refresh
        // notifies the window only when the failure differs.
        let settings_changed = cx
            .try_global::<session::LauncherWindow>()
            .map(|window| window.settings.clone())
            .map(|model| cx.observe(&model, |this, _, cx| this.refresh_save_failure(cx)));
        let jobs = session::session(cx).jobs.clone();
        let content_images = cx.new(|_| crate::views::content_images::ContentImages::new(jobs));
        // A picture that finished decoding draws with the next frame.
        let picture_decoded = cx.observe(&content_images, |_, _, cx| cx.notify());

        // The character on screen counts as shown once the window is gone,
        // whichever way it went: GPUI runs this as the view is released.
        cx.on_release(|this, cx| {
            if let Some(shown) = &this.mascot {
                mascot_lifecycle::remember(shown, cx);
            }
        })
        .detach();
        // A window GPUI closes by itself still ends its view's session; the
        // host refuses the gadget's next view while one is live.
        cx.on_release(|this, cx| {
            if let Some(open) = this.view.take()
                && let Some(launcher_window) = cx.try_global::<session::LauncherWindow>()
            {
                launcher_window.port.close(&open.session);
            }
        })
        .detach();

        window.focus(&input.focus_handle(cx), cx);

        // An element that held focus and leaves the frame, such as a notice
        // button the notice took away, hands focus to the field, so the
        // window's keys keep working.
        let focus_lost = {
            let field = input.focus_handle(cx);
            cx.on_focus_lost(window, move |this: &mut Self, window, cx| {
                // A launcher fading out takes no input; its focus stays
                // gone until the window is removed.
                if motion::fading_out(window, cx) {
                    return;
                }
                // A waiting confirmation keeps focus on its buttons, once a
                // frame drew them.
                let target = this
                    .confirm
                    .as_ref()
                    .and_then(|_| this.confirm_keys.focus_handle())
                    .unwrap_or_else(|| field.clone());
                window.focus(&target, cx);
                // The focus left the stop whose selection counted, so the
                // active stop's counts again.
                this.tell_view_selection(None, Some(&*window), cx);
                // GPUI draws no frame for a focus move made while it reports
                // a loss.
                window.defer(cx, |window, _| window.refresh());
            })
        };
        // The key context says whether focus is in the field or on another
        // control of the card; a move between them draws the launcher
        // again, so the next key finds the context it belongs to.
        let field_focus = input.focus_handle(cx);
        let focus_in = cx.on_focus_in(&field_focus, window, |_, _, cx| cx.notify());
        let focus_out = cx.on_focus_out(&field_focus, window, |_, _, _, cx| cx.notify());
        let mut launcher = Self {
            focus_handle: cx.focus_handle(),
            trap: torchsnap_ui::overlay::focus_trap::FocusTrap::new(cx),
            confirm: None,
            confirmation_drawn: false,
            confirm_keys: confirm::ConfirmKeys::default(),
            input,
            query: String::new(),
            results: ResultSet::default(),
            list: ListState::default(),
            row_steps: torchsnap_ui::scroll::RowSteps::default(),
            inline: None,
            view: None,
            search_activation: escape::Activation::Plain,
            stack: Vec::new(),
            remembered_row: None,
            stop: Stop::Row,
            user_moved: false,
            inline_measure: None,
            inline_report: Default::default(),
            inline_drawn_images: HashMap::new(),
            time_source: Arc::new(SystemClock),
            card_height: None,
            hover: HoverGate::default(),
            searching: false,
            search: None,
            footer_line: None,
            rows_changed_at: None,
            inline_changed_at: None,
            note_timer: None,
            notice: None,
            recovery: None,
            save_failure: None,
            session: session_model,
            gadgets,
            icons: IconCache::new(ICON_CACHE_CAPACITY),
            icon_tasks: HashMap::new(),
            content_images,
            icons_to_ask_again: HashSet::new(),
            rendered_since_show: false,
            mascot: None,
            snow: None,
            mascot_info: cx.new(|_| MascotInfoOverlay::new()),
            card_bounds: Rc::default(),
            _subscriptions: vec![
                input_changed,
                activation,
                keystrokes,
                content_changed,
                focus_lost,
                focus_in,
                focus_out,
                picture_decoded,
            ]
            .into_iter()
            .chain(gadgets_changed)
            .chain(session_changed)
            .chain(settings_changed)
            .collect(),
        };
        launcher.refresh_notice(cx);
        launcher.refresh_recovery(cx);
        launcher.refresh_save_failure(cx);
        launcher
    }

    // ---- show and hide ----

    /// Runs before the window is ordered front: focus the input and make
    /// sure the first frame draws.
    pub fn prepare_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A show is an interaction: what a gadget started before the
        // launcher went away must not act on this one.
        session::interaction(cx).bump();
        self.rendered_since_show = false;
        // GPUI runs next-frame callbacks at the start of the next frame
        // request and draws that frame in the same main-thread turn, and
        // the notify below makes sure it draws. The control channel answers
        // from a later turn, so it sees the flag only once that frame is on
        // screen. Registering the callback also wakes the platform's frame
        // source, so a window that turned dirty while ordered out still
        // draws after the show.
        // The callback may outlive the window, so it holds the view weakly
        // and cannot keep the window's mascot alive.
        let this = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, _| this.rendered_since_show = true),
            );
        });
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Brings the window's mascot in line with the mascot settings: a
    /// setting changed while the window is open. `scale` is the scale of the screen the window is on.
    pub(super) fn apply_mascot_settings(
        &mut self,
        scale: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = mascot_lifecycle::reconcile(self.mascot.as_ref(), scale, cx);
        self.set_mascot(next, window, cx);
    }

    /// Shows `next` instead of the mascot held, and frees the pixels the
    /// replaced image holds on the GPU.
    pub(super) fn set_mascot(
        &mut self,
        next: Option<PreparedMascot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = std::mem::replace(&mut self.mascot, next);
        if let Some(previous) = previous
            && self
                .mascot
                .as_ref()
                .is_none_or(|current| !Arc::ptr_eq(&current.image, &previous.image))
        {
            cx.drop_image(previous.image, Some(window));
            // It lay on the figure that left. The next opening snows again.
            self.snow = None;
        }
        cx.notify();
    }

    /// Shows `line` in the footer until the next key, as an action's
    /// failure is shown.
    fn show_footer_line(&mut self, line: String, cx: &mut Context<Self>) {
        self.footer_line = Some(FooterLine::error(line));
        cx.notify();
    }

    /// What the status node says: "No results" for a search that found
    /// nothing. A view says nothing there.
    fn announcement_text(&self) -> Option<String> {
        match &self.view {
            Some(_) => None,
            None => announce::announcement(
                self.results.entries(),
                self.live_inline().is_some(),
                &self.query,
                self.searching,
            )
            .map(str::to_owned),
        }
    }

    /// The text of the footer's line, if one shows.
    #[cfg(test)]
    fn footer_text(&self) -> Option<String> {
        self.footer_line.as_ref().map(|line| line.text.clone())
    }

    /// The reset on dismiss: query, selection and error. The query is set
    /// through the input, which starts the (empty) search.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A dismiss closes a view and forgets every way back.
        self.close_view(cx);
        self.stack.clear();
        self.search_activation = escape::Activation::Plain;
        self.remembered_row = None;
        self.input
            .update(cx, |input, cx| input.set_text("", window, cx));
        self.start_search(String::new(), cx);
        self.footer_line = None;
        cx.notify();
    }

    /// Sets the query as if typed (control channel `query`).
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_text(text, window, cx));
    }

    /// The control channel's view of the launcher, in the terms of the
    /// 0.16 frontend (`src/launcher/snapshot.ts` at `7181e771`). The inline
    /// view is reported by its gadget, key and title, a gadget's view in the
    /// result list's place by its gadget and name.
    pub fn snapshot(&self, visible: bool, window: &Window, cx: &App) -> LauncherSnapshot {
        let input_focused =
            visible && window.is_window_active() && self.input.focus_handle(cx).is_focused(window);
        self.snapshot_with(visible, input_focused, cx)
    }

    /// The snapshot with the facts only the window knows given.
    pub(super) fn snapshot_with(
        &self,
        visible: bool,
        input_focused: bool,
        cx: &App,
    ) -> LauncherSnapshot {
        let results: Vec<SnapshotEntry> = self
            .results
            .entries()
            .iter()
            .map(|entry| SnapshotEntry {
                source: entry.source.clone(),
                id: entry.id.clone(),
                title: entry.title.clone(),
                subtitle: entry.subtitle.clone(),
                icon: entry.icon.as_ref().map(snapshot_icon),
                actions: entry
                    .actions
                    .iter()
                    .map(|action| slots::slot_name(action.slot).to_owned())
                    .collect(),
            })
            .collect();
        let selected = self.list.selected();
        // A stale view belongs to the previous query and cannot be
        // selected, so the snapshot leaves it out.
        let inline_view = self.live_inline().map(|view| SnapshotView {
            gadget_id: view.owner.clone(),
            view: view.key.clone(),
            title: Some(view.title.clone()),
        });
        LauncherSnapshot {
            query: self.input.read(cx).text().to_string(),
            searching: self.searching,
            selected_index: (self.stop == Stop::Row && selected < results.len())
                .then_some(selected),
            results,
            inline_view,
            inline_view_selected: self.selected_inline().is_some(),
            gadget_view: self.view.as_ref().map(|open| SnapshotView {
                gadget_id: open.session.gadget.clone(),
                view: open.view.clone(),
                title: None,
            }),
            content_visible: visible && self.rendered_since_show,
            input_focused,
        }
    }

    // ---- search ----

    fn start_search(&mut self, query: String, cx: &mut Context<Self>) {
        // A new query is an interaction; so is the reset a hide makes.
        session::interaction(cx).bump();
        // A question about a row of the old query ends unanswered.
        self.confirm = None;
        self.query = query.clone();
        self.list.reset();
        self.footer_line = None;
        self.searching = true;
        self.user_moved = false;
        // The next view answers what the user typed, so it holds nothing
        // back.
        self.inline_changed_at = None;
        // An empty query clears at once. Otherwise the old rows and inline
        // view stay until the new search's first message replaces them, so
        // typing does not flash an empty card.
        if query.is_empty() {
            self.results.clear();
            self.inline = None;
        } else if let Some(shown) = &mut self.inline {
            shown.stale = true;
        }
        self.settle_selection();

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<SearchMessage>();
        let handle = session::session(cx).port.search(
            query,
            Box::new(move |message| {
                // A send error means the search was superseded.
                torchsnap_base::best_effort::discard(
                    sender.unbounded_send(message),
                    "the receiver may be gone",
                );
            }),
        );
        let pump = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            let mut first = true;
            while let Some(message) = receiver.next().await {
                let fresh = std::mem::take(&mut first);
                let applied = this.update(cx, |this, cx| {
                    this.apply_message(message, fresh, cx);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        self.search = Some(ActiveSearch {
            _pump: pump,
            _handle: handle,
        });
        cx.notify();
    }

    /// Applies one message of the current search. `fresh` marks the first
    /// one, which replaces the previous query's rows.
    fn apply_message(&mut self, message: SearchMessage, fresh: bool, cx: &mut Context<Self>) {
        if fresh {
            self.results.clear();
        }
        match message {
            SearchMessage::Results { source, entries } => {
                self.merge_batch(source, entries, cx);
            }
            SearchMessage::Refreshed { source, entries } => {
                let before = self.selected_entry().cloned();
                self.merge_batch(source, entries, cx);
                let after = self.selected_entry();
                if before
                    .as_ref()
                    .is_some_and(|before| after.is_none_or(|after| !same_row(before, after)))
                {
                    self.rows_changed_at = Some(cx.background_executor().now());
                }
            }
            SearchMessage::Inline(view) => {
                // A first message replaced the rows, so nothing was
                // selected that the view could take over.
                let was_on_row = !fresh && self.selected_entry().is_some();
                let refreshed = view.as_ref().is_some_and(|view| view.refreshed);
                let changed_shown = view.as_ref().is_some_and(|view| {
                    self.live_inline()
                        .is_some_and(|shown| !same_view(shown, view))
                });
                self.show_inline(view.map(|view| *view));
                self.settle_selection();
                let took_row = was_on_row && self.stop == Stop::Inline;
                if refreshed && (changed_shown || took_row) {
                    self.inline_changed_at = Some(cx.background_executor().now());
                }
            }
            SearchMessage::Note { gadget, text } => self.show_note(&gadget, &text, cx),
            SearchMessage::Done => {
                self.searching = false;
                // A row a Back remembered that did not come again is gone.
                self.remembered_row = None;
                // The search named no view of its own.
                if self.inline.as_ref().is_some_and(|shown| shown.stale) {
                    self.inline = None;
                }
            }
        }
        self.settle_selection();
        self.select_remembered_row();
        // A row's question ends unanswered once no row reads and runs as
        // the one it asks about.
        if let Some(confirm::Confirmation {
            target: confirm::ConfirmTarget::Row(asked),
            ..
        }) = &self.confirm
            && !self
                .results
                .entries()
                .iter()
                .any(|entry| same_row(entry, asked))
        {
            self.confirm = None;
        }
    }

    /// Shows the host's note about `gadget` in the footer for
    /// [`NOTE_DURATION`], or until the next key.
    fn show_note(&mut self, gadget: &GadgetId, text: &str, cx: &mut Context<Self>) {
        let name = gadget_effects::gadget_name(gadget, cx);
        let line = FooterLine::error(format!("{name}: {text}"));
        self.footer_line = Some(line.clone());
        self.note_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_DURATION).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                // A line that came after the note is not the note's to
                // take away.
                if this.footer_line.as_ref() == Some(&line) {
                    this.footer_line = None;
                    cx.notify();
                }
            }));
        }));
    }

    /// Shows `view` above the rows instead of the view shown so far.
    fn show_inline(&mut self, view: Option<InlineView>) {
        // A measurement belongs to the view of one gadget and key; another
        // view is assumed at the tallest until it is laid out.
        let measured_this = |measure: &InlineMeasure| {
            view.as_ref()
                .is_some_and(|view| view.owner == measure.owner && view.key == measure.key)
        };
        if !self.inline_measure.as_ref().is_some_and(measured_this) {
            self.inline_measure = None;
        }
        self.inline = view.map(|view| ShownInline {
            tree: Arc::new(inline_view::tree(&view)),
            icons: crate::views::owner::tree_icons(&view.content).into(),
            view: Arc::new(view),
            stale: false,
        });
        self.hover.rows_changed();
    }

    /// Puts the selection where it belongs after the rows or the inline
    /// view changed: on the best answer while the user has not moved it,
    /// and off an inline view that went away.
    fn settle_selection(&mut self) {
        let live = self.live_inline().is_some();
        if !self.user_moved {
            self.stop = if live { Stop::Inline } else { Stop::Row };
        } else if self.stop == Stop::Inline && !live {
            self.stop = Stop::Row;
            self.list.select_first();
        }
    }

    /// Puts the rows of `source` into the list and keeps the selection on
    /// the row it was on.
    fn merge_batch(&mut self, source: String, mut entries: Vec<SourcedEntry>, cx: &App) {
        // Read from the settings model, so a switch flipped a moment
        // ago counts before it is saved.
        if !session::session(cx)
            .settings
            .read(cx)
            .get::<keys::DevConsoleEnabled>()
        {
            entries.retain(|entry| !is_developer_tools(entry));
        }
        let previous = self.selected_entry().cloned();
        self.results.apply_batch(source, entries);
        self.hover.rows_changed();
        self.list
            .keep_entry_after_merge(previous.as_ref(), self.results.entries());
    }

    fn selected_entry(&self) -> Option<&SourcedEntry> {
        match self.stop {
            Stop::Row => self.results.entries().get(self.list.selected()),
            Stop::Inline => None,
        }
    }

    /// The inline view of this search, which the user can select and run.
    fn live_inline(&self) -> Option<&InlineView> {
        self.inline
            .as_ref()
            .filter(|shown| !shown.stale)
            .map(|shown| shown.view.as_ref())
    }

    fn selected_inline(&self) -> Option<&InlineView> {
        match self.stop {
            Stop::Inline => self.live_inline(),
            Stop::Row => None,
        }
    }

    /// What the selection is on, as far as its actions go.
    fn selected_runnable(&self) -> Option<Runnable> {
        match self.selected_inline() {
            Some(view) => Some(Runnable::inline(view)),
            None => self.selected_entry().map(Runnable::row),
        }
    }

    // ---- running actions ----

    fn run_slot(&mut self, slot: Slot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.selected_runnable() else {
            return;
        };
        self.run(target, slot, window, cx);
    }

    /// Whether `target` changed under the selection less than
    /// [`CHANGE_DELAY`] ago: a row by a refresh, the inline view by a
    /// refresh or by taking the selection late.
    fn changed_just_now(&self, target: &Runnable, cx: &App) -> bool {
        let changed_at = match target.address {
            Address::Row { .. } => self.rows_changed_at,
            Address::Inline { .. } => self.inline_changed_at,
        };
        changed_at.is_some_and(|changed| {
            cx.background_executor()
                .now()
                .saturating_duration_since(changed)
                < CHANGE_DELAY
        })
    }

    /// Runs `slot` of `target`, unless it changed just now or a
    /// confirmation waits. A destructive action of a row asks first while
    /// the user has that on.
    fn run(&mut self, target: Runnable, slot: Slot, window: &mut Window, cx: &mut Context<Self>) {
        // While a confirmation waits its buttons answer; no key or click
        // below it runs anything.
        if self.confirm.is_some() {
            return;
        }
        // A row runs only as it reads now. A click runs what the frame
        // under the pointer drew, so a row that went or changed since then
        // runs nothing.
        let row = match &target.address {
            Address::Row { entry: address } => {
                let current = self
                    .results
                    .entries()
                    .iter()
                    .find(|entry| entry.source == address.gadget && entry.id == address.item);
                match (current, &target.shown) {
                    (Some(current), Some(shown)) if same_row(shown, current) => {
                        Some(current.clone())
                    }
                    _ => return,
                }
            }
            Address::Inline { .. } => None,
        };
        let Some(action) = target
            .actions
            .iter()
            .find(|action| action.slot == slot)
            .cloned()
        else {
            return;
        };
        if self.changed_just_now(&target, cx) {
            // The footer clears itself on a key press, after the action of
            // the key ran, so the line is set once that is over.
            cx.spawn(async move |this, cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                    this.footer_line = Some(FooterLine::warning(CHANGED_NOTICE));
                    cx.notify();
                }));
            })
            .detach();
            return;
        }
        // Read from the settings model, so a switch flipped a moment ago
        // counts before it is saved.
        let asks = action.destructive
            && session::session(cx)
                .settings
                .read(cx)
                .get::<keys::ConfirmDestructive>();
        if asks && let Some(row) = row {
            self.ask(
                confirm::Confirmation {
                    slot,
                    label: slots::action_label(&action, &target.title),
                    title: target.title,
                    target: confirm::ConfirmTarget::Row(row),
                },
                cx,
            );
            return;
        }
        self.execute(target, slot, window, cx);
    }

    /// Runs `slot` of `target` on core's blocking pool. A failure shows in
    /// the footer.
    ///
    /// The task is not owned by the launcher: an action that moved focus
    /// away has already hidden the launcher when its result arrives, and
    /// the result still has to apply. Only what acts on a launcher
    /// (`Dismiss`) checks that the window it started in is still the open
    /// one; the footer line goes through the view, which is gone by
    /// then.
    fn execute(
        &mut self,
        target: Runnable,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.footer_line = None;
        let jobs = session::session(cx).jobs.clone();
        let origin = window.window_handle();
        // The action is an interaction of its own. Its number is taken
        // here, on the key press, and not when the job runs.
        let stamp = session::interaction(cx).bump();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(job) = cx.update(|_, cx| match &target.address {
                Address::Row { entry } => jobs.execute(entry, slot, stamp, cx),
                Address::Inline { owner, key, serial } => {
                    jobs.execute_inline(owner, key, *serial, slot, stamp, cx)
                }
            }) else {
                // The window closed before the job started.
                return;
            };
            let footer_line = match job.await {
                Ok(PostAction::Dismiss) => {
                    return torchsnap_ui::released::ignore_released(
                        cx.update(|_, cx| session::dismiss_if_current(origin, cx)),
                    );
                }
                Ok(PostAction::KeepOpen) => return,
                Ok(PostAction::Quit) => {
                    return torchsnap_ui::released::ignore_released(cx.update(|_, cx| cx.quit()));
                }
                Ok(PostAction::OpenView(ask)) => {
                    // A view an action asks for is its own gadget's.
                    let gadget = match &target.address {
                        Address::Row { entry } => entry.gadget.clone(),
                        Address::Inline { owner, .. } => owner.clone(),
                    };
                    let request = view_stack::RequestedView {
                        gadget,
                        view: ask.view,
                        argument: ask.argument,
                        query: ask.query,
                    };
                    return torchsnap_ui::released::ignore_released(this.update_in(
                        cx,
                        |this, window, cx| {
                            // The view would take the place of what the
                            // user turned to since: a hide, a new show or
                            // more input, each an interaction of its own,
                            // leaves the request unanswered.
                            if session::interaction(cx).current() != stamp.value {
                                log::debug!("dropped a late open-view of {}", request.view);
                                return;
                            }
                            this.open_requested_view(
                                request,
                                view_stack::OpenOrigin::Results,
                                stamp,
                                window,
                                cx,
                            );
                        },
                    ));
                }
                Err(message) => format!("{} failed: {message}", target.title),
            };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.footer_line = Some(FooterLine::error(footer_line));
                cx.notify();
            }));
        })
        .detach();
    }

    // ---- mouse ----

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self
            .row_steps
            .take(event.delta, results::ROW_HEIGHT, event.touch_phase);
        if self.scroll_rows(rows as isize) {
            cx.notify();
        }
    }

    /// Moves the window of rows by `rows`, for the wheel and the
    /// scrollbar. With a row selected the selection moves with the window;
    /// with the inline view selected the window moves under it and the
    /// selection stays. Returns whether the window moved.
    fn scroll_rows(&mut self, rows: isize) -> bool {
        match self.stop {
            Stop::Inline => self.list.scroll(rows, self.results.len()),
            Stop::Row => self.list.wheel(rows, self.results.len()),
        }
    }

    // ---- gadget notice ----

    /// The gadgets that failed to start, those that crashed and those the
    /// loader skipped. A skipped gadget has no id, so its key is its path.
    fn gadget_problems(&self, cx: &Context<Self>) -> Vec<GadgetProblem> {
        let Some(model) = &self.gadgets else {
            return Vec::new();
        };
        let model = model.read(cx);
        let failed_to_start = model
            .failed_gadgets()
            .into_iter()
            .map(|(id, name)| GadgetProblem {
                key: id.to_string(),
                line: format!("{name} failed to start"),
                kind: ProblemKind::Start,
            });
        let crashed = model
            .crashed_gadgets()
            .into_iter()
            .map(|(id, name)| GadgetProblem {
                key: format!("crash:{id}"),
                line: crash_notice_text(&name),
                kind: ProblemKind::Crash,
            });
        let not_loaded = model.load_failures().iter().map(|failure| GadgetProblem {
            key: match &failure.path {
                Some(path) => format!("load:{}", path.display()),
                None => format!("load:{}", failure.name),
            },
            line: load_failure_text(failure),
            kind: ProblemKind::Load,
        });
        failed_to_start.chain(crashed).chain(not_loaded).collect()
    }

    /// Reads the problem gadgets again and shows the notice while one of
    /// them has not been dismissed. The window is only notified when the
    /// notice changed, as the gadgets model notifies on every switch.
    fn refresh_notice(&mut self, cx: &mut Context<Self>) {
        if self.gadgets.is_none() {
            return;
        }
        let problems = self.gadget_problems(cx);
        // A gadget that starts again leaves the dismissed set, so a later
        // failure of it shows anew.
        let dismissed: Vec<String> = self.session.as_ref().map_or_else(Vec::new, |session| {
            session.read(cx).dismissed_gadgets().to_vec()
        });
        let still_failing: Vec<String> = dismissed
            .iter()
            .filter(|key| problems.iter().any(|problem| &problem.key == *key))
            .cloned()
            .collect();
        if still_failing != dismissed
            && let Some(session) = &self.session
        {
            session.update(cx, |session, cx| {
                session.set_dismissed_gadgets(still_failing.clone(), cx);
            });
        }
        let undismissed: Vec<&GadgetProblem> = problems
            .iter()
            .filter(|problem| !still_failing.contains(&problem.key))
            .collect();
        let notice = match undismissed.as_slice() {
            [] => None,
            [problem] => Some(problem.line.clone()),
            many if many.iter().all(|problem| problem.kind == ProblemKind::Load) => {
                Some(format!("{} gadgets could not be loaded", many.len()))
            }
            many if many
                .iter()
                .all(|problem| problem.kind == ProblemKind::Start) =>
            {
                Some(format!("{} gadgets failed to start", many.len()))
            }
            many if many
                .iter()
                .all(|problem| problem.kind == ProblemKind::Crash) =>
            {
                Some(crash_notice_plural_text(many.len()))
            }
            many if many
                .iter()
                .all(|problem| problem.kind != ProblemKind::Crash) =>
            {
                Some(format!("{} gadgets failed to start or load", many.len()))
            }
            many => Some(format!("{} gadgets have a problem", many.len())),
        };
        if notice != self.notice {
            self.notice = notice;
            cx.notify();
        }
    }

    /// Reads the session's recovery again; the window is only notified
    /// when it changed.
    fn refresh_recovery(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.session else {
            return;
        };
        let recovery = session.read(cx).settings_recovery().map(Path::to_owned);
        if recovery != self.recovery {
            self.recovery = recovery;
            cx.notify();
        }
    }

    /// Reads the settings model's failure again; the notice is hidden
    /// while the user has dismissed it. The window is only notified when
    /// what it shows changed.
    fn refresh_save_failure(&mut self, cx: &mut Context<Self>) {
        let Some(window) = cx.try_global::<session::LauncherWindow>() else {
            return;
        };
        let save = window.settings.read(cx).save_state();
        let dismissed = self
            .session
            .as_ref()
            .is_some_and(|session| session.read(cx).save_failure_dismissed());
        let shown = (save.failure.is_some() && !dismissed).then_some(save);
        if shown != self.save_failure {
            self.save_failure = shown;
            cx.notify();
        }
    }

    fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        let keys = self
            .gadget_problems(cx)
            .into_iter()
            .map(|problem| problem.key)
            .collect();
        if let Some(session) = &self.session {
            session.update(cx, |session, cx| session.set_dismissed_gadgets(keys, cx));
        }
        self.refresh_notice(cx);
    }

    // ---- layout ----

    /// The footer of the selected entry, with the slot keys of `os`.
    fn footer_state(&self, os: OperatingSystem) -> FooterState {
        if self.confirm.is_some() {
            return confirmation_footer();
        }
        self.selected_runnable()
            .map(|target| FooterState::for_entry(&target.actions, &target.title, os))
            .unwrap_or_default()
    }

    /// The height the inline frame takes from the rows: as laid out, or
    /// the tallest a frame can be while its view has not been laid out
    /// yet, so a new view never pushes the card out of the window.
    fn inline_height(&self) -> f32 {
        let Some(shown) = &self.inline else {
            return 0.0;
        };
        match &self.inline_measure {
            Some(measure) if measure.owner == shown.view.owner && measure.key == shown.view.key => {
                measure.height
            }
            _ => MAX_CARD_HEIGHT,
        }
    }

    /// Takes the frame's height as GPUI laid it out. A height that
    /// differs from the one known redraws once, so the next frame's page
    /// fits it; the same height does nothing.
    fn measured_inline(&mut self, height: f32, cx: &mut Context<Self>) {
        let Some(shown) = &self.inline else {
            return;
        };
        let measure = InlineMeasure {
            owner: shown.view.owner.clone(),
            key: shown.view.key.clone(),
            height,
        };
        if self.inline_measure.as_ref() != Some(&measure) {
            self.inline_measure = Some(measure);
            // The measurement arrives while the frame is drawn, where a
            // notify does not reach the content observer, so the page
            // follows it here.
            self.apply_card_height();
            cx.notify();
        }
    }

    fn notice_height(&self) -> f32 {
        if self.notice.is_some() || self.recovery.is_some() || self.save_failure.is_some() {
            LauncherNotice::height()
        } else {
            0.0
        }
    }

    /// The card with every row of a page, the footer and the notice as it
    /// is now: the tallest card the list can show.
    fn full_page_card_height(&self) -> f32 {
        let notice = self.notice_height();
        full_page_card(notice, self.page_rows(notice, 0.0))
    }

    /// How many rows a page has next to a notice of `notice` points and
    /// an inline frame of `inline` points: as many as the card's height
    /// holds, up to [`PAGE_SIZE`], and at least one. The height of the
    /// footer is always reserved, so a row count does not change when the
    /// footer comes or goes. Before placement the card is the window's
    /// first size, a full page.
    fn page_rows(&self, notice: f32, inline: f32) -> usize {
        let card_height = self
            .card_height
            .unwrap_or_else(|| f64::from(full_page_card(notice, PAGE_SIZE)));
        let fixed = SearchRow::HEIGHT + notice + 1.0 + inline + LauncherFooter::HEIGHT;
        results::rows_in((card_height - f64::from(fixed)) as f32).clamp(1, PAGE_SIZE)
    }

    /// Fits the list to a work area of `work_height` and fixes the card
    /// height for as long as the window shows. The window is sized for the
    /// tallest card that fits, so typing changes the card inside it and
    /// never the window: AppKit keeps a resized window's bottom edge, and
    /// each resize would move the mascot and the search row.
    pub(super) fn fit_to_work_height(&mut self, work_height: f64) {
        self.card_height = Some(placement::max_card_height(
            work_height,
            f64::from(CARD_TOP_OFFSET),
        ));
        // The card shrinks to the full page's card, the window's size. A
        // notice that comes later takes its height from the rows, and one
        // that goes leaves the rows as they are. All heights are whole
        // points, so the page's rows fit this height exactly.
        self.card_height = Some(f64::from(self.full_page_card_height()));
        self.apply_card_height();
    }

    /// Fits the page to the height the card has left for rows. The inline
    /// frame takes its height from the rows, so the window, sized for a full
    /// page without one, never changes for it.
    fn apply_card_height(&mut self) {
        let rows = self.page_rows(self.notice_height(), self.inline_height());
        self.list.set_page_size(rows, self.results.len());
    }

    /// The card height the window holds: the height fixed by the last
    /// placement, or before the first one the card of a full page.
    fn frame_card_height(&self) -> f32 {
        match self.card_height {
            Some(card_height) => card_height as f32,
            None => self.full_page_card_height(),
        }
    }

    /// The window holds the mascot headroom, room for the tallest card and
    /// the shadow pad. Its transparent part below a shorter card belongs
    /// to the window like the shadow pad: a click there dismisses.
    pub fn window_height(&self) -> f32 {
        CARD_TOP_OFFSET + self.frame_card_height() + SHADOW_PADDING
    }

    /// Whether focus is on a control of the card other than the field: a
    /// notice's or a confirmation's button, or something in a view's
    /// content. The arrows and Return then belong to that control.
    pub(super) fn content_focused(&self, window: &Window, cx: &App) -> bool {
        self.trap.handle().contains_focused(window, cx)
            && !self.input.focus_handle(cx).is_focused(window)
    }

    /// What the search row's Escape hint says: what Escape does now.
    pub(super) fn search_row_escape(&self, window: &Window, cx: &App) -> String {
        self.escape_hint(self.content_focused(window, cx), Some(window), cx)
    }

    /// The launcher's key context in `window`. In a view it goes by the
    /// selection that counts: the focused stop's, else the active stop's.
    fn key_context(&self, window: &Window) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(LAUNCHER_CONTEXT);
        // A waiting confirmation enables no slot key; its buttons take the
        // keys.
        if self.confirm.is_some() {
            return context;
        }
        if let Some(open) = &self.view {
            // A view's stop enables the keys of the slots it fills.
            if open.detail_overflows() {
                context.add(DETAIL_OVERFLOW);
            }
            if open.keyboard.takes(Some(window)).left_right {
                context.add(LEFT_RIGHT_TAKEN);
            }
            for action in open.selected_actions(Some(window)).0 {
                context.add(slots::slot_context_key(action.slot));
            }
            return context;
        }
        if let Some(target) = self.selected_runnable() {
            for action in &target.actions {
                context.add(slots::slot_context_key(action.slot));
            }
        }
        context
    }
}

// =========================================================
// Rendering
// =========================================================

/// The size icons are decoded at: the side the renderer draws a list
/// entry's icon at, in device pixels.
fn icon_pixel_size(window: &Window) -> u32 {
    let side =
        torchsnap_ui::primitive::style::icon_side(torchsnap_ui_kit::components::ENTRY_ICON_SIZE);
    (side * window.scale_factor()).round() as u32
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_pixels = icon_pixel_size(window);

        let mascot = self.mascot.clone();
        let mascot_placement = mascot
            .as_ref()
            .map(|prepared| mascot::place(prepared.mode, prepared.info.as_ref(), CARD_WIDTH));

        // Painting first: a newly painted tree can end a waiting question,
        // and nothing below may draw one that ended.
        self.paint_view(window, cx);
        let confirmation = self
            .confirm
            .is_some()
            .then(|| self.confirmation_dialog(window, cx));
        // Focus goes back to the field, also when the confirmation opened
        // from a control of the content: the field's keys answer next.
        let drawn = std::mem::replace(&mut self.confirmation_drawn, confirmation.is_some());
        if drawn && confirmation.is_none() {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        let search_row = search_row(
            self.input.clone(),
            mascot_placement.and_then(|p| p.anchor_from_right),
            &self.search_row_escape(window, cx),
        );
        let content = if self.view.is_some() {
            Some(self.view_panel(window, cx).into_any_element())
        } else {
            (!self.results.is_empty() || self.inline.is_some()).then(|| {
                self.results_panel(icon_pixels, window, cx)
                    .into_any_element()
            })
        };

        let card = Card::new("card")
            .debug_selector(|| "launcher-card".into())
            .w(px(CARD_WIDTH))
            // A view is as tall as its content, so the card is at most the
            // window's card. A view that takes the whole area has the
            // window's card as its height, which gives the area a height of
            // its own.
            .when(self.view.is_some(), |card| {
                if self.view_takes_the_whole_area() {
                    card.h(px(self.frame_card_height()))
                } else {
                    card.max_h(px(self.frame_card_height()))
                }
            })
            // Clicks inside the card never reach the dismiss handler.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.card_bounds_recorder(cx))
            .child(search_row)
            // Focus on a notice's button takes the arrows and Return from
            // the launcher's bindings, through the dispatch path.
            .children(self.notice_bar(cx))
            .children(content)
            // Last, so it paints over the rest of the card.
            .child(self.mascot_info.clone());

        let announcement = self.announcement_text();
        let active_option = match self.view.as_mut() {
            Some(open) => open.active_option(Some(window)),
            None => announce::active_option(
                self.results.entries(),
                self.live_inline(),
                self.stop == Stop::Inline,
                self.list.selected(),
            ),
        };
        self.input
            .update(cx, |input, cx| input.set_active_option(active_option, cx));

        let mascot_element = mascot.zip(mascot_placement).map(|(prepared, placement)| {
            let overlay = self.mascot_info.clone();
            let alt = prepared.info.map(|info| info.alt).unwrap_or_default();
            let name = alt.clone();
            LauncherMascot::new(prepared.image, placement, name, move |_, cx| {
                if !alt.is_empty() {
                    overlay.update(cx, |overlay, cx| overlay.show(alt.clone(), cx));
                }
            })
        });

        let root = theme::window_root(cx)
            .id("launcher-window")
            .key_context(self.key_context(window))
            .track_focus(&self.focus_handle)
            .map(|root| Self::on_actions(root, cx))
            // A click on the transparent area around the card dismisses.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.defer(session::dismiss));
        LauncherRoot {
            root,
            behind_overlay: self.overlay_open(),
            trap: self.trap.clone(),
            card,
            confirmation,
            announcement: announcement
                .as_deref()
                .map(|text| announce::status_node(text).into_any_element()),
            mascot: mascot_element,
            snow: self
                .snow
                .as_ref()
                .map(|snow| snow.layers(cx))
                .unwrap_or_default(),
        }
    }
}

impl Launcher {
    /// An empty layer over the card that keeps the card's bounds in
    /// [`Launcher::card_bounds`] each frame. A view's overlay drawn before
    /// the card moved or changed its size would darken the old place, so
    /// a frame that finds the card elsewhere while a view shows draws the
    /// launcher again.
    fn card_bounds_recorder(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let recorded = Rc::clone(&self.card_bounds);
        let view_shows = self.view.is_some();
        let launcher = cx.weak_entity();
        canvas(
            move |bounds, _, cx| {
                let moved = recorded.replace(Some(bounds)) != Some(bounds);
                // GPUI drops a notify made during a draw; the deferred one
                // redraws once it is over.
                if moved && view_shows {
                    cx.defer(move |cx| {
                        torchsnap_ui::released::ignore_released(
                            launcher.update(cx, |_, cx| cx.notify()),
                        );
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
    }
}

/// The footer under a waiting confirmation: no slot key runs there, and
/// Escape cancels.
fn confirmation_footer() -> FooterState {
    FooterState {
        primary: None,
        hints: vec![slots::Hint {
            combo: torchsnap_ui::keys::Combo::key(torchsnap_ui::keys::PhysicalKey::Escape),
            also: None,
            label: escape::hint(escape::EscapeOutcome::CloseOverlay).to_owned(),
            action: Some(HintAction::new(actions::Cancel)),
        }],
    }
}

/// The longest host the footer names in full.
const MAX_FOOTER_HOST_CHARS: usize = 40;

/// `host`, cut from the front to fit the footer, so its end, the part a
/// reader checks, stays: "…docs.example.com".
fn elided_host(host: &str) -> String {
    let count = host.chars().count();
    if count <= MAX_FOOTER_HOST_CHARS {
        return host.to_owned();
    }
    let tail: String = host
        .chars()
        .skip(count - (MAX_FOOTER_HOST_CHARS - 1))
        .collect();
    format!("…{tail}")
}

impl Launcher {
    /// Marks the visible rows' asset icons as used, which keeps them in the
    /// cache, and starts a decode for each one not asked for yet, at the
    /// window's pixel size. Starts tasks only and never notifies.
    fn request_visible_icons(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pixel_size = icon_pixel_size(window);
        let visible = self.list.visible(self.results.len());
        // Each icon comes with the gadget whose row or inline view shows
        // it, whose share of the image pool its decode takes.
        let rows = self.results.entries()[visible]
            .iter()
            .filter_map(|entry| Some((entry.icon.clone()?, pixel_size, entry.source.clone())));
        // The picture icons of the search's inline view and of the open
        // view's tree, at the sizes they are drawn.
        let scale = window.scale_factor();
        let tree_assets = |icons: &[(torchsnap_ui_kit::Icon, f32)],
                           entries: &HashMap<torchsnap_ui_kit::Icon, Icon>,
                           owner: &GadgetId| {
            icons
                .iter()
                .filter_map(|(icon, side)| {
                    let entry = entries.get(icon)?.clone();
                    Some((entry, (side * scale).round() as u32, owner.clone()))
                })
                .collect::<Vec<_>>()
        };
        let inline = self
            .inline
            .iter()
            .flat_map(|shown| tree_assets(&shown.icons, &shown.view.icons, &shown.view.owner));
        let view = self.view.iter().flat_map(|open| {
            open.shown_tree()
                .map(|tree| tree_assets(&open.tree_icons, &tree.icons, &open.session.gadget))
                .unwrap_or_default()
        });
        let inline = inline.chain(view);
        let assets: Vec<(Icon, u32, GadgetId)> = inline
            .chain(rows)
            .filter(|(icon, _, _)| {
                matches!(icon, Icon::AssetIcon(_) | Icon::DataUrl(_))
                    && template_icon_file(icon).is_none()
            })
            .collect();
        let mut in_view = HashSet::new();
        for (asset, pixel_size, owner) in assets {
            let key = IconKey::new(asset, pixel_size);
            in_view.insert(key.clone());
            if self.icons.get(&key).is_none() {
                self.load_icon(key, owner, window, cx);
            } else if self.icons_to_ask_again.contains(&key) && !self.icon_tasks.contains_key(&key)
            {
                self.start_icon_task(key, owner, window, cx);
            }
        }
        // A load for a row that scrolled away is dropped: it is not worth
        // a place in the image pool's queue. The row asks again when it
        // comes back.
        let gone: Vec<IconKey> = self
            .icon_tasks
            .keys()
            .filter(|key| !in_view.contains(*key))
            .cloned()
            .collect();
        for key in gone {
            self.icon_tasks.remove(&key);
            self.icons_to_ask_again.insert(key);
        }
        // A key the cache evicted is asked for from scratch when its row
        // returns, so it needs no entry here. A key that left the view
        // keeps its entry: the cache holds it as loading, and only the
        // entry gets it loaded again.
        self.icons_to_ask_again
            .retain(|key| self.icons.peek(key).is_some());
    }

    /// Loads the icon of `key` on the image pool. The job starts when
    /// the task first runs, so a launcher that closes before that never
    /// starts it, and the launcher owns the task. The icon cache drops
    /// evicted textures from the atlas, which needs the window.
    fn load_icon(
        &mut self,
        key: IconKey,
        owner: GadgetId,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.icons.mark_loading(key.clone());
        self.start_icon_task(key, owner, window, cx);
    }

    /// Starts the task that loads the icon of `key`, which is marked
    /// loading in `icons`.
    fn start_icon_task(
        &mut self,
        key: IconKey,
        owner: GadgetId,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let jobs = session::session(cx).jobs.clone();
        let task = cx.spawn_in(window, {
            let key = key.clone();
            async move |this, cx| {
                let Ok(job) =
                    cx.update(|_, cx| jobs.icon(&owner, key.source.clone(), key.pixel_size, cx))
                else {
                    return;
                };
                let load = job.await;
                torchsnap_ui::released::ignore_released(this.update_in(
                    cx,
                    |launcher, window, cx| {
                        launcher.icon_tasks.remove(&key);
                        let image = match load {
                            IconLoad::Ready(image) => Some(image),
                            IconLoad::Failed => None,
                            IconLoad::Unavailable => {
                                // Not failed: the key stays loading and is
                                // asked for again. The first time repaints
                                // the row with the fallback icon; a later
                                // refusal changes nothing, and notifying
                                // would only ask again at once.
                                if launcher.icons_to_ask_again.insert(key) {
                                    cx.notify();
                                }
                                return;
                            }
                        };
                        launcher.icons_to_ask_again.remove(&key);
                        launcher.icons.finish(key, image, window, cx);
                        cx.notify();
                    },
                ));
            }
        });
        self.icon_tasks.insert(key, task);
    }
}

// =========================================================
// Registration
// =========================================================

/// Shows `path` in Finder. The platform call waits for Launch Services, so
/// it runs on core's blocking pool, where a panic in it is a logged
/// failure and not an abort.
fn reveal_in_finder(path: &Path, cx: &App) {
    let Some(state) = cx.try_global::<AppState>() else {
        return;
    };
    OpenerJobs::new(state.platform.opener.clone(), cx)
        .reveal_path(path, cx)
        .detach();
}

/// Sets up the launcher over `port`: its session, the mascot lifecycle,
/// its opener and the controls the control channel and the host use, and
/// its key bindings.
///
/// Environment, for screenshots and benchmarks without a key press:
/// `TORCHSNAP_GPUI_SHOW=1` shows the launcher 300 ms after start,
/// `TORCHSNAP_GPUI_QUERY=<text>` types `<text>` into it.
pub fn init(
    port: Arc<dyn LauncherPort>,
    launcher_session: Entity<LauncherSession>,
    settings: Entity<SettingsModel>,
    gadgets: Entity<GadgetsModel>,
    cx: &mut App,
) {
    cx.set_global(
        session::LauncherWindow::new(
            port,
            Arc::new(HeroIconAssets::new()),
            launcher_session,
            settings.clone(),
        )
        .with_gadgets(gadgets),
    );
    let mascots = mascot::open_store(cx.global::<AppState>().platform.resources.as_ref());
    let time_zones = Arc::new(
        mascots
            .as_deref()
            .map(TimezoneCoordinates::of)
            .unwrap_or_default(),
    );
    snow::init(
        settings,
        time_zones.clone(),
        || chrono::Local::now().fixed_offset(),
        cx,
    );
    mascot_lifecycle::init(mascots, time_zones, cx);
    registry::register::<Launcher>(cx);
    registry::register_launcher_control(
        LauncherControl {
            show: session::show,
            hide: session::hide,
            toggle: session::toggle,
            dismiss: session::dismiss,
            set_query: session::set_query,
            status: session::status,
            snapshot: session::snapshot,
        },
        cx,
    );
    if std::env::var_os("TORCHSNAP_GPUI_SHOW").is_some() {
        show_on_start(cx);
    }
}

fn show_on_start(cx: &mut App) {
    // A developer hook: a variable that is unset or not UTF-8 means no query.
    let query = std::env::var("TORCHSNAP_GPUI_QUERY").ok();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(300))
            .await;
        cx.update(|cx| {
            session::show(cx);
            // A launcher that is still being created gets the query from
            // the session when it is built.
            if let Some(query) = query {
                session::set_query(query, cx);
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests;
