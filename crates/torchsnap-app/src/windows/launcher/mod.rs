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
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Mutex;

    use gpui::{TestAppContext, VisualTestContext, WindowHandle};

    use super::*;

    use super::session::LauncherWindow;
    use crate::ports::launcher::{Action, IconBytes, LauncherPort, SearchSink};
    use crate::shared::launcher_parts::slots::ALL_SLOTS;
    use crate::test_support::mascot_set::dir_store;
    use crate::test_support::settings::{
        MakeSettings, run_held_writes, settings_model, settings_model_held,
    };

    /// Answers every search at once with the entries whose title contains
    /// the query, and records what `execute` was asked to run.
    pub(super) struct TestBackend {
        entries: Vec<SourcedEntry>,
        executed: Mutex<Vec<(String, ActionSlot)>>,
        /// The numbers of the interactions that ran the actions.
        stamps: Mutex<Vec<u64>>,
    }

    impl LauncherPort for TestBackend {
        fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
            let entries = self
                .entries
                .iter()
                .filter(|entry| !query.is_empty() && entry.title.contains(&query))
                .cloned()
                .collect();
            sink(SearchMessage::Results {
                source: "test".into(),
                entries,
            });
            sink(SearchMessage::Done);
            SearchHandle::new(|| {})
        }

        fn execute(
            &self,
            _source: &str,
            entry_id: &str,
            slot: ActionSlot,
            stamp: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            self.stamps
                .lock()
                .expect("no test thread panics while holding the lock")
                .push(stamp.value);
            self.executed
                .lock()
                .expect("no test thread panics while holding the lock")
                .push((entry_id.to_owned(), slot));
            if entry_id.starts_with("failing") {
                Err(torchsnap_core::error::SharedError::msg("boom"))
            } else if entry_id.starts_with("view") {
                Ok(PostAction::OpenView(crate::ports::launcher::ViewAsk {
                    view: "things".into(),
                    argument: None,
                    query: String::new(),
                }))
            } else if entry_id.starts_with("dismissing") {
                Ok(PostAction::Dismiss)
            } else {
                Ok(PostAction::KeepOpen)
            }
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            Ok(PostAction::KeepOpen)
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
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

    /// An entry titled `title` (also its id) that fills `slots`. Scores
    /// fall with the index, so the list keeps the given order.
    pub(super) fn entry(index: usize, title: &str, slots: &[ActionSlot]) -> SourcedEntry {
        SourcedEntry {
            source: "test".into(),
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

    fn entries(titles: &[(&str, &[ActionSlot])]) -> Vec<SourcedEntry> {
        titles
            .iter()
            .enumerate()
            .map(|(index, (title, slots))| entry(index, title, slots))
            .collect()
    }

    /// A launcher in a test window, on a `LauncherSession` with `backend`.
    pub(super) fn launcher(
        backend: Arc<TestBackend>,
        cx: &mut TestAppContext,
    ) -> (Entity<Launcher>, &mut VisualTestContext) {
        launcher_with_settings(
            backend,
            crate::test_support::settings::FakeSettings::new([]),
            cx,
        )
    }

    /// Like `launcher`, over a settings model on `store`.
    fn launcher_with_settings(
        backend: Arc<TestBackend>,
        store: Arc<crate::test_support::settings::FakeSettings>,
        cx: &mut TestAppContext,
    ) -> (Entity<Launcher>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = crate::test_support::settings::settings_model(store, cx);
            cx.set_global(
                LauncherWindow::new(
                    backend,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        });
        cx.add_window_view(Launcher::new)
    }

    /// A settings model over an empty fake store: every key at its
    /// default.
    pub(super) fn test_settings(cx: &mut App) -> Entity<SettingsModel> {
        use crate::test_support::settings::{FakeSettings, settings_model};
        settings_model(FakeSettings::new([]), cx)
    }

    pub(super) fn backend(entries: Vec<SourcedEntry>) -> Arc<TestBackend> {
        Arc::new(TestBackend {
            entries,
            executed: Mutex::new(Vec::new()),
            stamps: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.set_query(text, window, cx)
        });
        cx.run_until_parked();
    }

    pub(super) fn executed(backend: &TestBackend) -> Vec<(String, ActionSlot)> {
        std::mem::take(
            &mut *backend
                .executed
                .lock()
                .expect("no test thread panics while holding the lock"),
        )
    }

    fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> usize {
        launcher.read_with(cx, |launcher, _| launcher.list.selected())
    }

    /// The card's height in the last frame drawn.
    fn drawn_card_height(cx: &mut VisualTestContext) -> f32 {
        cx.run_until_parked();
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        f32::from(card.size.height)
    }

    fn assert_height(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "height {actual}, expected {expected}"
        );
    }

    // ---- accessibility ----

    #[gpui::test]
    fn the_window_announces_its_title(cx: &mut TestAppContext) {
        let (_launcher, cx) = launcher(backend(Vec::new()), cx);
        assert_eq!(
            cx.window_title().as_deref(),
            Some(WindowId::Launcher.title())
        );
    }

    /// The result the query field names as its active option.
    fn active_label(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
        launcher.read_with(cx, |launcher, cx| {
            launcher
                .input
                .read(cx)
                .exposed_active_option()
                .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
        })
    }

    #[gpui::test]
    fn the_query_field_names_the_selected_result_as_its_active_option(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("alpha", &[]), ("beta", &[])])), cx);
        assert_eq!(active_label(&launcher, cx), None, "nothing is listed yet");

        type_query(&launcher, "a", cx);
        assert_eq!(active_label(&launcher, cx).as_deref(), Some("alpha (1/2)"));
        cx.simulate_keystrokes("down");
        assert_eq!(active_label(&launcher, cx).as_deref(), Some("beta (2/2)"));
        cx.simulate_keystrokes("up");
        assert_eq!(active_label(&launcher, cx).as_deref(), Some("alpha (1/2)"));
    }

    #[gpui::test]
    fn clearing_the_query_clears_the_active_option(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("alpha", &[])])), cx);
        type_query(&launcher, "a", cx);
        assert!(active_label(&launcher, cx).is_some());
        type_query(&launcher, "", cx);
        assert_eq!(active_label(&launcher, cx), None);
    }

    // ---- keys ----

    #[gpui::test]
    fn each_slot_key_runs_its_slot_when_filled(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("app", &ALL_SLOTS)]));
        let (launcher, cx) = launcher(backend.clone(), cx);
        type_query(&launcher, "app", cx);

        let keys = [
            ("enter", ActionSlot::Primary),
            ("cmd-enter", ActionSlot::Secondary),
            ("cmd-c", ActionSlot::Copy),
            ("cmd-shift-r", ActionSlot::Reveal),
            ("cmd-backspace", ActionSlot::Delete),
            ("cmd-,", ActionSlot::OpenSettings),
        ];
        for (key, slot) in keys {
            cx.simulate_keystrokes(key);
            assert_eq!(executed(&backend), [("app".to_owned(), slot)], "{key}");
        }
    }

    #[gpui::test]
    fn slot_keys_do_nothing_for_empty_slots(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("app", &[ActionSlot::Primary])]));
        let (launcher, cx) = launcher(backend.clone(), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("cmd-enter cmd-c cmd-shift-r cmd-,");
        assert!(executed(&backend).is_empty());
        // Without a delete slot Cmd+Backspace edits the query instead.
        cx.simulate_keystrokes("cmd-backspace");
        assert!(executed(&backend).is_empty());
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
    }

    #[gpui::test]
    fn the_query_field_edits_by_word_and_undoes(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "foo bar", cx);

        cx.simulate_keystrokes("alt-backspace");
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "foo "));
        cx.simulate_keystrokes("cmd-z");
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "foo bar"));
    }

    #[gpui::test]
    fn cmd_backspace_deletes_the_entry_only_when_it_has_a_delete_slot(cx: &mut TestAppContext) {
        let backend = backend(entries(&[
            ("with delete", &[ActionSlot::Delete]),
            ("without delete", &[]),
        ]));
        let (launcher, cx) = launcher(backend.clone(), cx);

        type_query(&launcher, "with delete", cx);
        cx.simulate_keystrokes("cmd-backspace");
        assert_eq!(
            executed(&backend),
            [("with delete".to_owned(), ActionSlot::Delete)]
        );
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(launcher.query, "with delete");
        });

        type_query(&launcher, "without delete", cx);
        cx.simulate_keystrokes("cmd-backspace");
        assert!(executed(&backend).is_empty());
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
    }

    /// The app binds every key once, in the keymap step.
    fn bind_keys_as_the_app_starts(cx: &mut TestAppContext) {
        cx.update(crate::keymap::init);
    }

    #[gpui::test]
    fn cmd_backspace_runs_the_delete_slot_with_the_keys_bound_as_the_app_starts(
        cx: &mut TestAppContext,
    ) {
        bind_keys_as_the_app_starts(cx);
        let backend = backend(entries(&[("with delete", &[ActionSlot::Delete])]));
        let (launcher, cx) = launcher(backend.clone(), cx);

        type_query(&launcher, "with delete", cx);
        cx.simulate_keystrokes("cmd-backspace");
        assert_eq!(
            executed(&backend),
            [("with delete".to_owned(), ActionSlot::Delete)]
        );
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(launcher.query, "with delete");
        });
    }

    #[gpui::test]
    fn cmd_backspace_clears_the_query_without_a_delete_slot_with_the_keys_bound_as_the_app_starts(
        cx: &mut TestAppContext,
    ) {
        bind_keys_as_the_app_starts(cx);
        let backend = backend(entries(&[("without delete", &[])]));
        let (launcher, cx) = launcher(backend.clone(), cx);

        type_query(&launcher, "without delete", cx);
        cx.simulate_keystrokes("cmd-backspace");
        assert!(executed(&backend).is_empty());
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
    }

    /// A view's grid fits its columns to the list's width before a frame
    /// measured it, which the card's width is.
    #[test]
    fn a_views_list_is_as_wide_as_the_card() {
        assert_eq!(crate::shared::gadget_view::LIST_WIDTH, CARD_WIDTH);
    }

    /// The text field's keys are one entry of the key table, shared by
    /// every window with a field.
    #[test]
    fn the_launcher_binds_no_text_field_key_itself() {
        let text_actions: Vec<&str> = bindings()
            .iter()
            .map(|binding| binding.action().name())
            .filter(|name| name.starts_with("text::"))
            .collect();
        assert!(text_actions.is_empty(), "{text_actions:?}");
    }

    /// An entry as the real catalog sends it: `source` is the gadget that
    /// owns it.
    fn catalog_entry(index: usize, source: &str, id: &str) -> SourcedEntry {
        SourcedEntry {
            source: source.into(),
            ..entry(index, id, &[ActionSlot::Primary])
        }
    }

    #[gpui::test]
    fn the_developer_tools_entry_is_hidden_while_the_dev_console_is_off(cx: &mut TestAppContext) {
        use crate::test_support::settings::FakeSettings;

        let entries = || {
            vec![
                catalog_entry(0, DEVELOPER_TOOLS_SOURCE, "settings"),
                catalog_entry(1, DEVELOPER_TOOLS_SOURCE, DEVELOPER_TOOLS_ID),
            ]
        };
        let titles = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
            launcher.read_with(cx, |launcher, _| {
                launcher
                    .results
                    .entries()
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect::<Vec<_>>()
            })
        };

        let off = backend(entries());
        let (launcher_off, cx) = launcher_with_settings(
            off,
            FakeSettings::new([("devConsole.enabled", serde_json::json!(false))]),
            cx,
        );
        type_query(&launcher_off, "s", cx);
        assert_eq!(titles(&launcher_off, cx), ["settings"]);
    }

    #[gpui::test]
    fn the_developer_tools_entry_is_listed_while_the_dev_console_is_on(cx: &mut TestAppContext) {
        use crate::test_support::settings::FakeSettings;

        let entries = vec![
            catalog_entry(0, DEVELOPER_TOOLS_SOURCE, "settings"),
            catalog_entry(1, DEVELOPER_TOOLS_SOURCE, DEVELOPER_TOOLS_ID),
        ];
        let (launcher, cx) = launcher_with_settings(
            backend(entries),
            FakeSettings::new([("devConsole.enabled", serde_json::json!(true))]),
            cx,
        );
        type_query(&launcher, "s", cx);
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.results.len(), 2));
    }

    #[gpui::test]
    fn a_gadget_entry_that_happens_to_be_named_devtools_is_kept(cx: &mut TestAppContext) {
        let entries = vec![catalog_entry(0, "some-gadget", DEVELOPER_TOOLS_ID)];
        let (launcher, cx) = launcher(backend(entries), cx);
        type_query(&launcher, "d", cx);
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.results.len(), 1));
    }

    #[test]
    fn the_filtered_entry_is_the_one_the_core_ships() {
        use torchsnap_core::gadgets::{Gadget, Search, commands::BuiltInCommandsGadget};

        assert_eq!(BuiltInCommandsGadget.id(), DEVELOPER_TOOLS_SOURCE);
        let ids: Vec<String> = Search::entries(&BuiltInCommandsGadget)
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        assert!(ids.contains(&DEVELOPER_TOOLS_ID.to_owned()), "{ids:?}");
    }

    #[gpui::test]
    fn arrow_and_page_keys_move_the_selection(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..20).map(|index| format!("app{index:02}")).collect();
        let list: Vec<(&str, &[ActionSlot])> = titles
            .iter()
            .map(|title| (title.as_str(), &[][..]))
            .collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("down down");
        assert_eq!(selected(&launcher, cx), 2);
        cx.simulate_keystrokes("up");
        assert_eq!(selected(&launcher, cx), 1);
        cx.simulate_keystrokes("pagedown");
        assert_eq!(selected(&launcher, cx), 9);
        cx.simulate_keystrokes("pageup pageup");
        assert_eq!(selected(&launcher, cx), 0);
    }

    #[gpui::test]
    fn escape_clears_the_query_first(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("escape");
        launcher.read_with(cx, |launcher, cx| {
            assert_eq!(launcher.query, "");
            assert_eq!(launcher.input.read(cx).text(), "");
            assert!(launcher.results.is_empty());
        });
    }

    #[test]
    fn the_rows_sit_in_a_labelled_list_box() {
        assert_eq!(
            results_accessible(),
            Accessible::labelled(Role::ListBox, "Results")
        );
    }

    #[gpui::test]
    fn tab_and_shift_tab_keep_the_focus_on_the_query_field(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "app", cx);
        let on_the_query = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
            launcher.update_in(cx, |launcher, window, cx| {
                launcher.input.focus_handle(cx).is_focused(window)
            })
        };
        assert!(on_the_query(&launcher, cx), "the field starts focused");

        cx.simulate_keystrokes("tab");
        assert!(on_the_query(&launcher, cx), "tab left the field");
        cx.simulate_keystrokes("shift-tab");
        assert!(on_the_query(&launcher, cx), "shift-tab left the field");
    }

    #[gpui::test]
    fn the_query_field_shows_no_focus_ring_while_the_person_types(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "app", cx);
        cx.simulate_keystrokes("a");
        assert!(
            torchsnap_ui::test_support::ring::ring_quad(cx).is_none(),
            "the field always holds focus, so a ring would stay painted"
        );
    }

    #[gpui::test]
    fn escape_on_an_empty_query_dismisses_the_launcher(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        let launcher = handle.root(&mut window).expect("the root view");
        type_query(&launcher, "alpha", &mut window);

        window.simulate_keystrokes("escape");
        assert!(
            cx.update(|cx| session::is_visible(cx)),
            "the first escape only clears the query"
        );
        window.simulate_keystrokes("escape");
        window.run_until_parked();
        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn an_action_error_shows_until_the_next_key(cx: &mut TestAppContext) {
        let backend = backend(entries(&[
            ("failing", &[ActionSlot::Primary]),
            ("other", &[ActionSlot::Primary]),
        ]));
        let (launcher, cx) = launcher(backend, cx);
        type_query(&launcher, "i", cx);

        cx.simulate_keystrokes("enter");
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(
                launcher.footer_line,
                Some(FooterLine::error("failing failed: boom"))
            );
        });
        cx.simulate_keystrokes("down");
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.footer_line, None));
    }

    #[gpui::test]
    fn a_lone_modifier_keeps_the_action_error(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("failing", &[ActionSlot::Primary])]));
        let (launcher, cx) = launcher(backend, cx);
        type_query(&launcher, "i", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        // Pressing and releasing Shift, Cmd, Alt or Ctrl alone.
        for modifiers in [
            gpui::Modifiers::shift(),
            gpui::Modifiers::command(),
            gpui::Modifiers::alt(),
            gpui::Modifiers::control(),
        ] {
            cx.simulate_modifiers_change(modifiers);
            cx.simulate_modifiers_change(gpui::Modifiers::none());
        }
        launcher.read_with(cx, |launcher, _| assert!(launcher.footer_line.is_some()));

        cx.simulate_keystrokes("down");
        launcher.read_with(cx, |launcher, _| assert!(launcher.footer_line.is_none()));
    }

    #[gpui::test]
    fn an_entry_that_asks_for_a_view_opens_it_and_says_so_when_it_cannot(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("view of things", &[ActionSlot::Primary])]));
        let (launcher, cx) = launcher(backend, cx);
        type_query(&launcher, "view", cx);

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(
                launcher.footer_text().as_deref(),
                Some("test: the view could not open")
            );
        });
    }

    /// The centre of result row `index`, a little right of the card's left
    /// edge.
    fn row_point(index: usize) -> gpui::Point<gpui::Pixels> {
        let top = CARD_TOP_OFFSET + SearchRow::HEIGHT + 1.0 + index as f32 * ListRow::HEIGHT;
        gpui::point(px(SHADOW_PADDING + 100.), px(top + ListRow::HEIGHT / 2.0))
    }

    #[gpui::test]
    fn the_pointer_selects_the_row_it_arrives_on_and_no_key_is_undone(cx: &mut TestAppContext) {
        let titles = ["row a", "row b", "row c"];
        let list: Vec<(&str, &[ActionSlot])> =
            titles.iter().map(|title| (*title, &[][..])).collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        type_query(&launcher, "row", cx);
        let none = gpui::Modifiers::none();

        cx.simulate_mouse_move(row_point(2), None, none);
        assert_eq!(selected(&launcher, cx), 2);

        // The arrow key moves the selection off the row under the pointer;
        // a small move inside that row leaves it there.
        cx.simulate_keystrokes("up");
        assert_eq!(selected(&launcher, cx), 1);
        cx.simulate_mouse_move(row_point(2) + gpui::point(px(3.), px(2.)), None, none);
        assert_eq!(selected(&launcher, cx), 1);

        // Reaching another row selects it again.
        cx.simulate_mouse_move(row_point(0), None, none);
        assert_eq!(selected(&launcher, cx), 0);
    }

    // ---- card and window height ----

    /// The card with the search row alone.
    const SEARCH: f32 = 60.0;
    /// Mascot headroom above the card, the shadow pad below it.
    const HEADROOM_AND_PAD: f32 = CARD_TOP_OFFSET + 64.0;
    /// The divider under the search row and one 56 px row.
    const DIVIDER: f32 = 1.0;
    const ROW: f32 = 56.0;
    /// A footer of one line.
    const FOOTER: f32 = 41.0;
    /// The room the window reserves for the footer: two lines.
    const FOOTER_ROOM: f32 = LauncherFooter::MAX_HEIGHT;

    // ---- gadget notice ----

    const NOTICE: f32 = LauncherNotice::HEIGHT;

    /// A launcher whose gadgets model starts with `failures`, over
    /// gadgets named Clipboard and App Launcher.
    fn launcher_with_failures<'a>(
        failures: &[(&'static str, &'static str)],
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::gadgets::FakeGadgets>,
        &'a mut VisualTestContext,
    ) {
        launcher_with_problems(failures, Vec::new(), cx)
    }

    /// Like `launcher_with_failures`, with gadgets the loader skipped.
    fn launcher_with_problems<'a>(
        failures: &[(&'static str, &'static str)],
        load_failures: Vec<torchsnap_core::gadget_host::LoadFailure>,
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::gadgets::FakeGadgets>,
        &'a mut VisualTestContext,
    ) {
        launcher_with_recovery(None, failures, load_failures, cx)
    }

    /// Like `launcher_with_problems`, with a damaged `settings.json` that
    /// was moved to `recovery` at start.
    fn launcher_with_recovery<'a>(
        recovery: Option<PathBuf>,
        failures: &[(&'static str, &'static str)],
        load_failures: Vec<torchsnap_core::gadget_host::LoadFailure>,
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::gadgets::FakeGadgets>,
        &'a mut VisualTestContext,
    ) {
        launcher_with_store(
            crate::test_support::settings::FakeSettings::new([]),
            settings_model,
            recovery,
            failures,
            load_failures,
            cx,
        )
    }

    /// Like `launcher_with_recovery`, over the settings model that
    /// `make_settings` builds on `store`.
    fn launcher_with_store<'a>(
        store: Arc<crate::test_support::settings::FakeSettings>,
        make_settings: MakeSettings,
        recovery: Option<PathBuf>,
        failures: &[(&'static str, &'static str)],
        load_failures: Vec<torchsnap_core::gadget_host::LoadFailure>,
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::gadgets::FakeGadgets>,
        &'a mut VisualTestContext,
    ) {
        use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
        let fake = FakeGadgets::new(vec![
            native("clipboard-manager", "Clipboard"),
            native("app-launcher", "App Launcher"),
        ]);
        fake.set_failures(failures.iter().copied());
        fake.set_load_failures(load_failures);
        let backend = backend(entries(&[("one", &[])]));
        let handle = fake.clone();
        cx.update(|cx| {
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            if let Some(moved_to) = recovery {
                launcher_session.update(cx, |session, cx| {
                    session.set_settings_recovery(moved_to, cx);
                });
            }
            let settings = make_settings(store, cx);
            crate::models::reset_dismissal_on_save(&settings, &launcher_session, cx);
            let gadgets = gadgets_model(handle, settings.clone(), cx);
            cx.set_global(
                LauncherWindow::new(
                    backend,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor()
                .with_gadgets(gadgets),
            );
        });
        let (launcher, cx) = cx.add_window_view(Launcher::new);
        cx.run_until_parked();
        (launcher, fake, cx)
    }

    fn notice(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
        launcher.read_with(cx, |launcher, _| launcher.notice.clone())
    }

    #[gpui::test]
    fn a_gadget_that_failed_to_start_is_named_in_a_notice_at_start(cx: &mut TestAppContext) {
        let (launcher, _, cx) = launcher_with_failures(&[("clipboard-manager", "broken")], cx);
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("Clipboard failed to start")
        );
        assert!(cx.debug_bounds("gadget-notice").is_some());
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn a_gadget_the_loader_skipped_is_named_with_its_reason(cx: &mut TestAppContext) {
        use crate::test_support::gadgets::load_failure;
        let (launcher, _, cx) = launcher_with_problems(
            &[],
            vec![load_failure("Weather", "manifest.toml is not valid")],
            cx,
        );
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("Weather could not be loaded: manifest.toml is not valid")
        );
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn skipped_gadgets_are_counted_alone_and_with_gadgets_that_failed_to_start(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure;
        let (launcher, _, cx) = launcher_with_problems(
            &[],
            vec![load_failure("Weather", "a"), load_failure("Notes", "b")],
            cx,
        );
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets could not be loaded")
        );

        let (launcher, _, cx) = launcher_with_problems(
            &[("clipboard-manager", "broken")],
            vec![load_failure("Weather", "a")],
            cx,
        );
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets failed to start or load")
        );
    }

    #[gpui::test]
    fn dismissing_hides_a_skipped_gadget_until_another_one_is_skipped(cx: &mut TestAppContext) {
        use crate::test_support::gadgets::load_failure;
        let (launcher, fake, cx) =
            launcher_with_problems(&[], vec![load_failure("Weather", "a")], cx);
        let dismiss = cx
            .debug_bounds("gadget-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        assert_eq!(notice(&launcher, cx), None);

        fake.set_load_failures(vec![
            load_failure("Weather", "a"),
            load_failure("Notes", "b"),
        ]);
        fake.announce(crate::ports::gadgets::GadgetsChange::Resync);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("Notes could not be loaded: b")
        );
    }

    // ---- settings recovery notice ----

    const MOVED: &str = "/data/settings.json.broken-20261117-101500";

    fn recovered(cx: &mut TestAppContext) -> (Entity<Launcher>, &mut VisualTestContext) {
        let (launcher, _, cx) =
            launcher_with_recovery(Some(PathBuf::from(MOVED)), &[], Vec::new(), cx);
        (launcher, cx)
    }

    fn session_recovery(cx: &mut VisualTestContext) -> Option<PathBuf> {
        cx.update(|_, cx| {
            session::session(cx)
                .session
                .read(cx)
                .settings_recovery()
                .map(Path::to_owned)
        })
    }

    #[gpui::test]
    fn a_recovered_settings_file_is_named_in_a_notice_with_the_file_one_click_away(
        cx: &mut TestAppContext,
    ) {
        let (launcher, cx) = recovered(cx);

        assert!(cx.debug_bounds("settings-notice").is_some());
        assert!(cx.debug_bounds("settings-notice-open").is_some());
        assert!(cx.debug_bounds("settings-notice-dismiss").is_some());
        assert!(cx.debug_bounds("gadget-notice").is_none());
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(launcher.recovery.as_deref(), Some(Path::new(MOVED)));
        });
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn show_file_reveals_the_moved_file(cx: &mut TestAppContext) {
        let (_launcher, cx) = recovered(cx);
        let fake = torchsnap_platform::fake::Fake::new();
        cx.update(|_, cx| {
            cx.set_global(AppState::new(fake.platform()));
            cx.set_global(crate::models::login_item::PoolOverride::test_executor());
        });

        let open = cx
            .debug_bounds("settings-notice-open")
            .expect("the button is drawn");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert_eq!(fake.calls(), [format!("Opener::reveal_path {MOVED}")]);
    }

    /// The recovery notice over a platform whose opener is `opener`, on
    /// core's blocking pool.
    fn show_file_with(
        opener: Arc<dyn torchsnap_platform::Opener>,
        cx: &mut TestAppContext,
    ) -> &mut VisualTestContext {
        let (_launcher, cx) = recovered(cx);
        let mut platform = torchsnap_platform::fake::Fake::new().platform();
        platform.opener = opener;
        cx.update(|_, cx| cx.set_global(AppState::new(platform)));
        let open = cx
            .debug_bounds("settings-notice-open")
            .expect("the button is drawn");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx
    }

    #[gpui::test]
    async fn show_file_hands_the_path_to_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
        use crate::test_support::probe_opener::ProbeOpener;
        use futures::StreamExt as _;
        cx.executor().allow_parking();
        let (probe, mut seen) = ProbeOpener::new(false);

        let cx = show_file_with(probe, cx);
        let thread = seen.next().await.expect("the opener ran");
        cx.run_until_parked();

        assert_ne!(thread, std::thread::current().id());
    }

    #[gpui::test]
    async fn a_panicking_opener_leaves_the_launcher_usable(cx: &mut TestAppContext) {
        use crate::test_support::probe_opener::ProbeOpener;
        use futures::StreamExt as _;
        cx.executor().allow_parking();
        let (probe, mut seen) = ProbeOpener::new(true);

        let cx = show_file_with(probe, cx);
        seen.next().await.expect("the opener ran");
        cx.run_until_parked();

        assert!(cx.debug_bounds("settings-notice").is_some());
    }

    // ---- save failure notice ----

    /// A change of a setting that the store cannot save, with its drain
    /// run.
    fn change_a_setting(value: bool, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let settings = session::session(cx).settings.clone();
            settings.update(cx, |settings, cx| {
                settings.set_raw("frecency.enabled", serde_json::json!(value), cx);
            });
        });
        cx.executor()
            .advance_clock(crate::models::settings::QUIET_PERIOD);
        cx.run_until_parked();
    }

    fn failing_launcher<'a>(
        recovery: Option<PathBuf>,
        failures: &[(&'static str, &'static str)],
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::settings::FakeSettings>,
        &'a mut VisualTestContext,
    ) {
        failing_launcher_on(settings_model, recovery, failures, cx)
    }

    /// [`failing_launcher`] with the settings model `make_settings` builds.
    fn failing_launcher_on<'a>(
        make_settings: MakeSettings,
        recovery: Option<PathBuf>,
        failures: &[(&'static str, &'static str)],
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<Launcher>,
        Arc<crate::test_support::settings::FakeSettings>,
        &'a mut VisualTestContext,
    ) {
        let store = crate::test_support::settings::FakeSettings::new([]);
        let handle = store.clone();
        let (launcher, _, cx) =
            launcher_with_store(store, make_settings, recovery, failures, Vec::new(), cx);
        (launcher, handle, cx)
    }

    fn shown_save(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<SaveState> {
        launcher.read_with(cx, |launcher, _| launcher.save_failure.clone())
    }

    /// Runs the settings writes the held model keeps and what follows.
    fn run_writes(cx: &mut VisualTestContext) {
        run_held_writes();
        cx.run_until_parked();
    }

    fn click_save_retry(cx: &mut VisualTestContext) {
        let retry = cx
            .debug_bounds("save-failure-notice-open")
            .expect("the button is drawn");
        cx.simulate_click(retry.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_retry_that_fails_again_shows_while_it_runs_and_alerts_again(cx: &mut TestAppContext) {
        let (launcher, store, cx) = failing_launcher_on(settings_model_held, None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        run_writes(cx);
        let failed = shown_save(&launcher, cx).expect("the notice shows");
        assert!(!failed.retrying);

        click_save_retry(cx);
        let running = shown_save(&launcher, cx).expect("the notice stays");
        assert!(running.retrying, "the notice says that the Retry runs");
        assert!(cx.debug_bounds("save-failure-notice").is_some());
        // The Retry button is disabled while its attempt runs.
        click_save_retry(cx);
        run_writes(cx);

        let again = shown_save(&launcher, cx).expect("the notice shows");
        assert!(!again.retrying);
        assert_eq!(
            again.failure.map(|error| error.to_string()),
            failed.failure.as_ref().map(ToString::to_string)
        );
        assert_eq!(
            again.alerts,
            failed.alerts + 1,
            "the line is a new alert, which is announced"
        );
        assert_eq!(
            store.writes().len(),
            2,
            "the disabled Retry started nothing"
        );
    }

    fn shown_alerts(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u64 {
        shown_save(launcher, cx).expect("the notice shows").alerts
    }

    #[gpui::test]
    fn an_ordinary_change_that_fails_again_after_the_interval_alerts_again(
        cx: &mut TestAppContext,
    ) {
        let (launcher, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        let failed = shown_alerts(&launcher, cx);

        cx.executor()
            .advance_clock(crate::models::settings::REALERT_AFTER);
        change_a_setting(true, cx);

        assert_eq!(
            shown_alerts(&launcher, cx),
            failed + 1,
            "the line is a new alert, which is announced"
        );
    }

    #[gpui::test]
    fn changes_that_fail_again_within_the_interval_do_not_alert_again(cx: &mut TestAppContext) {
        let (launcher, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        let failed = shown_alerts(&launcher, cx);

        for value in [true, false] {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(10));
            change_a_setting(value, cx);
            assert_eq!(shown_alerts(&launcher, cx), failed, "set to {value}");
        }
    }

    #[gpui::test]
    fn settings_that_could_not_be_saved_are_named_in_a_notice(cx: &mut TestAppContext) {
        let (launcher, store, cx) = failing_launcher(None, &[], cx);
        assert!(cx.debug_bounds("save-failure-notice").is_none());
        store.fail_saves();

        change_a_setting(false, cx);

        assert!(cx.debug_bounds("save-failure-notice").is_some());
        assert!(cx.debug_bounds("save-failure-notice-open").is_some());
        assert!(cx.debug_bounds("save-failure-notice-dismiss").is_some());
        launcher.read_with(cx, |launcher, _| {
            let shown = launcher
                .save_failure
                .as_ref()
                .and_then(|save| save.failure.as_ref())
                .expect("the failure shows");
            assert_eq!(shown.to_string(), "Could not save the settings: disk full");
        });
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn the_save_failure_comes_before_the_notice_of_failed_gadgets(cx: &mut TestAppContext) {
        let (_, store, cx) = failing_launcher(None, &[("clipboard-manager", "broken")], cx);
        assert!(cx.debug_bounds("gadget-notice").is_some());
        store.fail_saves();

        change_a_setting(false, cx);

        assert!(cx.debug_bounds("save-failure-notice").is_some());
        assert!(cx.debug_bounds("gadget-notice").is_none());
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn the_recovery_notice_comes_before_the_save_failure(cx: &mut TestAppContext) {
        let (_, store, cx) =
            failing_launcher(Some(PathBuf::from("/data/settings.json.broken")), &[], cx);
        store.fail_saves();

        change_a_setting(false, cx);

        assert!(cx.debug_bounds("settings-notice").is_some());
        assert!(cx.debug_bounds("save-failure-notice").is_none());
    }

    #[gpui::test]
    fn the_notice_goes_when_a_save_succeeds(cx: &mut TestAppContext) {
        let (launcher, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        store.heal_saves();

        change_a_setting(true, cx);

        assert!(cx.debug_bounds("save-failure-notice").is_none());
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.save_failure, None));
        assert_height(drawn_card_height(cx), SEARCH);
    }

    #[gpui::test]
    fn retry_saves_again_and_the_notice_goes(cx: &mut TestAppContext) {
        let (_, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        store.heal_saves();

        let retry = cx
            .debug_bounds("save-failure-notice-open")
            .expect("the button is drawn");
        cx.simulate_click(retry.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert!(cx.debug_bounds("save-failure-notice").is_none());
    }

    #[gpui::test]
    fn a_dismissed_save_failure_stays_gone_in_a_new_window_and_after_another_failure(
        cx: &mut TestAppContext,
    ) {
        let (launcher, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        let dismiss = cx
            .debug_bounds("save-failure-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("save-failure-notice").is_none());
        assert_height(drawn_card_height(cx), SEARCH);
        drop(launcher);

        // The window is built again on every show, and a second failed
        // save does not bring the notice back.
        let (again, _) = cx.add_window_view(Launcher::new);
        cx.run_until_parked();
        change_a_setting(true, cx);
        again.read_with(cx, |launcher, _| assert_eq!(launcher.save_failure, None));
    }

    #[gpui::test]
    fn a_failure_after_a_successful_save_shows_again_although_the_last_was_dismissed(
        cx: &mut TestAppContext,
    ) {
        let (_, store, cx) = failing_launcher(None, &[], cx);
        store.fail_saves();
        change_a_setting(false, cx);
        let dismiss = cx
            .debug_bounds("save-failure-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("save-failure-notice").is_none());

        store.heal_saves();
        change_a_setting(true, cx);
        store.fail_saves();
        change_a_setting(false, cx);

        assert!(cx.debug_bounds("save-failure-notice").is_some());
    }

    #[gpui::test]
    fn dismissing_the_recovery_notice_removes_it_for_good(cx: &mut TestAppContext) {
        let (launcher, cx) = recovered(cx);
        let dismiss = cx
            .debug_bounds("settings-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert!(cx.debug_bounds("settings-notice").is_none());
        assert_eq!(session_recovery(cx), None);
        assert_height(drawn_card_height(cx), SEARCH);
        drop(launcher);

        // The window is built again on every show; the notice stays gone.
        let (again, _) = cx.add_window_view(Launcher::new);
        cx.run_until_parked();
        again.read_with(cx, |launcher, _| assert_eq!(launcher.recovery, None));
    }

    #[gpui::test]
    fn the_recovery_notice_comes_back_with_each_window_until_it_is_dismissed(
        cx: &mut TestAppContext,
    ) {
        let (launcher, cx) = recovered(cx);
        drop(launcher);

        let (again, _) = cx.add_window_view(Launcher::new);
        cx.run_until_parked();

        again.read_with(cx, |launcher, _| {
            assert_eq!(launcher.recovery.as_deref(), Some(Path::new(MOVED)));
        });
    }

    #[gpui::test]
    fn the_recovery_comes_before_a_gadget_notice_and_the_gadget_notice_follows_it(
        cx: &mut TestAppContext,
    ) {
        let (launcher, _, cx) = launcher_with_recovery(
            Some(PathBuf::from(MOVED)),
            &[("clipboard-manager", "broken")],
            Vec::new(),
            cx,
        );

        assert!(cx.debug_bounds("settings-notice").is_some());
        assert!(cx.debug_bounds("gadget-notice").is_none(), "one at a time");
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);

        let dismiss = cx
            .debug_bounds("settings-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert!(cx.debug_bounds("settings-notice").is_none());
        assert!(cx.debug_bounds("gadget-notice").is_some());
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("Clipboard failed to start")
        );
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);
    }

    #[gpui::test]
    fn a_dismissed_gadget_notice_stays_dismissed_when_the_window_is_built_again(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure;
        let (launcher, _, cx) = launcher_with_problems(&[], vec![load_failure("Weather", "a")], cx);
        let dismiss = cx
            .debug_bounds("gadget-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(notice(&launcher, cx), None);
        drop(launcher);

        // Hiding removes the window and showing builds a new one.
        let (again, _) = cx.add_window_view(Launcher::new);
        cx.run_until_parked();

        assert_eq!(notice(&again, cx), None);
    }

    #[gpui::test]
    fn several_failed_gadgets_are_counted(cx: &mut TestAppContext) {
        let (launcher, _, cx) =
            launcher_with_failures(&[("clipboard-manager", "a"), ("app-launcher", "b")], cx);
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets failed to start")
        );
    }

    #[gpui::test]
    fn a_crashed_gadget_is_named_in_a_notice_until_it_is_turned_on_again(cx: &mut TestAppContext) {
        let (launcher, fake, cx) = launcher_with_failures(&[], cx);
        fake.set_crashes([("app-launcher", "wasm trap")]);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("App Launcher crashed and was turned off")
        );
        assert_height(drawn_card_height(cx), SEARCH + NOTICE);

        fake.set_crashes([]);
        cx.run_until_parked();
        assert_eq!(notice(&launcher, cx), None);
    }

    #[gpui::test]
    fn several_crashed_gadgets_are_counted_and_mixed_with_other_problems(cx: &mut TestAppContext) {
        use crate::test_support::gadgets::load_failure;
        let (launcher, fake, cx) = launcher_with_failures(&[], cx);
        fake.set_crashes([("app-launcher", "a"), ("clipboard-manager", "b")]);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets crashed and were turned off")
        );

        fake.set_crashes([("app-launcher", "a")]);
        fake.set_failures([("clipboard-manager", "broken")]);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets have a problem")
        );

        fake.set_failures([]);
        fake.set_load_failures(vec![load_failure("Weather", "a")]);
        fake.announce(crate::ports::gadgets::GadgetsChange::Resync);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("2 gadgets have a problem")
        );
    }

    #[gpui::test]
    fn a_dismissed_crash_notice_shows_again_when_the_gadget_crashes_anew(cx: &mut TestAppContext) {
        let (launcher, fake, cx) = launcher_with_failures(&[], cx);
        fake.set_crashes([("app-launcher", "wasm trap")]);
        cx.run_until_parked();
        let dismiss = cx
            .debug_bounds("gadget-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        assert_eq!(notice(&launcher, cx), None);

        // Turned on again, then crashed again.
        fake.set_crashes([]);
        cx.run_until_parked();
        fake.set_crashes([("app-launcher", "wasm trap")]);
        cx.run_until_parked();

        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("App Launcher crashed and was turned off")
        );
    }

    #[gpui::test]
    fn dismissing_a_start_failure_does_not_hide_a_crash_of_the_same_gadget(
        cx: &mut TestAppContext,
    ) {
        let (launcher, fake, cx) = launcher_with_failures(&[("app-launcher", "broken")], cx);
        let dismiss = cx
            .debug_bounds("gadget-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        assert_eq!(notice(&launcher, cx), None);

        fake.set_crashes([("app-launcher", "wasm trap")]);
        cx.run_until_parked();

        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("App Launcher crashed and was turned off")
        );
    }

    #[gpui::test]
    fn without_failures_there_is_no_notice(cx: &mut TestAppContext) {
        let (launcher, _, cx) = launcher_with_failures(&[], cx);
        assert_eq!(notice(&launcher, cx), None);
        assert!(cx.debug_bounds("gadget-notice").is_none());
        assert_height(drawn_card_height(cx), SEARCH);
    }

    #[gpui::test]
    fn a_failure_after_start_shows_and_its_fix_hides_the_notice(cx: &mut TestAppContext) {
        let (launcher, fake, cx) = launcher_with_failures(&[], cx);
        fake.set_failures([("app-launcher", "broken")]);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("App Launcher failed to start")
        );
        fake.set_failures([]);
        cx.run_until_parked();
        assert_eq!(notice(&launcher, cx), None);
    }

    #[gpui::test]
    fn the_notice_sits_above_the_results(cx: &mut TestAppContext) {
        let (launcher, _, cx) = launcher_with_failures(&[("clipboard-manager", "broken")], cx);
        type_query(&launcher, "one", cx);
        assert_height(drawn_card_height(cx), SEARCH + NOTICE + DIVIDER + ROW);
    }

    #[gpui::test]
    fn dismissing_hides_the_notice_until_another_gadget_fails(cx: &mut TestAppContext) {
        let (launcher, fake, cx) = launcher_with_failures(&[("clipboard-manager", "broken")], cx);
        let dismiss = cx
            .debug_bounds("gadget-notice-dismiss")
            .expect("the button is drawn");
        cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        assert_eq!(notice(&launcher, cx), None);
        assert_height(drawn_card_height(cx), SEARCH);

        // The same failure announced again stays dismissed.
        fake.set_failures([("clipboard-manager", "still broken")]);
        cx.run_until_parked();
        assert_eq!(notice(&launcher, cx), None);

        fake.set_failures([("clipboard-manager", "broken"), ("app-launcher", "b")]);
        cx.run_until_parked();
        assert_eq!(
            notice(&launcher, cx).as_deref(),
            Some("App Launcher failed to start")
        );
    }

    #[gpui::test]
    fn the_button_opens_the_gadgets_settings_page(cx: &mut TestAppContext) {
        let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = opened.clone();
        cx.update(|cx| {
            registry::register_opener(
                crate::shell::spec::WindowId::Settings,
                move |request, _| {
                    record.borrow_mut().push(request);
                    Ok(())
                },
                cx,
            );
        });
        let (_launcher, _, cx) = launcher_with_failures(&[("clipboard-manager", "broken")], cx);
        let open = cx
            .debug_bounds("gadget-notice-open")
            .expect("the button is drawn");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        assert_eq!(
            *opened.borrow(),
            [OpenRequest::Settings {
                section: Some("gadgets".to_owned())
            }]
        );
    }

    /// Answers like `TestBackend`, in two batches as two gadgets do: the
    /// entries at even indices from one source, the rest from another.
    struct TwoGadgetBackend(Vec<SourcedEntry>);

    impl LauncherPort for TwoGadgetBackend {
        fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
            for (source, parity) in [("first", 0), ("second", 1)] {
                let entries = self
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(index, entry)| {
                        index % 2 == parity && !query.is_empty() && entry.title.contains(&query)
                    })
                    .map(|(_, entry)| entry.clone())
                    .collect();
                sink(SearchMessage::Results {
                    source: source.into(),
                    entries,
                });
            }
            sink(SearchMessage::Done);
            SearchHandle::new(|| {})
        }

        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            Ok(PostAction::KeepOpen)
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            Ok(PostAction::KeepOpen)
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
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

    /// Typing "orbstack" in the real app changes the row count with
    /// almost every letter, and with two gadgets answering, twice within
    /// one key. A window that resizes on each change jumps on macOS, as
    /// AppKit keeps a resized window's bottom edge, so the window keeps
    /// one size while the query changes.
    #[gpui::test]
    fn typing_never_resizes_the_window(cx: &mut TestAppContext) {
        let titles = [
            "orbstack", "orbit", "orbital", "order", "organ", "origin", "ore", "orange", "oak",
            "oslo", "opal", "olive",
        ];
        let entries: Vec<SourcedEntry> = titles
            .iter()
            .enumerate()
            .map(|(index, title)| entry(index, title, &[ActionSlot::Primary]))
            .collect();
        let (launcher, cx) = cx.add_window_view(|window, cx| {
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    Arc::new(TwoGadgetBackend(entries)),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
            Launcher::new(window, cx)
        });
        cx.run_until_parked();

        // Registered after the launcher's own observer, so it sees the
        // window as that observer left it after each notify.
        let sizes = Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = sizes.clone();
        let _recording = cx.update(|window, cx| {
            let handle = window.window_handle();
            cx.observe(&launcher, move |_, cx| {
                let size = handle
                    .update(cx, |_, window, _| window.bounds().size)
                    .expect("the window is open");
                record.borrow_mut().push(size);
            })
        });
        let start = cx.update(|window, _| window.bounds().size);

        let mut current = start;
        let mut changes_per_key = Vec::new();
        for length in 1..="orbstack".len() {
            sizes.borrow_mut().clear();
            type_query(&launcher, &"orbstack"[..length], cx);
            let changes = sizes
                .borrow()
                .iter()
                .filter(|size| std::mem::replace(&mut current, **size) != **size)
                .count();
            changes_per_key.push(changes);
        }
        let end = cx.update(|window, _| window.bounds().size);
        assert_eq!(
            (end, changes_per_key.iter().sum::<usize>()),
            (start, 0),
            "size changes per key: {changes_per_key:?}"
        );
    }

    /// The card with a full page of eight rows and room for a two-line
    /// footer, 562 points, which makes a window of 807.9 points.
    const FULL_CARD: f32 = SEARCH + DIVIDER + 8.0 * ROW + FOOTER_ROOM;

    fn window_height_of(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
        launcher.read_with(cx, |launcher, _| launcher.window_height())
    }

    #[gpui::test]
    fn the_card_follows_the_results_inside_a_window_of_one_height(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
        let mut list: Vec<(&str, &[ActionSlot])> = vec![
            ("bare one", &[]),
            ("bare two", &[]),
            ("bare three", &[ActionSlot::Copy]),
        ];
        list.extend(titles.iter().map(|title| (title.as_str(), &[][..])));
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        cx.run_until_parked();
        let window = HEADROOM_AND_PAD + FULL_CARD;
        assert_height(drawn_card_height(cx), SEARCH);
        assert_height(window_height_of(&launcher, cx), window);

        // Three rows; the selected first entry has no actions, no footer.
        type_query(&launcher, "bare", cx);
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 3.0 * ROW);
        assert_height(window_height_of(&launcher, cx), window);

        // Selecting the entry with a copy slot adds the footer.
        cx.simulate_keystrokes("down down");
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 3.0 * ROW + FOOTER);
        assert_height(window_height_of(&launcher, cx), window);

        // Twelve matches show eight rows.
        type_query(&launcher, "many", cx);
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 8.0 * ROW);
        assert_height(window_height_of(&launcher, cx), window);

        type_query(&launcher, "", cx);
        assert_height(drawn_card_height(cx), SEARCH);
        assert_height(window_height_of(&launcher, cx), window);
    }

    #[gpui::test]
    fn the_card_draws_at_the_top_of_the_window_whatever_its_height(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(
            backend(entries(&[
                ("app one", &[ActionSlot::Copy]),
                ("app two", &[]),
            ])),
            cx,
        );
        for (query, height) in [
            ("", SEARCH),
            ("app", SEARCH + DIVIDER + 2.0 * ROW + FOOTER),
            ("app two", SEARCH + DIVIDER + ROW),
        ] {
            type_query(&launcher, query, cx);
            assert_height(drawn_card_height(cx), height);
            let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
            // Layout rounds the 181.9 point offset to a whole pixel.
            assert_eq!(f32::from(card.origin.y), CARD_TOP_OFFSET.round());
        }
    }

    /// A footer whose hints wrap is as high as `MAX_HEIGHT`, and the card
    /// with it must not leave the window the launcher keeps for a whole
    /// show.
    #[gpui::test]
    fn a_wrapped_footer_stays_inside_the_window(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app one", &[])])), cx);
        let tallest_card = SEARCH + DIVIDER + 8.0 * ROW + LauncherFooter::MAX_HEIGHT;
        assert_height(
            window_height_of(&launcher, cx),
            HEADROOM_AND_PAD + tallest_card,
        );

        // 580 points leave room for 5 rows beside a one-line footer, and
        // for 4 beside the tallest one.
        let frame = place_on(&launcher, 580.0, cx);
        let rows = SEARCH + DIVIDER + 4.0 * ROW + LauncherFooter::MAX_HEIGHT;
        assert_height(frame.height as f32, HEADROOM_AND_PAD + rows);
    }

    #[gpui::test]
    fn the_placed_frame_does_not_follow_the_content(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(
            backend(entries(&[
                ("app one", &[ActionSlot::Copy]),
                ("app two", &[]),
            ])),
            cx,
        );
        let empty = place_on(&launcher, 1080.0, cx);
        assert_height(empty.height as f32, HEADROOM_AND_PAD + FULL_CARD);

        type_query(&launcher, "app", cx);
        assert_eq!(place_on(&launcher, 1080.0, cx), empty);
        cx.simulate_keystrokes("down");
        assert_eq!(place_on(&launcher, 1080.0, cx), empty);
    }

    #[gpui::test]
    fn a_notice_after_placement_takes_its_room_from_the_rows(cx: &mut TestAppContext) {
        let (launcher, fake, cx) = launcher_with_failures(&[], cx);
        // 620 points leave room for five rows, as below.
        let frame = place_on(&launcher, 620.0, cx);
        let frame_card = SEARCH + DIVIDER + 5.0 * ROW + FOOTER_ROOM;
        assert_height(frame.height as f32, HEADROOM_AND_PAD + frame_card);

        let full_page = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
            launcher.read_with(cx, |launcher, _| {
                (launcher.full_page_card_height(), launcher.window_height())
            })
        };
        fake.set_failures([("app-launcher", "broken")]);
        cx.run_until_parked();
        assert!(notice(&launcher, cx).is_some());
        let (card, window) = full_page(&launcher, cx);
        assert_height(card, SEARCH + NOTICE + DIVIDER + 4.0 * ROW + FOOTER_ROOM);
        assert!(
            card <= frame_card,
            "{card} exceeds the frame's {frame_card}"
        );
        assert_height(window, HEADROOM_AND_PAD + frame_card);

        fake.set_failures([]);
        cx.run_until_parked();
        let (card, window) = full_page(&launcher, cx);
        assert_height(card, frame_card);
        assert_height(window, HEADROOM_AND_PAD + frame_card);
    }

    /// Places the launcher on a work area `work_height` high, as the
    /// registry does before it shows the panel, and returns the frame.
    fn place_on(
        launcher: &Entity<Launcher>,
        work_height: f64,
        cx: &mut VisualTestContext,
    ) -> torchsnap_platform::Rect {
        use crate::shell::spec::WindowSpec;
        let area = torchsnap_platform::Rect::new(0.0, 0.0, 1440.0, work_height);
        launcher.update(cx, |launcher, _| launcher.place(area).expect("a frame"))
    }

    fn visible_rows(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Range<usize> {
        launcher.read_with(cx, |launcher, _| {
            launcher.list.visible(launcher.results.len())
        })
    }

    #[gpui::test]
    fn a_small_work_area_caps_the_rows_and_the_rest_scrolls(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
        let list: Vec<(&str, &[ActionSlot])> = titles
            .iter()
            .map(|title| (title.as_str(), &[][..]))
            .collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);

        // 620 points: 181.9 headroom and 16 margin leave room for 5 rows
        // next to the search row, the divider and a reserved footer.
        let frame = place_on(&launcher, 620.0, cx);
        type_query(&launcher, "many", cx);
        assert_eq!(visible_rows(&launcher, cx), 0..5);
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 5.0 * ROW);
        // The card, even with its footer, ends above the work area's
        // bottom margin.
        let full_card = SEARCH + DIVIDER + 5.0 * ROW + FOOTER_ROOM;
        assert_height(frame.height as f32, HEADROOM_AND_PAD + full_card);
        let card_bottom_above_area_bottom = frame.top() - f64::from(CARD_TOP_OFFSET + full_card);
        assert!(card_bottom_above_area_bottom >= placement::BOTTOM_MARGIN - 1e-6);

        // The rest is reachable: arrows scroll, page keys move by 5.
        cx.simulate_keystrokes("down down down down down");
        assert_eq!(selected(&launcher, cx), 5);
        assert_eq!(visible_rows(&launcher, cx), 1..6);
        cx.simulate_keystrokes("pagedown");
        assert_eq!(selected(&launcher, cx), 10);
        cx.simulate_keystrokes("pagedown");
        assert_eq!(selected(&launcher, cx), 11);
        assert_eq!(visible_rows(&launcher, cx), 7..12);
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 5.0 * ROW);
    }

    #[gpui::test]
    fn a_roomy_work_area_keeps_eight_rows(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
        let list: Vec<(&str, &[ActionSlot])> = titles
            .iter()
            .map(|title| (title.as_str(), &[][..]))
            .collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        place_on(&launcher, 1080.0, cx);
        type_query(&launcher, "many", cx);
        assert_eq!(visible_rows(&launcher, cx), 0..8);
    }

    #[gpui::test]
    fn a_work_area_below_one_row_still_shows_one(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("one", &[]), ("two", &[])])), cx);
        place_on(&launcher, 200.0, cx);
        type_query(&launcher, "o", cx);
        assert_eq!(visible_rows(&launcher, cx), 0..1);
    }

    #[gpui::test]
    fn a_shrinking_work_area_keeps_the_selection_in_view(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
        let list: Vec<(&str, &[ActionSlot])> = titles
            .iter()
            .map(|title| (title.as_str(), &[][..]))
            .collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        type_query(&launcher, "many", cx);
        cx.simulate_keystrokes("down down down down down down down");
        assert_eq!(visible_rows(&launcher, cx), 0..8);
        place_on(&launcher, 620.0, cx);
        launcher.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(selected(&launcher, cx), 7);
        assert_eq!(visible_rows(&launcher, cx), 3..8);
    }

    #[gpui::test]
    fn the_content_observer_does_not_notify_again(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[ActionSlot::Copy])])), cx);
        let notifications = Rc::new(Cell::new(0));
        let _counting = cx.update(|_, cx| {
            let notifications = notifications.clone();
            cx.observe(&launcher, move |_, _| {
                notifications.set(notifications.get() + 1)
            })
        });

        // One notify that changes the height (rows and footer appear).
        launcher.update(cx, |launcher, cx| {
            launcher.query = "app".into();
            launcher
                .results
                .apply_batch("test".into(), entries(&[("app", &[ActionSlot::Copy])]));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(notifications.get(), 1);
        assert_height(drawn_card_height(cx), SEARCH + DIVIDER + ROW + FOOTER);
    }

    // ---- mascot info overlay ----

    /// The longest alt text of the mascot set, 144 characters.
    pub(super) const LONG_ALT: &str = "Snappy in the yellow tracksuit -- those of you lucky \
        enough to still have your apps, launch them. The mouse clicks you've lost belong to it now.";

    fn show_mascot_info(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
        launcher.update(cx, |launcher, cx| {
            launcher
                .mascot_info
                .update(cx, |overlay, cx| overlay.show(LONG_ALT, cx))
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_mascot_info_covers_the_card_and_wraps_a_long_text(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[ActionSlot::Copy])])), cx);
        // `text-sm`: 14 px text on 20 px lines.
        let line = 20.0;
        for query in ["", "app"] {
            type_query(&launcher, query, cx);
            show_mascot_info(&launcher, cx);
            let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
            let overlay = cx
                .debug_bounds("mascot-info")
                .expect("the overlay is drawn");
            assert_eq!(overlay, card, "query {query:?}");

            // `px-8` keeps the text 32 px from the card's sides, and the
            // 144 characters need more than one line of the 616 px left.
            let text = cx
                .debug_bounds("mascot-info-text")
                .expect("the text is drawn");
            assert!(
                text.left() >= card.left() + px(32.) && text.right() <= card.right() - px(32.),
                "text {text:?} in card {card:?}"
            );
            let lines = f32::from(text.size.height) / line;
            assert!(
                lines >= 2.0 && lines.fract() == 0.0,
                "{lines} lines, query {query:?}"
            );
        }
    }

    #[gpui::test]
    fn a_click_on_the_search_row_under_the_mascot_info_closes_it(cx: &mut TestAppContext) {
        use crate::shared::launcher_parts::mascot_info_overlay::Phase;
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        show_mascot_info(&launcher, cx);
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        // The middle of the search field, the overlay above it.
        let field = gpui::point(card.center().x, card.top() + px(SEARCH / 2.0));
        cx.simulate_click(field, gpui::Modifiers::none());
        let phase = launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase());
        assert_eq!(phase, Phase::FadingOut);
    }

    // ---- icons ----

    #[gpui::test]
    fn icons_are_requested_on_a_change_and_not_by_render(cx: &mut TestAppContext) {
        let icon = EntryIcon::AssetIcon(PathBuf::from("app.png"));
        let mut with_icon = entry(0, "app", &[]);
        with_icon.icon = Some(icon.clone());
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        let key = cx.update(|window, _| IconKey::new(icon, icon_pixel_size(window)));

        // A row that arrives without a notify, then a draw: render shows
        // the icon as loading but does not ask for it.
        launcher.update(cx, |launcher, _| {
            launcher.results.apply_batch("test".into(), vec![with_icon]);
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            assert!(launcher.icons.peek(&key).is_none())
        });

        launcher.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            assert!(launcher.icons.peek(&key).is_some())
        });
    }

    #[gpui::test]
    fn a_data_url_icon_is_requested_like_an_asset_icon(cx: &mut TestAppContext) {
        let icon = EntryIcon::DataUrl("data:image/png;base64,AAAA".into());
        let mut with_icon = entry(0, "app", &[]);
        with_icon.icon = Some(icon.clone());
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        let key = cx.update(|window, _| IconKey::new(icon, icon_pixel_size(window)));

        launcher.update(cx, |launcher, cx| {
            launcher.results.apply_batch("test".into(), vec![with_icon]);
            cx.notify();
        });
        cx.run_until_parked();

        launcher.read_with(cx, |launcher, _| {
            assert!(launcher.icons.peek(&key).is_some())
        });
    }

    // ---- user stamps ----

    fn stamps(backend: &TestBackend) -> Vec<u64> {
        std::mem::take(
            &mut *backend
                .stamps
                .lock()
                .expect("no test thread panics while holding the lock"),
        )
    }

    fn interactions(cx: &mut TestAppContext) -> crate::interaction::InteractionCounter {
        cx.update(|cx| {
            cx.default_global::<crate::interaction::InteractionCounter>()
                .clone()
        })
    }

    #[gpui::test]
    fn an_action_runs_with_the_number_of_its_own_interaction(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("alpha", &[ActionSlot::Primary])]));
        let counter = interactions(cx);
        let (launcher, vcx) = launcher(backend.clone(), cx);
        type_query(&launcher, "a", vcx);
        let before = counter.current();

        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        let after = counter.current();
        assert_eq!(stamps(&backend), [after]);
        assert_eq!(after, before + 1, "the action is one interaction");
    }

    /// The job of an action runs when the executor is next parked, which
    /// a test keeps from happening until the user did something else.
    #[gpui::test]
    fn an_action_keeps_the_number_of_its_key_press_while_the_user_goes_on(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("alpha", &[ActionSlot::Primary])]));
        let counter = interactions(cx);
        let (launcher, vcx) = launcher(backend.clone(), cx);
        type_query(&launcher, "a", vcx);
        let before = counter.current();

        vcx.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("a key"), cx)
        });
        launcher.update_in(vcx, |launcher, window, cx| {
            launcher.set_query("al", window, cx)
        });
        vcx.run_until_parked();

        let recorded = stamps(&backend);
        assert_eq!(recorded, [before + 1], "the number of the press itself");
        assert!(
            recorded[0] < counter.current(),
            "the typing after the press took later numbers"
        );
    }

    #[gpui::test]
    fn typing_and_moving_the_selection_are_interactions(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("alpha", &[]), ("able", &[]), ("abbey", &[])]));
        let counter = interactions(cx);
        let (launcher, vcx) = launcher(backend, cx);
        let start = counter.current();

        type_query(&launcher, "a", vcx);
        let typed = counter.current();
        vcx.simulate_keystrokes("down");
        let moved = counter.current();
        vcx.simulate_mouse_move(row_point(2), None, gpui::Modifiers::none());
        let hovered = counter.current();

        assert!(typed > start, "a changed query is an interaction");
        assert!(moved > typed, "a moved selection is an interaction");
        assert!(
            hovered > moved,
            "a row the pointer selects is an interaction"
        );
    }

    // ---- effects of background calls ----

    fn apply_background(
        stamp: Option<torchsnap_core::gadgets::UserStamp>,
        effects: Vec<torchsnap_core::commands::types::Effect>,
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| gadget_effects::apply("calc", stamp, effects, cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_dismiss_with_the_stamp_of_the_latest_interaction_hides_the_launcher(
        cx: &mut TestAppContext,
    ) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let stamp = interactions(cx).bump();

        apply_background(
            Some(stamp),
            vec![torchsnap_core::commands::types::Effect::Dismiss],
            cx,
        );

        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_dismiss_after_a_later_interaction_leaves_the_launcher(cx: &mut TestAppContext) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let counter = interactions(cx);
        let stamp = counter.bump();
        counter.bump();

        apply_background(
            Some(stamp),
            vec![torchsnap_core::commands::types::Effect::Dismiss],
            cx,
        );

        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_dismiss_without_a_stamp_leaves_the_launcher(cx: &mut TestAppContext) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);

        apply_background(
            None,
            vec![torchsnap_core::commands::types::Effect::Dismiss],
            cx,
        );

        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn an_effect_a_background_call_cannot_have_is_dropped_with_the_rest_applied(
        cx: &mut TestAppContext,
    ) {
        use torchsnap_core::commands::types::Effect;
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let stamp = interactions(cx).bump();

        // The launcher honours a dismiss and a message of a background
        // call only; the others go, and the effects after them still run.
        apply_background(
            Some(stamp),
            vec![
                Effect::RerunQuery,
                Effect::SetQuery("typed".into()),
                Effect::ReportProblem("late".into()),
            ],
            cx,
        );

        assert!(cx.update(|cx| session::is_visible(cx)));
        let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
        assert_eq!(footer, None, "nothing of them reached the footer");

        apply_background(Some(stamp), vec![Effect::RerunQuery, Effect::Dismiss], cx);
        assert!(
            !cx.update(|cx| session::is_visible(cx)),
            "the dismiss after a dropped effect still applies"
        );
    }

    #[gpui::test]
    fn effects_for_a_hidden_launcher_do_nothing(cx: &mut TestAppContext) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(session::dismiss);
        cx.run_until_parked();
        let stamp = interactions(cx).bump();

        apply_background(
            Some(stamp),
            vec![
                torchsnap_core::commands::types::Effect::Dismiss,
                torchsnap_core::commands::types::Effect::ShowMessage("done".into()),
            ],
            cx,
        );

        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_launcher_shown_again_ignores_the_stamp_taken_before_it_was_hidden(
        cx: &mut TestAppContext,
    ) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let stamp = interactions(cx).bump();
        cx.update(session::dismiss);
        cx.run_until_parked();
        cx.update(session::show);
        cx.run_until_parked();

        apply_background(
            Some(stamp),
            vec![
                torchsnap_core::commands::types::Effect::Dismiss,
                torchsnap_core::commands::types::Effect::ShowMessage("late".into()),
            ],
            cx,
        );

        assert!(
            cx.update(|cx| session::is_visible(cx)),
            "the late dismiss must not close the reopened launcher"
        );
        let handle = cx.update(|cx| session::launcher_window(cx).expect("open"));
        let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
        assert_eq!(
            footer, None,
            "the late message must not reach the new footer"
        );
    }

    #[gpui::test]
    fn dismissing_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let counter = interactions(cx);
        let before = counter.current();

        cx.update(session::dismiss);

        assert!(counter.current() > before);
    }

    #[gpui::test]
    fn hiding_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
        let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let counter = interactions(cx);
        let before = counter.current();

        cx.update(session::hide);

        assert!(counter.current() > before);
    }

    #[gpui::test]
    fn showing_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
        let counter = interactions(cx);
        let (launcher, vcx) = launcher(backend(Vec::new()), cx);
        let before = counter.current();

        launcher.update_in(vcx, |launcher, window, cx| {
            launcher.prepare_show(window, cx)
        });

        assert!(counter.current() > before);
    }

    #[gpui::test]
    fn a_message_shows_in_the_footer_under_the_name_of_its_gadget(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(|cx| {
            let fake = crate::test_support::gadgets::FakeGadgets::new(vec![
                crate::test_support::gadgets::native("calc", "Calculator"),
            ]);
            let settings = test_settings(cx);
            let model = crate::test_support::gadgets::gadgets_model(fake, settings, cx);
            cx.global_mut::<LauncherWindow>().gadgets = Some(model);
        });
        cx.run_until_parked();

        let stamp = interactions(cx).bump();
        apply_background(
            Some(stamp),
            vec![torchsnap_core::commands::types::Effect::ShowMessage(
                "lookup failed".into(),
            )],
            cx,
        );

        let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
        assert_eq!(footer.as_deref(), Some("Calculator: lookup failed"));
    }

    #[gpui::test]
    fn a_message_without_a_live_stamp_never_reaches_the_footer(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let counter = interactions(cx);
        let stale = counter.bump();
        counter.bump();
        let message = || {
            vec![torchsnap_core::commands::types::Effect::ShowMessage(
                "late".into(),
            )]
        };

        apply_background(None, message(), cx);
        apply_background(Some(stale), message(), cx);

        let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
        assert_eq!(footer, None);
    }

    #[gpui::test]
    fn a_message_of_a_gadget_the_launcher_does_not_know_shows_under_its_id(
        cx: &mut TestAppContext,
    ) {
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);

        let stamp = interactions(cx).bump();
        apply_background(
            Some(stamp),
            vec![torchsnap_core::commands::types::Effect::ShowMessage(
                "lookup failed".into(),
            )],
            cx,
        );

        let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
        assert_eq!(footer.as_deref(), Some("calc: lookup failed"));
    }

    // ---- window life ----

    /// The launcher opened through the registry over the recording fake
    /// platform. The test platform has no key window of its own, so the
    /// launcher is made active as `show_without_activation` makes it.
    fn open_launcher(
        backend: Arc<TestBackend>,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<Launcher>, torchsnap_platform::fake::Fake) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    backend,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
            registry::register::<Launcher>(cx);
            registry::open(OpenRequest::Launcher, cx).expect("the launcher opens");
        });
        let handle = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
        cx.update(|cx| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .expect("the window exists");
        });
        cx.run_until_parked();
        (handle, fake)
    }

    #[gpui::test]
    fn opening_the_launcher_never_activates_the_app(cx: &mut TestAppContext) {
        let before = crate::shell::present::activations();
        let (_, fake) = open_launcher(backend(Vec::new()), cx);
        assert_eq!(crate::shell::present::activations(), before);
        let calls = fake.calls();
        assert!(calls.contains(&"NativeWindow::prepare_panel".to_owned()));
        assert!(calls.contains(&"NativeWindow::show_without_activation".to_owned()));
        assert!(!calls.iter().any(|call| call.contains("deactivate_app")));
    }

    #[gpui::test]
    fn the_launcher_unhides_the_app_right_before_it_is_ordered_front(cx: &mut TestAppContext) {
        let (_, fake) = open_launcher(backend(Vec::new()), cx);
        let calls = fake.calls();
        let shown = calls
            .iter()
            .position(|call| call == "NativeWindow::show_without_activation")
            .expect("the launcher is ordered front");
        assert_eq!(
            calls[shown - 1],
            "NativeWindow::unhide_app",
            "a hidden app would not show the panel: {calls:?}"
        );
    }

    #[gpui::test]
    fn losing_key_status_closes_the_launcher_through_the_registry(cx: &mut TestAppContext) {
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        assert!(cx.update(|cx| session::is_visible(cx)));

        // Another window taking key status takes it from the launcher.
        let other = cx.add_empty_window();
        other.update(|window, _| window.activate_window());
        cx.run_until_parked();

        assert!(!cx.update(|cx| session::is_visible(cx)));
        assert!(cx.update(|cx| session::launcher_window(cx)).is_none());
    }

    #[gpui::test]
    fn a_mouse_down_outside_the_card_dismisses_and_resets(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        let launcher = handle.root(&mut window).expect("the root view");
        type_query(&launcher, "alpha", &mut window);

        // The shadow padding to the left of the card is part of the window.
        window.simulate_mouse_down(
            gpui::point(px(10.), px(CARD_TOP_OFFSET + 10.)),
            MouseButton::Left,
            gpui::Modifiers::none(),
        );
        window.run_until_parked();

        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_mouse_down_inside_the_card_keeps_the_launcher_open(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        window.simulate_mouse_down(
            gpui::point(px(SHADOW_PADDING + 40.), px(CARD_TOP_OFFSET + 20.)),
            MouseButton::Left,
            gpui::Modifiers::none(),
        );
        window.run_until_parked();
        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    /// The window of `open_launcher` as a context that keys and mouse
    /// reach.
    fn window_of(
        handle: WindowHandle<Launcher>,
        cx: &mut TestAppContext,
    ) -> (Entity<Launcher>, VisualTestContext) {
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        let launcher = handle.root(&mut window).expect("the root view");
        (launcher, window)
    }

    #[gpui::test]
    fn a_successful_action_dismisses_the_launcher_and_empties_it(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(
            backend(entries(&[("dismissing entry", &[ActionSlot::Primary])])),
            cx,
        );
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "dismissing", &mut window);

        window.simulate_keystrokes("enter");
        window.run_until_parked();

        assert!(!cx.update(|cx| session::is_visible(cx)));
        // The session keeps no query: the next show starts empty.
        let snapshot = cx.update(session::snapshot);
        assert_eq!(snapshot.query, "");
    }

    #[gpui::test]
    fn hiding_clears_the_footer_error(cx: &mut TestAppContext) {
        let (handle, _fake) =
            open_launcher(backend(entries(&[("failing", &[ActionSlot::Primary])])), cx);
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "failing", &mut window);
        window.simulate_keystrokes("enter");
        window.run_until_parked();
        launcher.read_with(&window, |launcher, _| {
            assert!(launcher.footer_line.is_some())
        });

        cx.update(session::hide);
        cx.update(session::show);
        cx.run_until_parked();

        let reopened = cx.update(|cx| {
            session::launcher_window(cx)
                .expect("the launcher shows again")
                .read(cx)
                .expect("open")
                .footer_text()
        });
        assert_eq!(reopened, None);
    }

    /// Hands every search's sink to the test, which answers when it
    /// likes.
    #[derive(Default)]
    pub(super) struct HeldSearches {
        sinks: Mutex<Vec<crate::ports::launcher::SearchSink>>,
        /// How many actions ran.
        pub(super) executed: std::sync::atomic::AtomicUsize,
    }

    impl LauncherPort for HeldSearches {
        fn search(&self, _query: String, sink: crate::ports::launcher::SearchSink) -> SearchHandle {
            self.sinks
                .lock()
                .expect("no test thread panics while holding the lock")
                .push(sink);
            SearchHandle::new(|| {})
        }

        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            self.executed
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(PostAction::KeepOpen)
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            Ok(PostAction::KeepOpen)
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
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

    /// A launcher over `port` whose search for "a" is running, with the
    /// rows `alpha` and `beta` of source "test" shown and `alpha`
    /// selected.
    pub(super) fn launcher_with_rows<'a>(
        port: &Arc<HeldSearches>,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Launcher>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    port.clone(),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        });
        let (launcher, cx) = cx.add_window_view(Launcher::new);
        type_query(&launcher, "a", cx);
        send(
            port,
            SearchMessage::Results {
                source: "test".into(),
                entries: entries(&[
                    ("alpha", &[ActionSlot::Primary]),
                    ("beta", &[ActionSlot::Primary]),
                ]),
            },
            cx,
        );
        (launcher, cx)
    }

    /// Sends `message` into the search the launcher started last.
    pub(super) fn send(port: &HeldSearches, message: SearchMessage, cx: &mut VisualTestContext) {
        {
            let sinks = port
                .sinks
                .lock()
                .expect("no test thread panics while holding the lock");
            sinks.last().expect("a search is running")(message);
        }
        cx.run_until_parked();
    }

    fn row_titles(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<String> {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .results
                .entries()
                .iter()
                .map(|entry| entry.title.clone())
                .collect()
        })
    }

    #[gpui::test]
    fn a_refresh_replaces_the_rows_of_its_source_and_keeps_the_others(cx: &mut TestAppContext) {
        let port = Arc::new(HeldSearches::default());
        let (launcher, vcx) = launcher_with_rows(&port, cx);
        send(
            &port,
            SearchMessage::Results {
                source: "other".into(),
                entries: vec![SourcedEntry {
                    source: "other".into(),
                    ..entry(5, "gamma", &[])
                }],
            },
            vcx,
        );

        send(
            &port,
            SearchMessage::Refreshed {
                source: "test".into(),
                entries: entries(&[("alpha", &[ActionSlot::Primary]), ("delta", &[])]),
            },
            vcx,
        );

        assert_eq!(row_titles(&launcher, vcx), ["alpha", "delta", "gamma"]);
    }

    #[gpui::test]
    fn an_action_right_after_the_selected_row_changed_is_ignored_and_says_why(
        cx: &mut TestAppContext,
    ) {
        let port = Arc::new(HeldSearches::default());
        let (launcher, vcx) = launcher_with_rows(&port, cx);

        send(
            &port,
            SearchMessage::Refreshed {
                source: "test".into(),
                entries: entries(&[("aardvark", &[ActionSlot::Primary]), ("beta", &[])]),
            },
            vcx,
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);
        launcher.read_with(vcx, |launcher, _| {
            assert_eq!(
                launcher.footer_line,
                Some(FooterLine::warning("Changed, press again"))
            );
        });
    }

    #[gpui::test]
    fn the_action_runs_once_the_changed_row_has_been_there_for_400_ms(cx: &mut TestAppContext) {
        let port = Arc::new(HeldSearches::default());
        let (_launcher, vcx) = launcher_with_rows(&port, cx);
        send(
            &port,
            SearchMessage::Refreshed {
                source: "test".into(),
                entries: entries(&[("aardvark", &[ActionSlot::Primary]), ("beta", &[])]),
            },
            vcx,
        );
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(399));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);

        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(1));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[gpui::test]
    fn a_refresh_that_leaves_the_selected_row_as_it_was_does_not_hold_the_action_back(
        cx: &mut TestAppContext,
    ) {
        let port = Arc::new(HeldSearches::default());
        let (_launcher, vcx) = launcher_with_rows(&port, cx);

        send(
            &port,
            SearchMessage::Refreshed {
                source: "test".into(),
                entries: entries(&[
                    ("alpha", &[ActionSlot::Primary]),
                    ("beta", &[ActionSlot::Primary]),
                    ("alphabet", &[]),
                ]),
            },
            vcx,
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[gpui::test]
    fn a_new_action_slot_on_the_selected_row_counts_as_a_changed_row(cx: &mut TestAppContext) {
        let port = Arc::new(HeldSearches::default());
        let (_launcher, vcx) = launcher_with_rows(&port, cx);

        send(
            &port,
            SearchMessage::Refreshed {
                source: "test".into(),
                entries: entries(&[
                    ("alpha", &[ActionSlot::Primary, ActionSlot::Copy]),
                    ("beta", &[ActionSlot::Primary]),
                ]),
            },
            vcx,
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[gpui::test]
    fn a_late_answer_of_a_superseded_search_is_ignored(cx: &mut TestAppContext) {
        let port = Arc::new(HeldSearches::default());
        cx.update(|cx| {
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    port.clone(),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        });
        let (launcher, cx) = cx.add_window_view(Launcher::new);
        type_query(&launcher, "a", cx);
        type_query(&launcher, "ab", cx);

        let answer = |sink: usize, title: &str| {
            let sinks = port
                .sinks
                .lock()
                .expect("no test thread panics while holding the lock");
            sinks[sink](SearchMessage::Results {
                source: "test".into(),
                entries: vec![entry(0, title, &[])],
            });
            sinks[sink](SearchMessage::Done);
        };
        // The newer search answers first, then the older one, late.
        answer(1, "answer to ab");
        cx.run_until_parked();
        answer(0, "answer to a");
        cx.run_until_parked();

        launcher.read_with(cx, |launcher, _| {
            let titles: Vec<&str> = launcher
                .results
                .entries()
                .iter()
                .map(|entry| entry.title.as_str())
                .collect();
            assert_eq!(titles, ["answer to ab"]);
            assert!(!launcher.searching);
        });
    }

    // ---- control channel ----

    #[gpui::test]
    fn status_reports_a_hidden_and_a_shown_launcher(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    backend(Vec::new()),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
            registry::register::<Launcher>(cx);
        });

        let hidden = cx.update(session::status);
        assert!((hidden.visible, hidden.focused, hidden.ready) == (false, false, true));

        cx.update(session::show);
        cx.run_until_parked();
        let shown = cx.update(session::status);
        assert!(shown.visible);
    }

    #[gpui::test]
    fn the_snapshot_reports_query_results_and_selection(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(
            backend(entries(&[
                ("alpha one", &[ActionSlot::Primary]),
                ("alpha two", &[]),
            ])),
            cx,
        );
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "alpha", &mut window);
        window.simulate_keystrokes("down");

        let snapshot = cx.update(session::snapshot);
        assert_eq!(snapshot.query, "alpha");
        assert!(!snapshot.searching);
        let titles: Vec<&str> = snapshot
            .results
            .iter()
            .map(|entry| entry.title.as_str())
            .collect();
        assert_eq!(titles, ["alpha one", "alpha two"]);
        assert_eq!(snapshot.results[0].source, "test");
        assert_eq!(snapshot.selected_index, Some(1));
        assert!(snapshot.input_focused);
        assert!(snapshot.inline_view.is_none() && snapshot.gadget_view.is_none());
    }

    #[gpui::test]
    fn the_snapshot_names_each_entrys_icon_and_filled_slots(cx: &mut TestAppContext) {
        let mut with_icons = entries(&[
            ("alpha app", &[ActionSlot::Primary, ActionSlot::Reveal]),
            ("alpha cog", &[]),
            ("alpha mood", &[]),
            ("alpha plain", &[]),
        ]);
        with_icons[0].icon = Some(EntryIcon::AssetIcon("/cache/icons/alpha.webp".into()));
        with_icons[1].icon = Some(EntryIcon::HeroIcon("cog-6-tooth".into()));
        with_icons[2].icon = Some(EntryIcon::Emoji("x".into()));
        let (_window, _fake) = open_launcher(backend(with_icons), cx);

        cx.update(|cx| session::set_query("alpha".into(), cx));
        cx.run_until_parked();

        let results = cx.update(session::snapshot).results;
        let icons: Vec<Option<&str>> = results.iter().map(|entry| entry.icon.as_deref()).collect();
        assert_eq!(
            icons,
            [
                Some("asset:/cache/icons/alpha.webp"),
                Some("heroicon:cog-6-tooth"),
                Some("emoji:x"),
                None
            ]
        );
        assert_eq!(results[0].actions, ["primary", "reveal"]);
        assert!(results[3].actions.is_empty());
    }

    #[gpui::test]
    fn a_query_set_through_the_control_channel_runs_its_search(cx: &mut TestAppContext) {
        let (_window, _fake) = open_launcher(backend(entries(&[("alpha one", &[])])), cx);

        cx.update(|cx| session::set_query("alpha".into(), cx));
        cx.run_until_parked();

        let snapshot = cx.update(session::snapshot);
        assert_eq!(snapshot.query, "alpha");
        assert_eq!(snapshot.results.len(), 1);
    }

    #[gpui::test]
    fn without_a_window_a_query_waits_and_the_snapshot_shows_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    backend(Vec::new()),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        });

        cx.update(|cx| session::set_query("waiting".into(), cx));
        let snapshot = cx.update(session::snapshot);
        assert_eq!(snapshot.query, "waiting");
        assert!(!snapshot.content_visible && !snapshot.input_focused);
        assert!(snapshot.results.is_empty());
        assert!(!cx.update(|cx| session::status(cx).visible));

        // Dismissing a launcher that is not open drops the waiting query.
        cx.update(session::dismiss);
        assert_eq!(cx.update(session::snapshot).query, "");
    }

    #[gpui::test]
    fn hide_keeps_the_query_and_dismiss_drops_it(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "alpha", &mut window);

        cx.update(session::hide);
        assert!(!cx.update(|cx| session::is_visible(cx)));
        assert_eq!(cx.update(session::snapshot).query, "alpha");

        cx.update(session::show);
        cx.run_until_parked();
        cx.update(session::dismiss);
        assert!(!cx.update(|cx| session::is_visible(cx)));
        assert_eq!(cx.update(session::snapshot).query, "");
    }

    #[gpui::test]
    fn dismissing_twice_removes_the_window_once(cx: &mut TestAppContext) {
        // A dismiss that runs for a window that is already gone finds
        // nothing to remove and does not draw a second mascot.
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(|cx| {
            session::dismiss(cx);
            session::dismiss(cx);
        });
        assert!(!cx.update(|cx| session::is_visible(cx)));
        cx.executor().advance_clock(window::FADE_OUT * 2);
        cx.run_until_parked();
        assert!(
            cx.windows()
                .iter()
                .all(|window| window.downcast::<Launcher>().is_none())
        );
        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    fn windows_of_the_launcher(cx: &TestAppContext) -> usize {
        cx.windows()
            .iter()
            .filter(|window| window.downcast::<Launcher>().is_some())
            .count()
    }

    fn shown(fake: &torchsnap_platform::fake::Fake) -> usize {
        fake.calls()
            .iter()
            .filter(|call| *call == "NativeWindow::show_without_activation")
            .count()
    }

    #[gpui::test]
    fn hiding_fades_the_window_out_before_removing_it(cx: &mut TestAppContext) {
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(session::hide);
        assert!(!cx.update(|cx| session::is_visible(cx)), "hidden at once");
        assert_eq!(windows_of_the_launcher(cx), 1, "still drawn while it fades");

        cx.executor().advance_clock(window::FADE_OUT / 2);
        cx.run_until_parked();
        assert_eq!(windows_of_the_launcher(cx), 1);
        cx.executor().advance_clock(window::FADE_OUT);
        cx.run_until_parked();
        assert_eq!(windows_of_the_launcher(cx), 0);
    }

    #[gpui::test]
    fn reduce_motion_removes_the_window_at_once(cx: &mut TestAppContext) {
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(|cx| theme::Theme::set_reduce_motion(true, cx));
        cx.update(session::hide);
        cx.run_until_parked();
        assert_eq!(windows_of_the_launcher(cx), 0);
    }

    #[gpui::test]
    fn a_show_during_the_fade_out_brings_the_same_window_back(cx: &mut TestAppContext) {
        let (_, fake) = open_launcher(backend(Vec::new()), cx);
        let before = shown(&fake);
        cx.update(session::hide);
        cx.update(session::show);
        cx.run_until_parked();
        assert!(cx.update(|cx| session::is_visible(cx)));
        assert_eq!(
            cx.update(|cx| registry::created_count(crate::shell::spec::WindowId::Launcher, cx)),
            1,
            "a second window was created"
        );
        assert_eq!(
            shown(&fake),
            before + 1,
            "the panel was not presented again"
        );

        cx.executor().advance_clock(window::FADE_OUT * 3);
        cx.run_until_parked();
        assert_eq!(
            windows_of_the_launcher(cx),
            1,
            "the cancelled fade-out closed it"
        );
        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_toggle_during_the_fade_out_shows_the_launcher(cx: &mut TestAppContext) {
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(session::hide);
        cx.update(session::toggle);
        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_kept_query_stays_on_screen_when_the_launcher_returns(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "alpha", &mut window);

        cx.update(session::hide);
        cx.update(session::show);
        cx.run_until_parked();
        let snapshot = cx.update(session::snapshot);
        assert_eq!(snapshot.query, "alpha");
        assert_eq!(snapshot.results.len(), 1, "the results were emptied");
    }

    #[gpui::test]
    fn a_dismissed_launcher_that_returns_during_the_fade_out_is_empty(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "alpha", &mut window);

        cx.update(session::dismiss);
        // The view keeps what it showed while it fades.
        assert_eq!(
            launcher.read_with(&window, |launcher, _| launcher.query.clone()),
            "alpha"
        );
        cx.update(session::show);
        cx.run_until_parked();
        assert_eq!(cx.update(session::snapshot).query, "");
    }

    #[gpui::test]
    fn a_launcher_that_fades_out_runs_no_action_and_takes_no_input(cx: &mut TestAppContext) {
        let test_backend = backend(entries(&[("alpha", &[ActionSlot::Primary])]));
        let (handle, _fake) = open_launcher(test_backend.clone(), cx);
        let (launcher, mut window) = window_of(handle, cx);
        type_query(&launcher, "alpha", &mut window);

        cx.update(session::hide);
        window.simulate_keystrokes("enter");
        window.simulate_input("x");
        window.run_until_parked();
        assert!(
            executed(&test_backend).is_empty(),
            "an action ran while the launcher faded out"
        );
        assert_eq!(
            launcher.read_with(&window, |launcher, _| launcher.query.clone()),
            "alpha"
        );
    }

    #[gpui::test]
    fn a_query_that_waited_for_the_window_is_in_the_new_window(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    backend(Vec::new()),
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
            registry::register::<Launcher>(cx);
            session::set_query("waiting".into(), cx);
            session::show(cx);
        });
        cx.run_until_parked();
        let query = cx.update(|cx| {
            let handle = session::launcher_window(cx).expect("open");
            handle.read(cx).expect("open").query.clone()
        });
        assert_eq!(query, "waiting");
    }

    // ---- key table ----

    #[gpui::test]
    fn every_launcher_binding_has_a_handler(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| {
            let focus = launcher.input.focus_handle(cx);
            for binding in bindings()
                .into_iter()
                .chain(crate::keymap::text_field_bindings())
            {
                assert!(
                    window.is_action_available_in(binding.action(), &focus),
                    "{} has no handler in the launcher",
                    binding.action().name()
                );
            }
        });
    }

    #[test]
    fn the_five_readline_keys_are_bound_in_the_input() {
        let keys: Vec<(String, String)> = crate::keymap::text_field_bindings()
            .iter()
            .filter(|binding| binding.keystrokes()[0].inner().modifiers.control)
            .map(|binding| {
                (
                    binding.keystrokes()[0].inner().unparse(),
                    binding.action().name().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            keys,
            [
                ("ctrl-a", "text::Home"),
                ("ctrl-e", "text::End"),
                ("ctrl-u", "text::DeleteToStart"),
                ("ctrl-k", "text::DeleteToEnd"),
                ("ctrl-w", "text::DeleteToPreviousWhitespace"),
            ]
            .map(|(key, action)| (key.to_owned(), action.to_owned()))
        );
    }

    // ---- frame signal ----

    fn content_visible(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.snapshot(true, window, cx).content_visible
        })
    }

    #[gpui::test]
    fn content_becomes_visible_with_the_first_frame_after_show(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        // The test platform draws on every flush but delivers frames only
        // on request, so a draw alone does not count as a frame.
        cx.run_until_parked();
        assert!(!content_visible(&launcher, cx));

        let delivered = cx.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(delivered, 1);
        assert!(content_visible(&launcher, cx));

        // The next show waits for its own frame.
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        assert!(!content_visible(&launcher, cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(content_visible(&launcher, cx));
    }

    #[gpui::test]
    fn a_hidden_launcher_reports_no_content(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let hidden = launcher.update_in(cx, |launcher, window, cx| {
            launcher.snapshot(false, window, cx).content_visible
        });
        assert!(!hidden);
    }

    // ---- mascot info overlay ----

    fn show_a_mascot_with_alt(launcher: &Entity<Launcher>, alt: &str, cx: &mut VisualTestContext) {
        let name = mascot::image_name("original", 192);
        let prepared = PreparedMascot {
            mode: mascot::MascotMode::Center,
            variant: "original".into(),
            info: Some(mascot::MascotInfo {
                alt: alt.into(),
                character: "original".into(),
                group: "Core".into(),
                nsfw: false,
                occasions: Vec::new(),
                ground_anchor: None,
                box_left: None,
            }),
            image: mascot::decode(&dir_store(), &name, false).expect("the export has the file"),
            file_size: 192,
            random: true,
        };
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.set_mascot(Some(prepared), window, cx);
        });
        cx.run_until_parked();
    }

    fn double_click_on_the_mascot(click_count: usize, cx: &mut VisualTestContext) {
        // Bottom centre anchored: the image's middle is 96 px above the
        // feet line, which is 10.1 px below the card's top edge.
        let position = gpui::point(
            px(SHADOW_PADDING + CARD_WIDTH / 2.0),
            px(CARD_TOP_OFFSET + 10.1 - 96.0),
        );
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers: gpui::Modifiers::none(),
            click_count,
            first_mouse: false,
        });
    }

    #[gpui::test]
    fn a_double_click_on_the_mascot_opens_the_info_overlay(cx: &mut TestAppContext) {
        use crate::shared::launcher_parts::mascot_info_overlay::Phase;
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        show_a_mascot_with_alt(&launcher, "Snappy waves.", cx);
        let phase = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
            launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase())
        };
        assert_eq!(phase(&launcher, cx), Phase::Hidden);
        double_click_on_the_mascot(1, cx);
        assert_eq!(
            phase(&launcher, cx),
            Phase::Hidden,
            "one click is not enough"
        );
        double_click_on_the_mascot(2, cx);
        assert_eq!(phase(&launcher, cx), Phase::Shown);
    }

    #[gpui::test]
    fn a_mascot_without_alt_text_opens_no_overlay(cx: &mut TestAppContext) {
        use crate::shared::launcher_parts::mascot_info_overlay::Phase;
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        show_a_mascot_with_alt(&launcher, "", cx);
        double_click_on_the_mascot(2, cx);
        let phase = launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase());
        assert_eq!(phase, Phase::Hidden);
    }
}
