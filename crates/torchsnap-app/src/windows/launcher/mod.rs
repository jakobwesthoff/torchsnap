// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher view: search row, result list, footer and mascot on one
//! card, the card at the top of a transparent window with room for the
//! tallest card, its shadow and the mascot. The window keeps its frame
//! while it shows; only the card inside changes.
//!
//! Behaviour follows the React launcher (`src/launcher/Launcher.tsx` and
//! its hooks, at `548d921b`); the measurements follow its Tailwind classes, noted next to
//! each block here and in the components (`crate::shared::launcher_parts`) the view
//! is built from. The view's `render` only reads: the list's page and
//! icon decodes follow the content from an observer, and the frame signal
//! for the control channel comes from a next-frame callback.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyContext, MouseButton, MouseMoveEvent,
    ScrollEvent, Subscription, Task, Window, div, prelude::*, px,
};

use torchsnap_core::control::snapshot::{LauncherSnapshot, SnapshotEntry, SnapshotView};

use torchsnap_core::settings::keys;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::layout::{Card, SearchRow};
use torchsnap_ui::list::{ListIcon, ListRow};
use torchsnap_ui::motion;
use torchsnap_ui::overlay::modal::BehindModal;
use torchsnap_ui::prelude::*;

use crate::app_state::AppState;
use crate::models::gadgets::{
    GadgetsModel, crash_notice_plural_text, crash_notice_text, load_failure_text,
};
use crate::models::launcher_jobs::IconLoad;
use crate::models::launcher_session::LauncherSession;
use crate::models::opener_jobs::OpenerJobs;
use crate::models::settings::{RETRYING_SAVE, SaveState, SettingsModel};
use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, InlineView, LauncherPort, PostAction, SearchHandle,
    SearchMessage, SourcedEntry,
};
use crate::shared::gadget_view::{self, ViewSurface};
use crate::shared::launcher_parts::icons::{IconCache, IconKey, IconState};
use crate::shared::launcher_parts::mascot;
use crate::shared::launcher_parts::mascot_info_overlay::MascotInfoOverlay;
use crate::shared::launcher_parts::slots::{self, FooterState};
use crate::shared::launcher_parts::{LauncherFooter, LauncherMascot, LauncherNotice, search_row};
use crate::shell::registry::{self, LauncherControl};
use crate::shell::spec::OpenRequest;
use crate::shell::spec::WindowId;
use inline_view::{InlineFrame, InlineIcon};
use mascot_lifecycle::PreparedMascot;
use results::{HoverGate, Hovered, ListState, PAGE_SIZE, ResultSet};
use torchsnap_gadget_ui::ui::layout::INLINE_MAX_HEIGHT;
use torchsnap_ui::controls::progress_bar::ProgressBar;
use torchsnap_ui::controls::time_label::{SystemClock, TimeSource};
use torchsnap_ui::text::text_field::{TextField, TextFieldEvent};
use torchsnap_ui::theme::{self, Palette};
use view_stops::ResultStops;

mod actions;
mod announce;
mod confirm;
mod content_images;
mod escape;
mod gadget_effects;
#[cfg(test)]
mod inline_tests;
mod inline_view;
#[cfg(test)]
mod jobs_tests;
mod mascot_data;
mod mascot_lifecycle;
pub mod placement;
pub mod results;
#[cfg(test)]
mod row_confirm_tests;
#[cfg(all(test, feature = "visual-tests"))]
mod screenshots;
pub mod session;
mod view;
mod view_stack;
mod view_stops;
mod window;

pub(crate) use actions::DETAIL_OVERFLOW;
pub use actions::bindings;
use actions::{CONTENT_FOCUS, GRID_COLUMNS, LAUNCHER_CONTEXT};
pub use gadget_effects::apply as apply_gadget_effects;
pub use view_stack::show_with_view;

// =========================================================
// Geometry (analysis section 4.3, `src/launcher/layout.ts` at `548d921b`)
// =========================================================

/// `w-[680px]`.
pub const CARD_WIDTH: f32 = 680.0;
/// Room beside and below the card for its shadow.
const SHADOW_PADDING: f32 = 64.0;
pub const WINDOW_WIDTH: f32 = CARD_WIDTH + 2.0 * SHADOW_PADDING;
/// Headroom above the card for the 192 px mascot whose feet reach 10.1 px
/// into the card.
pub const CARD_TOP_OFFSET: f32 = 192.0 - 10.1;

/// A card with `rows` result rows, room for the tallest footer and a
/// notice of `notice` points. Wrapped hints make the footer one line
/// taller, and the card must not outgrow the window then.
fn full_page_card(notice: f32, rows: usize) -> f32 {
    SearchRow::HEIGHT + notice + 1.0 + rows as f32 * ListRow::HEIGHT + LauncherFooter::MAX_HEIGHT
}

/// The window's height before it is placed on a screen: room for a card
/// with a full page of rows, which is the size of ADR 71.
fn unplaced_window_height() -> f32 {
    CARD_TOP_OFFSET + full_page_card(0.0, PAGE_SIZE) + SHADOW_PADDING
}

/// The built-in entry that opens the console, as the core's commands
/// gadget names it.
const DEVELOPER_TOOLS_SOURCE: &str = "builtin-commands";
const DEVELOPER_TOOLS_ID: &str = "devtools";

/// The "Developer Tools" entry, which has no console to open while the dev
/// console is off.
fn is_developer_tools(entry: &SourcedEntry) -> bool {
    entry.source == DEVELOPER_TOOLS_SOURCE && entry.id == DEVELOPER_TOOLS_ID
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
const CHANGE_DWELL: std::time::Duration = std::time::Duration::from_millis(400);

/// How long the footer shows a gadget's note, unless a key clears it
/// first.
const NOTE_TIME: std::time::Duration = std::time::Duration::from_secs(4);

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
    /// Shared with the frame each render draws, so drawing does not copy
    /// the content.
    view: Arc<InlineView>,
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
    owner: String,
    key: String,
    height: f32,
}

/// What an action runs on: a row, or the inline view in the showing the
/// key press meant.
#[derive(Debug, Clone)]
enum Address {
    Row {
        source: String,
        id: String,
    },
    Inline {
        owner: String,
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
                source: entry.source.clone(),
                id: entry.id.clone(),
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
    /// The focus of a confirmation's Cancel and action buttons. The action
    /// has focus while the question waits, unless the user moved it to
    /// Cancel.
    confirm_focus: (FocusHandle, FocusHandle),
    input: Entity<TextField>,
    /// The text the current search runs for.
    query: String,
    results: ResultSet,
    list: ListState,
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
    remembered_row: Option<(String, String)>,
    stop: Stop,
    /// The user moved the selection since the query last changed. Until
    /// then the selection follows the best answer: the inline view when
    /// there is one, else the first row.
    user_moved: bool,
    inline_measure: Option<InlineMeasure>,
    /// Where the inline view's times read the present.
    time_source: Arc<dyn TimeSource>,
    /// The tallest card the window has room for, fixed when the window is
    /// placed. `None` until then, and then the list shows a full page.
    card_room: Option<f64>,
    hover: HoverGate,
    /// A search was started and its `Done` has not arrived.
    searching: bool,
    search: Option<ActiveSearch>,
    /// The footer's line in place of the hints: an error for the last
    /// action that did not run to an end, `<title> failed: <message>` (ADR
    /// 0062), a view's trouble, or a gadget's message; a warning for a key press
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
    /// Takes the note in the footer away after [`NOTE_TIME`]. A newer note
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
    content_images: Entity<content_images::ContentImages>,
    /// Icons marked loading in `icons` that no task is loading: the image
    /// pool had no room or kept the job waiting, or the row left the view
    /// before the load ended. The next `request_visible_icons` starts them
    /// again for the rows in view. The cache cannot take a key back out of
    /// the loading state, so the key stays there, and the row shows the
    /// fallback icon.
    icons_to_ask_again: HashSet<IconKey>,
    /// A frame was drawn since the last `prepare_show`. The control
    /// channel's `contentVisible` waits for it.
    rendered_since_show: bool,
    /// The mascot this window shows. The window owns the decoded image, so
    /// it is dropped with the window, however the window goes away.
    mascot: Option<PreparedMascot>,
    /// The alt text of the mascot, shown over the card after a double
    /// click on it.
    mascot_info: Entity<MascotInfoOverlay>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The icon in the control channel's `<kind>:<value>` form.
fn snapshot_icon(icon: &EntryIcon) -> String {
    match icon {
        EntryIcon::HeroIcon(name) => format!("heroicon:{name}"),
        EntryIcon::AssetIcon(path) => format!("asset:{}", path.display()),
        EntryIcon::Emoji(emoji) => format!("emoji:{emoji}"),
        EntryIcon::DataUrl(url) => url.clone(),
    }
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The window has no titlebar, so the title is only what assistive
        // technology reads when the panel appears.
        window.set_window_title(WindowId::Launcher.title());
        let input = cx.new(|cx| {
            let mut field = TextField::new("launcher-query", "Search", window, cx);
            field.set_placeholder("Type to search", cx);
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
                    this.query_changed(text, window, cx);
                }
            },
        );

        // Focus loss hides the launcher, like `tauri://blur` does.
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            // A window that is fading out has already been hidden.
            if !window.is_window_active() && session::is_visible(cx) {
                cx.defer(session::dismiss);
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
            this.apply_card_room();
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
        let content_images = cx.new(|_| content_images::ContentImages::new(jobs));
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
        // A window that goes without a hide still ends its view's session;
        // the host refuses the gadget's next view while one is live.
        cx.on_release(|this, cx| {
            if let Some(open) = this.view.take().filter(|open| !open.closed)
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
                // gone until it shows again, which focuses the field.
                if motion::fading_out(window, cx) {
                    return;
                }
                // A waiting confirmation keeps focus in its dialog.
                let target = if this.confirm.is_some() {
                    &this.confirm_focus.1
                } else {
                    &field
                };
                window.focus(target, cx);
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
            confirm_focus: (
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
            ),
            input,
            query: String::new(),
            results: ResultSet::default(),
            list: ListState::default(),
            inline: None,
            view: None,
            search_activation: escape::Activation::Plain,
            stack: Vec::new(),
            remembered_row: None,
            stop: Stop::Row,
            user_moved: false,
            inline_measure: None,
            time_source: Arc::new(SystemClock),
            card_room: None,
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
            mascot_info: cx.new(|_| MascotInfoOverlay::new()),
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
        if let Some(session) = &self.session {
            session.update(cx, |session, _| session.begin_show());
        }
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
    /// setting changed while the window is open, or while it faded out and
    /// came back. `scale` is the scale of the screen the window is on.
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
    /// 0.16 frontend (`src/launcher/snapshot.ts` at `548d921b`). The inline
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
                torchsnap_core::best_effort::discard(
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
    /// [`NOTE_TIME`], or until the next key.
    fn show_note(&mut self, gadget: &str, text: &str, cx: &mut Context<Self>) {
        let name = gadget_effects::gadget_name(gadget, cx);
        let line = FooterLine::error(format!("{name}: {text}"));
        self.footer_line = Some(line.clone());
        self.note_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_TIME).await;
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

    fn run_slot(&mut self, slot: ActionSlot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.selected_runnable() else {
            return;
        };
        self.run(target, slot, window, cx);
    }

    /// Whether `target` changed under the selection less than
    /// [`CHANGE_DWELL`] ago: a row by a refresh, the inline view by a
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
                < CHANGE_DWELL
        })
    }

    /// Runs `slot` of `target`, unless it changed just now or a
    /// confirmation waits. A destructive action of a row asks first while
    /// the user has that on.
    fn run(
        &mut self,
        target: Runnable,
        slot: ActionSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // While a confirmation waits its buttons answer; no key or click
        // below it runs anything.
        if self.confirm.is_some() {
            return;
        }
        // A row runs only as it reads now. A click runs what the frame
        // under the pointer drew, so a row that went or changed since then
        // runs nothing.
        let row = match &target.address {
            Address::Row { source, id } => {
                let current = self
                    .results
                    .entries()
                    .iter()
                    .find(|entry| &entry.source == source && &entry.id == id);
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
            self.confirm = Some(confirm::Confirmation {
                slot,
                label: slots::action_label(&action, &target.title),
                title: target.title,
                target: confirm::ConfirmTarget::Row(row),
            });
            cx.notify();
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
    /// (`Dismiss`) checks that the show it started in is still the one on
    /// screen; the footer line goes through the view, which is gone by
    /// then.
    fn execute(
        &mut self,
        target: Runnable,
        slot: ActionSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.footer_line = None;
        let jobs = session::session(cx).jobs.clone();
        let show = session::current_show(cx);
        // The action is an interaction of its own. Its number is taken
        // here, on the key press, and not when the job runs.
        let stamp = session::interaction(cx).bump();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(job) = cx.update(|_, cx| match &target.address {
                Address::Row { source, id } => jobs.execute(source, id, slot, stamp, cx),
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
                        cx.update(|_, cx| session::dismiss_if_current(show, cx)),
                    );
                }
                Ok(PostAction::KeepOpen) => return,
                Ok(PostAction::Quit) => {
                    return torchsnap_ui::released::ignore_released(cx.update(|_, cx| cx.quit()));
                }
                Ok(PostAction::OpenView(ask)) => {
                    // A view an action asks for is its own gadget's.
                    let gadget = match &target.address {
                        Address::Row { source, .. } => source.clone(),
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
                            let current = session::current_show(cx) == show
                                && session::interaction(cx).current() == stamp.value;
                            if !current {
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
        // A positive y scrolls the content down, which moves the window of
        // rows up the list.
        let delta = -f32::from(event.delta.pixel_delta(px(ListRow::HEIGHT)).y);
        // The wheel scrolls the rows only: with the inline view selected
        // the window moves under it and the selection stays.
        let moved = match self.stop {
            Stop::Inline => self.list.scroll(delta, self.results.len()),
            Stop::Row => self.list.wheel(delta, self.results.len()),
        };
        if moved {
            cx.notify();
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
                key: id,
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

    fn footer_state(&self) -> FooterState {
        if self.confirm.is_some() {
            return confirmation_footer();
        }
        self.selected_runnable()
            .map(|target| FooterState::for_entry(&target.actions, &target.title))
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
            _ => INLINE_MAX_HEIGHT,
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
            self.apply_card_room();
            cx.notify();
        }
    }

    fn notice_height(&self) -> f32 {
        if self.notice.is_some() || self.recovery.is_some() || self.save_failure.is_some() {
            LauncherNotice::HEIGHT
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
    /// an inline frame of `inline` points: as many as the room allows, up
    /// to [`PAGE_SIZE`], and at least one. Room for the tallest footer is
    /// always reserved, so a row count does not change when the footer
    /// comes, goes or wraps. Before placement the room is the window's
    /// first size, a full page.
    fn page_rows(&self, notice: f32, inline: f32) -> usize {
        let room = self
            .card_room
            .unwrap_or_else(|| f64::from(full_page_card(notice, PAGE_SIZE)));
        let fixed = SearchRow::HEIGHT + notice + 1.0 + inline + LauncherFooter::MAX_HEIGHT;
        ResultStops::rows_in((room - f64::from(fixed)) as f32).clamp(1, PAGE_SIZE)
    }

    /// Fits the list to a work area of `work_height` and fixes the card
    /// room for as long as the window shows. The window is sized for the
    /// tallest card that fits, so typing changes the card inside it and
    /// never the window: AppKit keeps a resized window's bottom edge, and
    /// each resize would move the mascot and the search row.
    pub(super) fn fit_to_work_height(&mut self, work_height: f64) {
        self.card_room = Some(placement::max_card_height(
            work_height,
            f64::from(CARD_TOP_OFFSET),
        ));
        // The room shrinks to the full page's card, the window's size. A
        // notice that comes later takes its room from the rows, and one
        // that goes leaves the rows as they are. All heights are whole
        // points, so the page's rows fit this room exactly.
        self.card_room = Some(f64::from(self.full_page_card_height()));
        self.apply_card_room();
    }

    /// Fits the page to the room the window has left for rows. The inline
    /// frame takes its room from the rows, so the window, sized for a full
    /// page without one, never changes for it.
    fn apply_card_room(&mut self) {
        let rows = self.page_rows(self.notice_height(), self.inline_height());
        self.list.set_page_size(rows, self.results.len());
    }

    /// The card height the window holds room for: the room fixed by the
    /// last placement, or before the first one the card of a full page.
    fn frame_card_height(&self) -> f32 {
        match self.card_room {
            Some(room) => room as f32,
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
    pub(super) fn search_row_escape(&self, window: &Window, cx: &App) -> &'static str {
        escape::hint(self.escape_outcome(self.content_focused(window, cx), cx))
    }

    fn key_context(&self) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(LAUNCHER_CONTEXT);
        // A waiting confirmation binds no slot key; its buttons take the
        // keys.
        if self.confirm.is_some() {
            return context;
        }
        if let Some(open) = &self.view {
            // A view's stop binds the keys of the slots it fills.
            if open.detail_overflows() {
                context.add(DETAIL_OVERFLOW);
            }
            if open.columns() > 1 {
                context.add(GRID_COLUMNS);
            }
            for action in open.selected_actions().0 {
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

/// The size icons are decoded at: the row's icon size in device pixels.
fn icon_pixel_size(window: &Window) -> u32 {
    (ListIcon::SIZE * window.scale_factor()).round() as u32
}

/// The size an inline view's icon of `size` is decoded at, in device
/// pixels.
fn inline_icon_pixels(size: torchsnap_gadget_ui::ui::IconSize, window: &Window) -> u32 {
    (inline_view::icon_points(size) * window.scale_factor()).round() as u32
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let icon_pixels = icon_pixel_size(window);

        let mascot = self.mascot.clone();
        let mascot_placement = mascot
            .as_ref()
            .map(|prepared| mascot::place(prepared.mode, prepared.info.as_ref(), CARD_WIDTH));

        // Painting first: a newly painted tree can end a waiting question,
        // and nothing below may draw one that ended.
        self.paint_view(cx);
        let confirmation = self.confirm.as_ref().map(|waiting| {
            let confirm = cx.weak_entity();
            let cancel = cx.weak_entity();
            confirm::modal(
                waiting,
                (&self.confirm_focus.0, &self.confirm_focus.1),
                move |window, cx| {
                    torchsnap_ui::released::ignore_released(
                        confirm.update(cx, |this, cx| this.click_confirm(window, cx)),
                    );
                },
                move |_, cx| {
                    torchsnap_ui::released::ignore_released(
                        cancel.update(cx, |this, cx| this.cancel_confirmation(cx)),
                    );
                },
            )
        });
        // Focus goes back to the field, also when the confirmation opened
        // from a control of the content: the field's keys answer next.
        let drawn = std::mem::replace(&mut self.confirmation_drawn, confirmation.is_some());
        if drawn && confirmation.is_none() {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        let search_row = search_row(
            self.input.clone(),
            mascot_placement.and_then(|p| p.anchor_from_right),
            self.search_row_escape(window, cx),
        );
        let content = if self.view.is_some() {
            Some(self.render_view(&palette, window, cx).into_any_element())
        } else {
            (!self.results.is_empty() || self.inline.is_some()).then(|| {
                self.render_content(&palette, icon_pixels, window, cx)
                    .into_any_element()
            })
        };

        let card = Card::new("card")
            .debug_selector(|| "launcher-card".into())
            .w(px(CARD_WIDTH))
            // Clicks inside the card never reach the dismiss handler.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(search_row)
            // Focus on a notice's button takes the arrows and Return from
            // the launcher's bindings, through the dispatch path.
            .children(
                self.render_notice(cx)
                    .map(|notice| div().key_context(CONTENT_FOCUS).child(notice)),
            )
            .children(content)
            // Last, so it paints over the rest of the card.
            .child(self.mascot_info.clone());

        let announcement = self.announcement_text();
        let active_option = match self.view.as_mut() {
            Some(open) => open.active_option(),
            None => announce::active_option(
                self.results.entries(),
                self.live_inline(),
                self.stop == Stop::Inline,
                self.list.selected(),
            ),
        };
        let view_speech = self
            .view
            .as_ref()
            .and_then(|open| open.spoken.as_ref())
            .map(|(sentence, _)| sentence.clone());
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
            .key_context(self.key_context())
            .track_focus(&self.focus_handle)
            .map(|root| Self::on_actions(root, cx))
            // A click on the transparent area around the card dismisses.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.defer(session::dismiss))
            .child(
                self.trap
                    .attach(div())
                    .absolute()
                    .top(px(CARD_TOP_OFFSET))
                    .left(px(SHADOW_PADDING))
                    .w(px(CARD_WIDTH))
                    // A screen reader stays in the confirmation's dialog
                    // while it waits, as Tab does.
                    .child(BehindModal::new("launcher-behind", confirmation.is_some()).child(card))
                    .children(confirmation)
                    .children(announcement.as_deref().map(announce::status_node))
                    .children(view_speech.as_deref().map(announce::view_speech_node))
                    .children(mascot_element),
            );
        motion::window_fade(root, window, cx)
    }
}

/// The footer under a waiting confirmation: no slot key runs there, and
/// Escape cancels.
fn confirmation_footer() -> FooterState {
    FooterState {
        primary: None,
        hints: vec![slots::Hint {
            combo: torchsnap_ui::keys::Combo::key("Escape"),
            also: None,
            label: escape::hint(escape::EscapeOutcome::CloseOverlay).to_owned(),
        }],
    }
}

/// The longest host the footer names in full.
const FOOTER_HOST_CHARS: usize = 40;

/// `host`, cut from the front to fit the footer, so its end, the part a
/// reader checks, stays: "…docs.example.com".
fn elided_host(host: &str) -> String {
    let count = host.chars().count();
    if count <= FOOTER_HOST_CHARS {
        return host.to_owned();
    }
    let tail: String = host.chars().skip(count - (FOOTER_HOST_CHARS - 1)).collect();
    format!("…{tail}")
}

impl Launcher {
    fn render_notice(&self, cx: &mut Context<Self>) -> Option<LauncherNotice> {
        if let Some(moved_to) = &self.recovery {
            return Some(self.render_recovery_notice(moved_to.clone()));
        }
        if let Some(save) = &self.save_failure {
            return self.render_save_failure_notice(save, cx);
        }
        let message = self.notice.clone()?;
        let launcher = cx.entity();
        Some(
            LauncherNotice::new(message)
                .on_open(|_, cx| {
                    let request = OpenRequest::Settings {
                        section: Some("gadgets".to_owned()),
                    };
                    if let Err(error) = registry::open(request, cx) {
                        log::warn!("failed to open the Gadgets settings: {error}");
                    }
                    // A Settings window that is already key does not take
                    // the key from the launcher, so nothing else hides it.
                    cx.defer(session::dismiss);
                })
                .on_dismiss(move |_, cx| {
                    launcher.update(cx, |this, cx| this.dismiss_notice(cx));
                }),
        )
    }

    /// The notice for a damaged `settings.json`. The visible line is short
    /// because the row is cut to one line, so the file's place is one
    /// button away and in the text assistive technology reads.
    fn render_recovery_notice(&self, moved_to: PathBuf) -> LauncherNotice {
        let session = self.session.clone();
        let description = format!(
            "Settings were damaged and reset to the defaults. The old file is kept as {}.",
            moved_to.display()
        );
        LauncherNotice::new("Settings were damaged and reset")
            .ids("settings-notice")
            .open_label("Show file")
            .description(description)
            .on_open(move |_, cx| reveal_in_finder(&moved_to, cx))
            .on_dismiss(move |_, cx| {
                if let Some(session) = &session {
                    session.update(cx, |session, cx| session.dismiss_settings_recovery(cx));
                }
            })
    }

    /// The notice for settings that could not be written. The visible line
    /// is short because the row is cut to one line; the cause and what the
    /// app does next are in the text assistive technology reads. While a
    /// Retry runs, the notice says so and its Retry is disabled.
    fn render_save_failure_notice(
        &self,
        save: &SaveState,
        cx: &mut Context<Self>,
    ) -> Option<LauncherNotice> {
        let error = save.failure.as_ref()?;
        let session = self.session.clone();
        let notice = if save.retrying {
            LauncherNotice::new(RETRYING_SAVE).busy()
        } else {
            let settings = session::session(cx).settings.clone();
            let description = format!(
                "{error}. Torchsnap tries again with the next change and when it quits. \
                 Changes that still cannot be saved are lost when it quits."
            );
            LauncherNotice::new("Settings could not be saved")
                .description(description)
                .announcement(save.alerts)
                .on_open(move |_, cx| {
                    settings.update(cx, |settings, cx| settings.retry_save(cx));
                })
        };
        Some(
            notice
                .ids("save-failure-notice")
                .open_label("Retry")
                .on_dismiss(move |_, cx| {
                    if let Some(session) = &session {
                        session.update(cx, |session, cx| {
                            session.set_save_failure_dismissed(true, cx);
                        });
                    }
                }),
        )
    }

    /// Divider, the inline view and the visible rows, the footer.
    fn render_content(
        &self,
        palette: &Palette,
        icon_pixels: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let count = self.results.len();
        let visible: Range<usize> = self.list.visible(count);
        let selected = match self.stop {
            Stop::Row => Some(self.list.selected()),
            Stop::Inline => None,
        };
        let inline = self
            .inline
            .as_ref()
            .map(|shown| self.render_inline(shown, window, cx));

        let rows: Vec<ListRow> = visible
            .map(|index| {
                let entry = &self.results.entries()[index];
                let clicked = entry.clone();
                ListRow::new(("row", index), entry.title.clone())
                    .title_matches(entry.title_positions.clone())
                    .when_some(entry.subtitle.clone(), ListRow::subtitle)
                    .subtitle_matches(entry.subtitle_positions.clone())
                    .icon(self.result_icon(entry.icon.as_ref(), icon_pixels, cx))
                    .selected(Some(index) == selected)
                    // The pointer selects a row only on arriving at it by a
                    // move (see `HoverGate`).
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        let position = (f32::from(event.position.x), f32::from(event.position.y));
                        let on_it = this.stop == Stop::Row && this.list.selected() == index;
                        // A waiting confirmation keeps the selection on
                        // the row it asks about.
                        if this.hover.follows(Hovered::Row(index), position)
                            && !on_it
                            && this.confirm.is_none()
                        {
                            session::interaction(cx).bump();
                            this.user_moved = true;
                            this.stop = Stop::Row;
                            this.list.select(index, this.results.len());
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(Runnable::row(&clicked), ActionSlot::Primary, window, cx);
                    }))
            })
            .collect();

        let footer = match &self.footer_line {
            Some(FooterLine {
                level: FooterLevel::Error,
                text,
            }) => Some(LauncherFooter::error(text.clone())),
            Some(FooterLine {
                level: FooterLevel::Warning,
                text,
            }) => Some(LauncherFooter::warning(text.clone())),
            None => {
                let state = self.footer_state();
                (!state.is_empty()).then(|| LauncherFooter::hints(state))
            }
        };

        div()
            .flex()
            .flex_col()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                results_accessible()
                    .apply(div().id("results"))
                    .flex()
                    .flex_col()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .children(inline)
                    .children(rows),
            )
            .children(footer)
    }

    /// The open view in the result list's place: its tree in the room a
    /// full page of rows takes, the busy indicator while it works on
    /// what the user sent, and the footer with what is wrong.
    fn render_view(
        &mut self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.follow_view_scrollbar(cx);
        let in_content = self.content_focused(window, cx);
        let room = self.view_room();
        let list_room = self.view_list_room();
        let filtered = self.view.as_mut().and_then(view::OpenedView::filtered);
        let now = cx.background_executor().now();
        let stand_ins = self
            .view
            .as_mut()
            .is_some_and(|open| open.stand_ins_due(now, list_room));
        let open = self
            .view
            .as_ref()
            .expect("render_view runs while a view shows");
        let busy = self
            .view_busy(cx)
            .then(|| ProgressBar::new("view-busy", "Working").pulsing());
        // A split's list scrolls in its pane, which holds its scrollbar;
        // without one the room does.
        let split = open.shown_tree().is_some_and(|tree| tree.split().is_some());
        let scrollbar =
            torchsnap_ui::scroll::Scrollbar::new("gadget-view-scrollbar", open.scrollbar.clone());
        let (pane_scrollbar, room_scrollbar) = if split {
            (Some(scrollbar), None)
        } else {
            (None, Some(scrollbar))
        };
        let surface = open.shown_tree().map(|tree| {
            let icons = gadget_view::view_icons(tree)
                .into_iter()
                .map(|(icon, points)| (icon.clone(), self.view_icon(icon, points, window, cx)))
                .collect();
            let launcher = cx.weak_entity();
            let hover = cx.weak_entity();
            let click = cx.weak_entity();
            ViewSurface::new(Arc::clone(tree), icons, self.time_source.clone(), room)
                .session(open.session.id)
                .detail_scroll(open.detail_scroll.clone())
                .link_focus(open.link_focus.clone())
                .markdown(Arc::clone(&open.markdown))
                .on_link({
                    let launcher = cx.weak_entity();
                    let session = open.session.id;
                    move |path, _, cx| {
                        torchsnap_ui::released::ignore_released(
                            launcher.update(cx, |this, cx| this.open_view_link(path, session, cx)),
                        );
                    }
                })
                .images(
                    self.content_images
                        .read(cx)
                        .shown(&open.session.gadget, &open.images),
                )
                .on_images({
                    let content = self.content_images.clone();
                    let (owner, held) = (open.session.gadget.clone(), Arc::clone(&open.images));
                    move |requests, window, cx| {
                        content.update(cx, |images, cx| {
                            images.want(&owner, &held, requests, window, cx);
                        });
                    }
                })
                .filtered(filtered.clone())
                .selected(open.surface_selection())
                .scroll(open.scroll)
                .list_top(open.measure.list_top)
                .above(open.measure.above)
                .list_width(open.list_width())
                .stand_ins(stand_ins)
                .on_measure(move |measure, _, cx| {
                    torchsnap_ui::released::ignore_released(
                        launcher.update(cx, |this, cx| this.view_measured(measure, cx)),
                    );
                })
                .on_hover(move |stop, _, cx| {
                    torchsnap_ui::released::ignore_released(
                        hover.update(cx, |this, cx| this.hover_view_stop(stop, cx)),
                    );
                })
                .on_click(move |stop, _, cx| {
                    torchsnap_ui::released::ignore_released(
                        click.update(cx, |this, cx| this.click_view_stop(stop, cx)),
                    );
                })
        });
        // A split's list pages in its pane: its own scroll from the top of
        // the pane's column, in the pane's room.
        let list_scroll = (open.scroll - open.measure.list_top).max(0.0);
        let surface = surface.map(|surface| match pane_scrollbar {
            Some(scrollbar) => surface
                .pane_overlay(scrollbar)
                .list_viewport(list_scroll, list_room),
            None => surface,
        });
        // A grid names its selected cell on a line under the room, which
        // stays in sight however far the grid scrolls.
        let caption = open.shows_grid().then(|| {
            let line = open
                .shown_tree()
                .and_then(|tree| gadget_view::grid_caption(tree, open.surface_selection()));
            torchsnap_ui::layout::selectable(
                "view-grid-caption",
                div()
                    .h(px(torchsnap_ui::list::GridCaption::HEIGHT))
                    .px(px(torchsnap_gadget_ui::ui::layout::GRID_INSET))
                    .children(line),
            )
        });
        let footer = match (&self.footer_line, open.trouble_line()) {
            (
                Some(FooterLine {
                    level: FooterLevel::Warning,
                    text,
                }),
                _,
            ) => Some(LauncherFooter::warning(text.clone())),
            (Some(FooterLine { text, .. }), _) => Some(LauncherFooter::error(text.clone())),
            (None, Some(line)) => Some(LauncherFooter::error(line.to_owned())),
            (None, None) => Some(LauncherFooter::hints(self.view_footer(in_content, cx))),
        };
        div()
            .flex()
            .flex_col()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                div()
                    .id("gadget-view-room")
                    .debug_selector(|| "gadget-view-room".into())
                    // Focus on a control of the view takes the arrows and
                    // Return from the launcher's bindings, in the very key
                    // that follows a Tab.
                    .key_context(CONTENT_FOCUS)
                    .relative()
                    .h(px(room))
                    .overflow_hidden()
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                        // A wheel line is one row of the shown list, or one
                        // cell row of its grid.
                        let line = this
                            .view
                            .as_mut()
                            .map_or(ListRow::HEIGHT, view::OpenedView::line_height);
                        let delta = -f32::from(event.delta.pixel_delta(px(line)).y);
                        this.scroll_view(delta, cx);
                    }))
                    .children(surface)
                    .children(room_scrollbar)
                    .children(busy.map(|bar| {
                        div()
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .w_full()
                            .child(bar)
                    })),
            )
            .children(caption)
            .children(footer)
    }

    /// The hints of the open view's footer: the selected stop's slots,
    /// Ctrl+D and Ctrl+U while the detail overflows, and Escape's.
    pub(super) fn view_footer(&self, in_content: bool, cx: &App) -> slots::FooterState {
        let Some(open) = &self.view else {
            return slots::FooterState::default();
        };
        if self.confirm.is_some() {
            return confirmation_footer();
        }
        let mut state = open.footer_state();
        // Return belongs to a focused control of the card then; on a link,
        // it opens the link, and the footer says where it goes.
        if in_content {
            state.primary = open
                .link_focus
                .borrow()
                .now
                .as_deref()
                .map(|host| slots::Hint {
                    combo: slots::slot_key(ActionSlot::Primary),
                    also: None,
                    label: format!("Opens {}", elided_host(host)),
                });
        }
        if open.detail_overflows() {
            let ctrl = torchsnap_ui::keys::Modifiers {
                control: true,
                ..Default::default()
            };
            state.hints.push(slots::Hint {
                combo: torchsnap_ui::keys::Combo::new(ctrl, "D"),
                also: Some(torchsnap_ui::keys::Combo::new(ctrl, "U")),
                label: "Scroll".to_owned(),
            });
        }
        // Escape's hint says what the key does in this view.
        state.hints.push(slots::Hint {
            combo: torchsnap_ui::keys::Combo::key("Escape"),
            also: None,
            label: self.escape_hint(in_content, cx).to_owned(),
        });
        state
    }

    /// An icon of the open view as the icon cache has it, at `points`.
    fn view_icon(&self, icon: &EntryIcon, points: f32, window: &Window, cx: &App) -> InlineIcon {
        match icon {
            EntryIcon::HeroIcon(name) => InlineIcon::Hero(torchsnap_ui::assets::hero_icon_path(
                &session::session(cx).hero_icons,
                name,
            )),
            EntryIcon::Emoji(emoji) => InlineIcon::Emoji(emoji.clone().into()),
            EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_) => {
                let pixels = (points * window.scale_factor()).round() as u32;
                let key = IconKey::new(icon.clone(), pixels);
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => InlineIcon::Image(image.clone()),
                    _ => InlineIcon::Empty,
                }
            }
        }
    }

    /// The inline frame of `shown`, selected when the selection is on it.
    /// The pointer selects it on arriving, a click runs its primary slot,
    /// and its laid-out height comes back to the page arithmetic.
    fn render_inline(
        &self,
        shown: &ShownInline,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> InlineFrame<EntryIcon> {
        let icons = inline_view::icons(&shown.view.content)
            .into_iter()
            .map(|(icon, size)| (icon.clone(), self.inline_icon(icon, size, window, cx)))
            .collect();
        let selected = !shown.stale && self.stop == Stop::Inline;
        let view = &shown.view;
        let frame = InlineFrame::new(
            inline_view::accessible(view, selected, shown.stale),
            Arc::new(view.content.clone()),
            icons,
            self.time_source.clone(),
        )
        .markdown(Arc::clone(&view.markdown))
        .images(
            self.content_images
                .read(cx)
                .shown(&view.owner, &view.images),
        )
        .on_images({
            let content = self.content_images.clone();
            let (owner, held) = (view.owner.clone(), Arc::clone(&view.images));
            move |requests, window, cx| {
                content.update(cx, |images, cx| {
                    images.want(&owner, &held, requests, window, cx);
                });
            }
        })
        .selected(selected);
        let launcher = cx.weak_entity();
        let frame = frame.on_measure(move |height, _, cx| {
            torchsnap_ui::released::ignore_released(
                launcher.update(cx, |this, cx| this.measured_inline(height, cx)),
            );
        });
        if shown.stale {
            return frame;
        }
        let clicked = Runnable::inline(&shown.view);
        frame
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let position = (f32::from(event.position.x), f32::from(event.position.y));
                if this.hover.follows(Hovered::Inline, position)
                    && this.stop != Stop::Inline
                    && this.live_inline().is_some()
                    && this.confirm.is_none()
                {
                    session::interaction(cx).bump();
                    this.user_moved = true;
                    this.stop = Stop::Inline;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run(clicked.clone(), ActionSlot::Primary, window, cx);
            }))
    }

    /// An icon of the inline view as the icon cache has it, at the size
    /// the frame draws it.
    fn inline_icon(
        &self,
        icon: &EntryIcon,
        size: torchsnap_gadget_ui::ui::IconSize,
        window: &Window,
        cx: &App,
    ) -> InlineIcon {
        match icon {
            EntryIcon::HeroIcon(name) => InlineIcon::Hero(torchsnap_ui::assets::hero_icon_path(
                &session::session(cx).hero_icons,
                name,
            )),
            EntryIcon::Emoji(emoji) => InlineIcon::Emoji(emoji.clone().into()),
            EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_) => {
                let key = IconKey::new(icon.clone(), inline_icon_pixels(size, window));
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => InlineIcon::Image(image.clone()),
                    _ => InlineIcon::Empty,
                }
            }
        }
    }

    fn result_icon(&self, icon: Option<&EntryIcon>, icon_pixels: u32, cx: &App) -> ListIcon {
        match icon {
            None => ListIcon::fallback(),
            Some(EntryIcon::HeroIcon(name)) => ListIcon::hero(
                torchsnap_ui::assets::hero_icon_path(&session::session(cx).hero_icons, name),
            ),
            Some(EntryIcon::Emoji(emoji)) => ListIcon::emoji(emoji.clone()),
            // An icon nobody asked for yet is requested by the next
            // `request_visible_icons`; until then it shows as loading.
            Some(asset @ (EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_))) => {
                let key = IconKey::new(asset.clone(), icon_pixels);
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => ListIcon::image(image.clone()),
                    Some(IconState::Failed) => ListIcon::fallback(),
                    Some(IconState::Loading) if self.icons_to_ask_again.contains(&key) => {
                        ListIcon::fallback()
                    }
                    Some(IconState::Loading) | None => ListIcon::pending(),
                }
            }
        }
    }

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
        let inline = self.inline.iter().flat_map(|shown| {
            inline_view::icons(&shown.view.content)
                .into_iter()
                .map(|(icon, size)| {
                    (
                        icon.clone(),
                        inline_icon_pixels(size, window),
                        shown.view.owner.clone(),
                    )
                })
        });
        let assets: Vec<(EntryIcon, u32, String)> = inline
            .chain(rows)
            .filter(|(icon, _, _)| matches!(icon, EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_)))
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
    fn load_icon(&mut self, key: IconKey, owner: String, window: &Window, cx: &mut Context<Self>) {
        self.icons.mark_loading(key.clone());
        self.start_icon_task(key, owner, window, cx);
    }

    /// Starts the task that loads the icon of `key`, which is marked
    /// loading in `icons`.
    fn start_icon_task(
        &mut self,
        key: IconKey,
        owner: String,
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
            settings,
        )
        .with_gadgets(gadgets),
    );
    mascot_lifecycle::init(
        mascot::open_store(cx.global::<AppState>().platform.resources.as_ref()),
        cx,
    );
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
            if let (Some(query), Some(handle)) = (query, session::launcher_window(cx)) {
                torchsnap_ui::released::ignore_released(
                    handle.update(cx, |launcher, window, cx| {
                        launcher.set_query(&query, window, cx)
                    }),
                );
            }
        });
    })
    .detach();
}

/// The list the rows belong to, which gives their options a context.
fn results_accessible() -> Accessible {
    Accessible::labelled(Role::ListBox, "Results")
}

#[cfg(test)]
mod tests;
