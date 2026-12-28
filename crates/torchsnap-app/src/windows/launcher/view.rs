// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher: typing a view's prefix opens it in
//! place of the result list, the text after the prefix goes to the view
//! as it is typed, and a text the prefix no longer starts closes it.
//!
//! The session lives in the host; the launcher keeps what it shows of
//! it: the last good tree, what is wrong, and whether the view still
//! works on something the user sent. Every port call of a session
//! changes the host's table and returns, so the launcher makes them on
//! the main thread in the order of the input.
//!
//! The renderer draws the tree (`view_panel`); the keyboard state, the
//! selection and the report of the last frame are the view's
//! [`ViewKeyboard`]. A tree's nodes are named by their UI tree path, the
//! renderer's path without the root segment of the view.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_ui::text::editor_state::single_line;
use torchsnap_ui_kit::Slot;
use torchsnap_ui_kit::stops::Stop;

use gpui::{App, Context, OperatingSystem, Pixels, Point, SharedString, Task, Window};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_ui::{SelectTarget, Selection};
use torchsnap_ui::text::text_field::ActiveOption;
use torchsnap_ui_kit::{Primitive, path};

use super::actions::ViewSelectionMove;
use super::confirm::{ConfirmTarget, Confirmation};
use super::escape::{self, Activation, EscapeOutcome, EscapeState};
use super::results::HoverGate;
use super::view_excerpts::CollectionAsks;
use super::view_stack::{OpenOrigin, RequestedView};
use super::{
    CHANGE_DELAY, CHANGED_NOTICE, FooterLine, Launcher, Runnable, gadget_effects, session,
};
use crate::ports::launcher::Action;
use crate::ports::launcher::{
    EndReason, OpenRefused, OpenViewRequest, RememberedItem, Route, ViewImages, ViewInput,
    ViewMessage, ViewSession, ViewTree,
};
use crate::shared::launcher_parts::slots::{self, FooterState};
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::view_trace::{self, Detail, Step};
use crate::views::activation::UserActivation;
use crate::views::content_images::ImageRequest;
use crate::views::keyboard::ViewKeyboard;
use crate::views::owner;

/// How long a view may work on what the user sent before the launcher
/// shows that it is busy.
pub(super) const BUSY_DELAY: Duration = Duration::from_millis(150);

/// How long the selection rests on an actionable before the view hears of
/// it, so arrowing through a list sends one `selection-changed`, not one
/// per row.
pub(super) const SELECTION_DELAY: Duration = Duration::from_millis(50);

// =========================================================
// What the view still owes
// =========================================================

/// The inputs a view has not answered yet, by their number and when they
/// were sent, and the query each of them carried.
#[derive(Debug, Default)]
pub(super) struct Outstanding {
    /// The open counts until the first update arrives.
    opened_at: Option<Instant>,
    sent: VecDeque<(u64, Instant, Option<String>)>,
}

impl Outstanding {
    pub(super) fn opened(at: Instant) -> Self {
        Self {
            opened_at: Some(at),
            sent: VecDeque::new(),
        }
    }

    pub(super) fn sent(&mut self, seq: u64, at: Instant, query: Option<String>) {
        self.sent.push_back((seq, at, query));
    }

    /// Whether a query the view has not answered yet is on its way.
    fn query_in_flight(&self) -> bool {
        self.sent.iter().any(|(_, _, query)| query.is_some())
    }

    /// An update covered the inputs up to `covered`. Returns the last
    /// query among them, the one the update's tree answers.
    pub(super) fn covered(&mut self, covered: u64) -> Option<String> {
        self.opened_at = None;
        let mut answered = None;
        while self.sent.front().is_some_and(|(seq, _, _)| *seq <= covered) {
            if let Some((_, _, Some(query))) = self.sent.pop_front() {
                answered = Some(query);
            }
        }
        answered
    }

    /// Since when the view works on something it has not answered: the
    /// open without an update, or the oldest uncovered input.
    fn waiting_since(&self) -> Option<Instant> {
        self.opened_at
            .or_else(|| self.sent.front().map(|(_, at, _)| *at))
    }

    /// Whether the launcher shows the view as busy at `now`.
    pub(super) fn busy(&self, now: Instant) -> bool {
        self.waiting_since()
            .is_some_and(|since| now.saturating_duration_since(since) >= BUSY_DELAY)
    }

    /// How long from `now` until the view shows as busy if it answers
    /// nothing, `None` while it owes no answer.
    fn busy_in(&self, now: Instant) -> Option<Duration> {
        self.waiting_since()
            .map(|since| BUSY_DELAY.saturating_sub(now.saturating_duration_since(since)))
    }
}

// =========================================================
// =========================================================
// The open view
// =========================================================

/// Why the view shows no tree of its own, or what the footer says about
/// its last call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ViewTrouble {
    /// The host refused the tree of the call; the last good tree stays.
    Refused(String),
    /// The host refused the tree for a query the last good tree did not
    /// answer, so that tree would show the wrong thing.
    RefusedForNewQuery(String),
}

/// What opens a view in the launcher.
pub(super) struct ViewOpening {
    pub(super) gadget: GadgetId,
    pub(super) view: String,
    pub(super) argument: Option<String>,
    pub(super) query: String,
    /// The interaction that opened it; `None` for a rebuild.
    pub(super) stamp: Option<UserStamp>,
    /// The view stack went back to the view.
    pub(super) rebuild: bool,
    pub(super) activation: Activation,
    /// The item to select in the first tree, when it holds it.
    pub(super) remembered: Option<RememberedItem>,
}

/// The view the launcher shows.
pub(super) struct OpenedView {
    pub(super) session: ViewSession,
    pub(super) view: String,
    pub(super) argument: Option<String>,
    pub(super) activation: Activation,
    /// The view stack went back to this view.
    pub(super) rebuild: bool,
    /// The item the view had selected when the stack left it, selected
    /// again in the first tree if it holds it.
    pub(super) remembered: Option<RememberedItem>,
    /// The text after the prefix.
    pub(super) query: String,
    /// The last good tree and its version.
    pub(super) tree: Option<(u64, Arc<ViewTree>)>,
    /// The picture icons of `tree` with the sides they are drawn at, walked
    /// once per tree for the frames that draw it.
    pub(super) tree_icons: Arc<[(torchsnap_ui_kit::Icon, f32)]>,
    /// What the launcher draws for each picture icon of `tree`, which the
    /// frames that draw it share.
    pub(super) icon_entries: Arc<HashMap<torchsnap_ui_kit::Icon, torchsnap_ui_kit::Icon>>,
    /// The pictures the last frame drew, by path, against which the next
    /// frame tells a picture it drew on its way although the launcher held
    /// it.
    drawn_images: HashMap<SharedString, ImageRequest>,
    /// The image bytes the session holds, as of its last update.
    pub(super) images: ViewImages,
    /// The query the last good tree answered.
    tree_query: Option<String>,
    pub(super) trouble: Option<ViewTrouble>,
    pub(super) outstanding: Outstanding,
    /// The tab stops, the selection and the last frame's layout.
    pub(super) keyboard: ViewKeyboard,
    /// Which actionable the pointer moves the selection to, by its path.
    hover: HoverGate<String>,
    /// The excerpts of the long lists and grids asked of the host.
    excerpts: CollectionAsks,
    /// Whether the last frame's detail was taller than its pane, which the
    /// key context and the footer go by.
    detail_overflowed: bool,
    /// The input of the newest query, by its sequence number: the tree that
    /// answers it selects the first member of every stop, unless the user
    /// moved first.
    initial_for: Option<u64>,
    /// Whether the user moved the selection (a key or the pointer) since the
    /// query last changed. A query selects the first entry by itself, which
    /// is no choice of the user, so it gives no preview: the emoji picker's
    /// first cell has a shortcode, and typing "smi" must keep showing "smi"
    /// until the user moves onto a cell.
    pub(super) selection_moved: bool,
    /// Escape dismissed the preview of the selected entry: the field shows
    /// the user's query again until the user moves the selection or the
    /// query changes.
    pub(super) preview_dismissed: bool,
    /// The view's subscriptions ask for the selection.
    subscribes_selection: bool,
    /// The selection the view was last told of, or waits to be told of.
    told_selection: Option<Option<Selection>>,
    /// The selection waiting for its rest, with the stamp of the move.
    held_selection: Option<(Option<Selection>, Option<UserStamp>)>,
    /// Sends the held selection once it rested for [`SELECTION_DELAY`].
    rest: Option<Task<()>>,
    /// The tree the launcher painted last, by its version.
    pub(super) painted: Option<(u64, Arc<ViewTree>)>,
    /// The selected actionable, by its UI tree path, when it showed or ran
    /// otherwise in a painted tree the gadget made on its own, and when
    /// that tree arrived. A later tree that leaves it as it is does not end
    /// the dwell.
    selected_changed: Option<(String, Instant)>,
    /// When an update last changed what the view shows, by a new tree or
    /// a `select`, and whether the gadget made that change on its own.
    last_change: Option<(Instant, bool)>,
    /// When the user last typed, moved, pointed or ran something here.
    input_at: Option<Instant>,
    /// Something other than the user moved the selection since their last
    /// input: a `select`, or a tree the gadget made on its own that took
    /// the selected key away.
    host_moved: bool,
    /// Draws the busy indicator once [`BUSY_DELAY`] has passed.
    busy_timer: Option<Task<()>>,
    /// Hands the session's messages to the launcher.
    _pump: Task<()>,
}

/// What a trace step says of `tree`: its version and the first list or
/// grid's size, in all and as sent.
fn tree_detail(version: u64, tree: &ViewTree) -> Detail {
    let first = tree.collections.first();
    Detail {
        version: Some(version),
        total: first.map(|entry| entry.total),
        sent: first.map(|entry| entry.sent),
        ..Detail::default()
    }
}

impl OpenedView {
    /// Takes an update of the view. Returns the footer line the update
    /// asks for, if any.
    pub(super) fn apply_update(
        &mut self,
        version: u64,
        tree: Option<Arc<ViewTree>>,
        refused: Option<String>,
        failed: Option<String>,
        covered: u64,
        name: &str,
    ) -> Option<String> {
        let answered = self.outstanding.covered(covered);
        if let Some(tree) = tree {
            self.tree_icons = owner::tree_icons(&tree.tree).into();
            self.icon_entries = Arc::new(tree.icons.clone());
            self.tree = Some((version, tree));
            self.hover.rows_changed();
            // A tree that answers none of the queries sent still answers
            // the one before them while one of them is on its way.
            self.tree_query = match answered.clone() {
                Some(query) => Some(query),
                None if self.outstanding.query_in_flight() => self.tree_query.clone(),
                None => Some(self.query.clone()),
            };
            self.trouble = None;
        }
        if let Some(reason) = refused {
            let line = format!("{name}: {reason}");
            let asked = answered.unwrap_or_else(|| self.query.clone());
            self.trouble = Some(if self.tree_query.as_deref() == Some(asked.as_str()) {
                ViewTrouble::Refused(line)
            } else {
                ViewTrouble::RefusedForNewQuery(line)
            });
        }
        failed.map(|text| format!("{name}: {text}"))
    }

    /// The tree to draw: the last good one, unless the host refused a tree
    /// for a query it does not answer.
    pub(super) fn shown_tree(&self) -> Option<&Arc<ViewTree>> {
        match self.trouble {
            Some(ViewTrouble::RefusedForNewQuery(_)) => None,
            _ => self.tree.as_ref().map(|(_, tree)| tree),
        }
    }

    /// Puts the selection where it belongs after the tree or the query
    /// changed: the first member of every stop for a new query or the first
    /// tree, else the same key, or where it was when the key went.
    pub(super) fn settle_selection(&mut self, reset: bool) {
        // Resetting to the first entries is what a new query does, and it
        // undoes what the user had moved or dismissed.
        if reset {
            self.selection_moved = false;
            self.preview_dismissed = false;
        }
        if let Some(tree) = self.shown_tree().cloned() {
            self.keyboard.settle(&tree, reset);
        }
    }

    /// The UI tree path of the selected actionable: the focused stop's
    /// selection, else the active stop's.
    pub(super) fn selected_ui_tree_path(&self, window: Option<&Window>) -> Option<String> {
        let current = self.keyboard.current(window)?;
        Some(self.keyboard.ui_tree_path(&current.path).to_owned())
    }

    /// The selected actionable's UI tree path and its entry of the shown
    /// tree's table. A row the tree does not hold has none.
    pub(super) fn selected_entry(
        &self,
        window: Option<&Window>,
    ) -> Option<(String, &crate::ports::launcher::ActionableEntry)> {
        let ui_tree_path = self.selected_ui_tree_path(window)?;
        let entry = self.shown_tree()?.actions.actionables.get(&ui_tree_path)?;
        Some((ui_tree_path, entry))
    }

    /// The query as the search field holds it: the view's prefix, when a
    /// typed prefix opened it, and the text after it.
    pub(super) fn shown_query(&self) -> String {
        match &self.activation {
            Activation::Prefix { prefix } => format!("{prefix}{}", self.query),
            _ => self.query.clone(),
        }
    }

    /// The text the search field shows in place of `field_text`, its own
    /// content: the selected entry's `query_preview`, behind the prefix a
    /// typed prefix opened the view with. Every condition keeps a preview
    /// from covering text the user is working on or has not asked for:
    ///
    /// - The user moved the selection since the query changed. Otherwise
    ///   the entry a new query selects by itself would preview: the emoji
    ///   picker's first cell has a shortcode, so typing "smi" would at once
    ///   show ":smile:".
    /// - The tree answers the query that stands. Typing "12*7+" and then
    ///   pressing Down before the answer arrives selects a row of the old
    ///   tree, whose preview would cover the typed text and be adopted by
    ///   the next key.
    /// - The field still holds exactly the search the list shows. After a
    ///   cursor key adopted a preview silently (say Left in "3+4"), the
    ///   field's text is the preview, the list still shows the old search,
    ///   and the field keeps showing its own text, whatever the selection
    ///   does. The first edit then sends the edited text as the query.
    /// - Escape did not dismiss it, and the entry is enabled and has one.
    pub(super) fn query_preview(
        &self,
        field_text: &str,
        window: Option<&Window>,
    ) -> Option<SharedString> {
        if !self.selection_moved
            || self.preview_dismissed
            || self.tree_query.as_deref() != Some(self.query.as_str())
            || field_text != self.shown_query()
        {
            return None;
        }
        let (_, entry) = self.selected_entry(window)?;
        if entry.disabled {
            return None;
        }
        let preview = entry.query_preview.as_ref()?;
        let prefix = match &self.activation {
            Activation::Prefix { prefix } => prefix.as_str(),
            _ => "",
        };
        Some(format!("{prefix}{}", preview.as_str()).into())
    }

    /// The filled slots of the selected actionable and the title the footer
    /// names them by; none without a selected actionable that has actions,
    /// and none for a disabled one, whose actions do not run.
    pub(super) fn selected_actions(&self, window: Option<&Window>) -> (Vec<Action>, String) {
        self.selected_entry(window)
            .filter(|(_, entry)| !entry.disabled)
            .map(|(_, entry)| {
                (
                    port_actions(&entry.actions),
                    entry.label.as_str().to_owned(),
                )
            })
            .unwrap_or_default()
    }

    /// The footer for the selected actionable: its filled slots, with the
    /// slot keys of `os`.
    pub(super) fn footer_state(&self, window: Option<&Window>, os: OperatingSystem) -> FooterState {
        let (actions, title) = self.selected_actions(window);
        FooterState::for_entry(&actions, &title, os)
    }

    /// Whether the last frame's detail is taller than its pane.
    pub(super) fn detail_overflows(&self) -> bool {
        self.detail_overflowed
    }

    /// Scrolls the shown detail half a page, down for `down`.
    pub(super) fn scroll_detail(&self, down: bool, cx: &mut App) {
        self.keyboard.scroll_detail(down, cx);
    }

    /// The selected actionable as the field's active option: its label,
    /// its place among its stop's members or its collection's items, and
    /// their number. A row the tree does not hold yet reads "Loading".
    pub(super) fn active_option(&self, window: Option<&Window>) -> Option<ActiveOption> {
        let tree = self.shown_tree()?;
        let stop = self.keyboard.current_stop(window)?;
        let current = self.keyboard.keyboard.current(stop)?;
        let ui_tree_path = self.keyboard.ui_tree_path(&current.path);
        let label = tree
            .actions
            .actionables
            .get(ui_tree_path)
            .map(|entry| entry.label.as_str().to_owned());
        let (position, size, label) = match &self.keyboard.keyboard.stops()[stop] {
            Stop::Group(group) => (
                group
                    .members
                    .iter()
                    .position(|member| member.path == *current.path)?,
                group.members.len(),
                label?,
            ),
            Stop::Collection(stop_collection) => {
                let (path, grid) = (&stop_collection.path, stop_collection.grid);
                let collection = tree
                    .collections
                    .iter()
                    .find(|collection| self.keyboard.render_path(&collection.path) == *path)?;
                let index = *self.keyboard.keyboard.selected_rows().get(path.as_str())?;
                let columns = self
                    .keyboard
                    .report
                    .collection(path)
                    .map_or(1, |frame| frame.columns.max(1));
                // A cell says where it stands in the grid.
                let label = match label {
                    None => "Loading".to_owned(),
                    Some(label) if grid && columns > 1 => format!(
                        "{label}, row {}, column {}",
                        index / columns + 1,
                        index % columns + 1
                    ),
                    Some(label) => label,
                };
                (index as usize, collection.total as usize, label)
            }
            Stop::Scroller { .. } | Stop::Markdown { .. } => return None,
        };
        Some(ActiveOption {
            key: format!("\u{0}view/{}/{}", self.session.id, current.path).into(),
            label: label.into(),
            position: position + 1,
            size,
        })
    }

    /// The user typed, moved, pointed at or ran something in the view.
    pub(super) fn user_input(&mut self, at: Instant) {
        self.input_at = Some(at);
        self.host_moved = false;
    }

    /// The launcher paints the shown tree in `window`. Returns its version
    /// when the tree is one it did not paint before.
    fn paint(&mut self, window: &Window) -> Option<u64> {
        // A tree refused for a newer query shows nothing to paint.
        self.shown_tree()?;
        let (version, tree) = self.tree.as_ref()?;
        if self
            .painted
            .as_ref()
            .is_some_and(|(painted, _)| painted == version)
        {
            return None;
        }
        let (version, tree) = (*version, Arc::clone(tree));
        let before = self.painted.replace((version, Arc::clone(&tree)));
        // The selected actionable is compared with the tree painted just
        // before: a change counts from the update that brought it, when the
        // gadget made it on its own.
        if let (Some(ui_tree_path), Some((_, before)), Some((at, true))) = (
            self.selected_ui_tree_path(Some(window)),
            before,
            self.last_change,
        ) && node_at(&before.tree, &ui_tree_path) != node_at(&tree.tree, &ui_tree_path)
        {
            self.selected_changed = Some((ui_tree_path, at));
        }
        Some(version)
    }

    /// Whether running the selected stop at `now` is held back, as what it
    /// shows may have changed under the user's key (R3's dwell). Only a
    /// change the user did not cause counts: an update the gadget made on
    /// its own, less than [`CHANGE_DELAY`] ago, with no input of
    /// theirs since. It holds while the selected stop reads or runs
    /// otherwise than before such an update, also through later trees that
    /// leave it as it is, or when something other than the user moved the
    /// selection. The first tree of a session has nothing to compare with.
    pub(super) fn in_dwell(&self, now: Instant, window: Option<&Window>) -> bool {
        let recent = |at: Instant| {
            now.saturating_duration_since(at) < CHANGE_DELAY
                && !self.input_at.is_some_and(|input| input >= at)
        };
        let moved = self.host_moved
            && self
                .last_change
                .is_some_and(|(at, gadget)| gadget && recent(at));
        let changed = self
            .selected_changed
            .as_ref()
            .is_some_and(|(ui_tree_path, at)| {
                self.selected_ui_tree_path(window).as_ref() == Some(ui_tree_path) && recent(*at)
            });
        moved || changed
    }

    pub(super) fn trouble_line(&self) -> Option<&str> {
        match &self.trouble {
            Some(ViewTrouble::Refused(line) | ViewTrouble::RefusedForNewQuery(line)) => Some(line),
            None => None,
        }
    }
}

/// The filled slots of an actionable in the launcher's terms; the commands
/// stay with the host.
fn port_actions(actions: &torchsnap_ui_kit::Actions<String>) -> Vec<Action> {
    actions
        .iter()
        .map(|(slot, action)| Action {
            slot,
            label: action.label.clone(),
            destructive: action.destructive,
        })
        .collect()
}

/// The node of `tree` at the UI tree path `at`, which names the root by its
/// key or `#0` below an empty start.
pub(super) fn node_at<'t>(tree: &'t Primitive<String>, at: &str) -> Option<&'t Primitive<String>> {
    fn find<'t>(
        node: &'t Primitive<String>,
        here: &str,
        at: &str,
    ) -> Option<&'t Primitive<String>> {
        if here == at {
            return Some(node);
        }
        // Only a node whose path starts the one sought can hold it.
        if !at.starts_with(here) || at.as_bytes().get(here.len()) != Some(&b'/') {
            return None;
        }
        let below = |child: &'t Primitive<String>, position: usize| {
            find(child, &path::child(here, path::key_of(child), position), at)
        };
        match node {
            Primitive::Div(props) => props
                .children
                .iter()
                .enumerate()
                .find_map(|(position, child)| below(child, position)),
            Primitive::Actionable(props) => below(&props.child, 0),
            Primitive::Tabgroup(props) => below(&props.child, 0),
            Primitive::Overlay(props) => below(&props.child, 0),
            Primitive::Animate(props) => below(&props.child, 0),
            // A row takes its index in the whole collection as its place.
            Primitive::VirtualList(props) => props
                .rows
                .built()
                .iter()
                .enumerate()
                .find_map(|(place, row)| below(row, props.offset as usize + place)),
            Primitive::VirtualGrid(props) => props
                .cells
                .built()
                .iter()
                .enumerate()
                .find_map(|(place, cell)| below(cell, props.offset as usize + place)),
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Image(_)
            | Primitive::Markdown(_) => None,
        }
    }
    find(tree, &path::child("", path::key_of(tree), 0), at)
}

/// The footer line for a session that ended without the launcher
/// closing it. A gadget turned off by the user says nothing; a crash the
/// launcher's notice already names needs no second line.
pub(super) fn end_line(reason: EndReason, name: &str, crash_noticed: bool) -> Option<String> {
    match reason {
        EndReason::Crashed if crash_noticed => None,
        EndReason::Crashed => Some(format!("{name}: stopped working")),
        EndReason::Disabled => None,
        EndReason::Failed => Some(format!("{name}: could not continue")),
    }
}

/// Whether a view of `activation` stands on a level of the stack: one an
/// action of the list or another view opened.
fn stacks(activation: &Activation) -> bool {
    matches!(activation, Activation::Action | Activation::FromView)
}

// =========================================================
// The launcher's side
// =========================================================

impl Launcher {
    /// The field's text changed: route it to a view or to a search.
    pub(super) fn query_changed(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The user typed: a row remembered for a way back no longer counts.
        self.remembered_row = None;
        // A view no prefix opened takes what is typed as its query.
        if self
            .view
            .as_ref()
            .is_some_and(|open| !matches!(open.activation, Activation::Prefix { .. }))
        {
            self.query.clone_from(&text);
            self.send_view_query(text, window, cx);
            return;
        }
        let route = session::session(cx).port.route(&text);
        match route {
            Route::View {
                gadget,
                view,
                prefix,
            } => {
                let after = text[prefix.len()..].to_owned();
                let same = self
                    .view
                    .as_ref()
                    .is_some_and(|open| open.session.gadget == gadget && open.view == view);
                self.query = text;
                if same {
                    self.send_view_query(after, window, cx);
                } else {
                    // Typing the prefix is an interaction, as typing a
                    // query is.
                    let stamp = session::interaction(cx).bump();
                    self.close_view(cx);
                    self.stack.clear();
                    self.open_view_with(
                        ViewOpening {
                            gadget,
                            view,
                            argument: None,
                            query: after,
                            stamp: Some(stamp),
                            rebuild: false,
                            activation: Activation::Prefix { prefix },
                            remembered: None,
                        },
                        window,
                        cx,
                    );
                }
            }
            Route::Search { prefix, .. } => {
                self.close_view(cx);
                self.stack.clear();
                self.search_activation = Activation::Prefix { prefix };
                self.start_search(text, cx);
            }
            Route::Plain => {
                self.close_view(cx);
                self.stack.clear();
                self.search_activation = Activation::Plain;
                self.start_search(text, cx);
            }
        }
    }

    /// Opens a view in the result list's place.
    pub(super) fn open_view_with(
        &mut self,
        opening: ViewOpening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ViewOpening {
            gadget,
            view,
            argument,
            query,
            stamp,
            rebuild,
            activation,
            remembered,
        } = opening;
        // The view takes the result list's place: its search goes.
        self.search = None;
        self.searching = false;
        self.results.clear();
        self.inline = None;
        if !rebuild {
            self.footer_line = None;
        }

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<ViewMessage>();
        let request = OpenViewRequest {
            gadget: gadget.clone(),
            view: view.clone(),
            argument: argument.clone(),
            query: query.clone(),
            stamp,
            rebuild,
            remembered: remembered.clone(),
        };
        view_trace::record(Step::OpenSent, || Detail {
            query: Some(query.clone()),
            ..Detail::default()
        });
        let opened = session::session(cx).port.open_view(
            request,
            Box::new(move |message| {
                // A send error means the launcher closed the view.
                torchsnap_base::best_effort::discard(
                    sender.unbounded_send(message),
                    "the receiver may be gone",
                );
            }),
        );
        let session = match opened {
            Ok(session) => session,
            Err(refused) => {
                log::warn!("the view {view} of {gadget} did not open: {refused:?}");
                let name = gadget_effects::gadget_name(&gadget, cx);
                let line = match refused {
                    OpenRefused::NoSuchView(_) => format!("{name}: this view is not available"),
                    _ => format!("{name}: the view could not open"),
                };
                if rebuild || stacks(&activation) {
                    // The level below shows instead, as for a view that
                    // fails once open.
                    self.go_back(window, cx);
                }
                // A refusal can come within a key press, Escape's rebuild,
                // and the footer clears itself once the key's action ran:
                // the line is set after that.
                cx.spawn(async move |this, cx| {
                    torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                        this.footer_line = Some(FooterLine::error(line));
                        cx.notify();
                    }));
                })
                .detach();
                return;
            }
        };
        let id = session.id;
        let pump = cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(message) = receiver.next().await {
                let applied = this.update_in(cx, |this, window, cx| {
                    this.apply_view_message(id, message, window, cx);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        let now = cx.background_executor().now();
        // A question about what showed before ends unanswered.
        self.confirm = None;
        self.view = Some(OpenedView {
            keyboard: ViewKeyboard::new(session.id),
            hover: HoverGate::default(),
            session,
            view,
            argument,
            activation,
            rebuild,
            remembered,
            query,
            tree: None,
            tree_icons: Arc::default(),
            icon_entries: Arc::default(),
            drawn_images: HashMap::new(),
            images: ViewImages::default(),
            tree_query: None,
            trouble: None,
            outstanding: Outstanding::opened(now),
            excerpts: CollectionAsks::default(),
            detail_overflowed: false,
            initial_for: None,
            selection_moved: false,
            preview_dismissed: false,
            subscribes_selection: false,
            told_selection: None,
            held_selection: None,
            rest: None,
            painted: None,
            selected_changed: None,
            last_change: None,
            input_at: None,
            host_moved: false,
            busy_timer: None,
            _pump: pump,
        });
        self.arm_busy_timer(cx);
        cx.notify();
    }

    /// Redraws once the oldest input the view has not answered is
    /// [`BUSY_DELAY`] old, so the busy indicator shows. Whatever sends the
    /// view an input or takes an answer calls this.
    fn arm_busy_timer(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(open) = self.view.as_mut() else {
            return;
        };
        open.busy_timer = open.outstanding.busy_in(now).map(|delay| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
            })
        });
    }

    fn send_view_query(&mut self, query: String, window: &Window, cx: &mut Context<Self>) {
        let stamp = session::interaction(cx).bump();
        let now = cx.background_executor().now();
        let Some(open) = self.view.as_mut() else {
            return;
        };
        open.user_input(now);
        // Typing answers no confirmation: it goes unanswered.
        self.confirm = None;
        // The new query's answer selects its own first members, not the item
        // a rebuild remembered.
        open.remembered = None;
        open.query.clone_from(&query);
        // A new query selects the first member of every stop again, and the
        // host starts every collection at the top.
        open.settle_selection(true);
        open.excerpts.clear();
        view_trace::record(Step::QuerySent, || Detail {
            query: Some(query.clone()),
            ..Detail::default()
        });
        let sent = session::session(cx).port.send(
            &open.session,
            ViewInput::Query(query.clone()),
            Some(stamp),
        );
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            open.outstanding.sent(seq, now, Some(query));
            open.initial_for = Some(seq);
            self.arm_busy_timer(cx);
        }
        self.tell_view_selection(None, Some(window), cx);
        cx.notify();
    }

    /// Tells the view where the selection that counts in `window` rests,
    /// once it rested for [`SELECTION_DELAY`] and only when the view asks
    /// for it and the stop or the key changed. `stamp` is the user's move,
    /// `None` for a
    /// move of the host.
    pub(super) fn tell_view_selection(
        &mut self,
        stamp: Option<UserStamp>,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.view else {
            return;
        };
        if !open.subscribes_selection {
            return;
        }
        let selection = match open.keyboard.current(window) {
            // A row the window does not hold is told once it holds an item.
            Some(current) => match current.key {
                Some(key) => Some(Selection::new(current.stop_key_path, key)),
                None => return,
            },
            None => None,
        };
        if open.told_selection.as_ref() == Some(&selection) {
            return;
        }
        open.told_selection = Some(selection.clone());
        open.held_selection = Some((selection, stamp));
        let id = open.session.id;
        // A newer selection drops the task of the older one.
        open.rest = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SELECTION_DELAY).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.send_held_selection(id, cx);
            }));
        }));
    }

    /// Sends the selection that waits for its rest to session `id` now.
    fn send_held_selection(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == id) else {
            return;
        };
        open.rest = None;
        let Some((selection, stamp)) = open.held_selection.take() else {
            return;
        };
        let sent =
            session::session(cx)
                .port
                .send(&open.session, ViewInput::Selected(selection), stamp);
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            open.outstanding.sent(seq, now, None);
            self.arm_busy_timer(cx);
        }
    }

    /// Moves the view's selection by one key press: in the stop that has
    /// the focus, else in the active stop.
    pub(super) fn move_view_selection(
        &mut self,
        step: ViewSelectionMove,
        stamp: UserStamp,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut() else {
            return;
        };
        open.user_input(now);
        // A move before the first tree overrides the item remembered for
        // it, and one before the answer to a query the answer's first
        // members, even when nothing shows yet to move to.
        open.remembered = None;
        open.initial_for = None;
        if open.keyboard.step(step, window) {
            open.selection_moved = true;
            open.preview_dismissed = false;
            self.tell_view_selection(Some(stamp), window, cx);
            cx.notify();
        }
    }

    /// Tab or Shift+Tab put the focus on a stop of the view whose selection
    /// differs from the one that counted before: the user moved the
    /// selection, as an arrow does.
    pub(super) fn focus_moved_view_selection(&mut self, window: &Window, cx: &mut Context<Self>) {
        let stamp = session::interaction(cx).bump();
        let now = cx.background_executor().now();
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut() else {
            return;
        };
        open.user_input(now);
        open.remembered = None;
        open.initial_for = None;
        open.selection_moved = true;
        open.preview_dismissed = false;
        self.tell_view_selection(Some(stamp), Some(window), cx);
        cx.notify();
    }

    /// The pointer moved to `position` over the actionable at `path` of
    /// session `session`'s tree in `window`: it takes the selection when
    /// the pointer really moved onto it (see [`HoverGate`]).
    pub(super) fn point_view(
        &mut self,
        session: u64,
        path: &str,
        position: Point<Pixels>,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == session) else {
            return;
        };
        let position = (position.x.into(), position.y.into());
        if !open.hover.follows(path.to_owned(), position) {
            return;
        }
        self.select_view_actionable(session, path, window, cx);
    }

    /// Gives the actionable at `path` of session `session`'s tree the
    /// selection, as the pointer does.
    fn select_view_actionable(
        &mut self,
        session: u64,
        path: &str,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == session) else {
            return;
        };
        // The pointer on the view overrides the item a rebuild remembered.
        open.remembered = None;
        if !open.keyboard.keyboard.select_path(path) {
            return;
        }
        open.user_input(now);
        open.initial_for = None;
        open.selection_moved = true;
        open.preview_dismissed = false;
        let stamp = session::interaction(cx).bump();
        self.tell_view_selection(Some(stamp), window, cx);
        cx.notify();
    }

    /// A click on the actionable at `path` of session `session`'s tree
    /// `version`: it takes the selection and runs `slot` on the tree the
    /// click drew.
    pub(super) fn click_view_actionable(
        &mut self,
        session: u64,
        version: u64,
        path: &str,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // While a confirmation waits only its buttons answer the pointer.
        if self.confirm.is_some() {
            return;
        }
        // Taking the selection is an interaction of its own: the click's
        // number comes after it, so the action runs as the latest one.
        self.select_view_actionable(session, path, Some(&*window), cx);
        let Some(open) = self.view.as_ref().filter(|open| open.session.id == session) else {
            return;
        };
        let ui_tree_path = open.keyboard.ui_tree_path(path).to_owned();
        // The click ran on the tree its frame drew; the host keeps the
        // tables of the versions it may still activate.
        let tree = match (&open.painted, &open.tree) {
            (Some((painted, tree)), _) if *painted == version => Arc::clone(tree),
            (_, Some((shown, tree))) if *shown == version => Arc::clone(tree),
            _ => return,
        };
        #[expect(
            clippy::disallowed_methods,
            reason = "the click is the user's input that runs the view's action"
        )]
        let activation = UserActivation::from_user_input(session::interaction(cx).bump());
        self.run_view_action(
            (version, &tree),
            &ui_tree_path,
            slot,
            activation,
            Some(&*window),
            cx,
        );
    }

    /// The user closed the overlay at `path` of session `session`'s tree
    /// `version` with Escape: the host runs its dismiss command.
    pub(super) fn dismiss_view_overlay(
        &mut self,
        session: u64,
        version: u64,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == session) else {
            return;
        };
        open.user_input(now);
        #[expect(
            clippy::disallowed_methods,
            reason = "Escape is the user's input that closes the view's overlay"
        )]
        let activation = UserActivation::from_user_input(session::interaction(cx).bump());
        let Some(open) = self.view.as_ref() else {
            return;
        };
        if !session::session(cx)
            .port
            .dismiss_view(&open.session, version, path, activation)
        {
            log::debug!("the host dropped the dismiss of {path} in view session {session}");
        }
    }

    /// A frame of the view was laid out: asks the excerpts of its long lists
    /// and grids that the items in view need, decodes the pictures it drew
    /// for their boxes, and redraws once when the detail's overflow changed
    /// or a picture arrived late.
    pub(super) fn view_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut() else {
            return;
        };
        if let Some((version, tree)) = &open.tree {
            view_trace::record(Step::Prepainted, || tree_detail(*version, tree));
        }
        // A tree that answers an older query has excerpts of no use.
        if open.tree_query.as_deref() == Some(open.query.as_str())
            && let Some(tree) = open.shown_tree().cloned()
        {
            let keyboard = &open.keyboard;
            let asks = open.excerpts.asks(
                &tree.collections,
                &keyboard.report,
                keyboard.root(),
                |key_path| keyboard.selected_key_in(key_path),
            );
            for excerpt in asks {
                view_trace::record(Step::ExcerptAsked, || Detail {
                    first: Some(excerpt.start),
                    count: Some(excerpt.count),
                    ..Detail::default()
                });
                session::session(cx)
                    .port
                    .collection_excerpt(&open.session, excerpt);
            }
        }
        let requests = owner::image_requests(&open.keyboard.report, window.scale_factor());
        let drawn = owner::drawn_by_path(&requests);
        let late = {
            let images = self.content_images.read(cx);
            owner::drawn_late(&open.drawn_images, &drawn, |request| {
                images.holds(&open.session.gadget, &open.images, request)
            })
        };
        let pictures_late = !late.is_empty();
        open.drawn_images = drawn;
        let (owner, held) = (open.session.gadget.clone(), Arc::clone(&open.images));
        let overflows = open.keyboard.detail_overflows();
        let overflow_changed =
            std::mem::replace(&mut open.detail_overflowed, overflows) != overflows;
        self.content_images.update(cx, |images, cx| {
            images.want(
                &owner,
                &held,
                requests.into_iter().map(|(_, request)| request).collect(),
                window,
                cx,
            );
        });
        // The frame is still being drawn, and GPUI drops a notify made
        // during a draw; the deferred one redraws once it is over.
        if overflow_changed || pictures_late {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
            });
        }
    }

    /// Ends the view's session, if one shows.
    pub(super) fn close_view(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        if let Some(open) = self.view.take() {
            session::session(cx).port.close(&open.session);
            cx.notify();
        }
    }

    /// One message of the view's session `id`. A message of a session the
    /// launcher closed meanwhile is dropped.
    fn apply_view_message(
        &mut self,
        id: u64,
        message: ViewMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == id) else {
            log::debug!("dropped a message of the closed view session {id}");
            return;
        };
        let gadget = open.session.gadget.clone();
        match message {
            ViewMessage::Update {
                version,
                tree,
                refused,
                failed,
                covered,
                subscribes_selection,
                effects,
                stamp,
                gadget_initiated,
                images,
                ..
            } => {
                let name = gadget_effects::gadget_name(&gadget, cx);
                let now = cx.background_executor().now();
                let Some(open) = self.view.as_mut() else {
                    return;
                };
                if let Some(tree) = &tree {
                    view_trace::record(Step::TreeReceived, || tree_detail(version, tree));
                }
                let first_tree = open.tree.is_none() && tree.is_some();
                let tree_arrived = tree.is_some();
                let answers_newest_query =
                    tree.is_some() && open.initial_for.is_some_and(|newest| covered >= newest);
                if answers_newest_query {
                    open.initial_for = None;
                }
                if tree.is_some() {
                    open.last_change = Some((now, gadget_initiated));
                }
                // Every update carries what the session holds now, so the
                // images of a tree arrive even with an update that brings
                // no new tree.
                open.images = images;
                let before = open.selected_ui_tree_path(Some(&*window));
                let line = open.apply_update(version, tree, refused, failed, covered, &name);
                if let Some(line) = line {
                    self.footer_line = Some(FooterLine::error(line));
                }
                self.arm_busy_timer(cx);
                let Some(open) = self.view.as_mut() else {
                    return;
                };
                if tree_arrived {
                    open.settle_selection(first_tree || answers_newest_query);
                    if let Some(tree) = open.shown_tree().cloned() {
                        open.excerpts.answered(&tree.collections);
                    }
                }
                // A tree the gadget made on its own that took the selected
                // key away moved the selection under the user.
                if !first_tree
                    && gadget_initiated
                    && open.selected_ui_tree_path(Some(&*window)) != before
                {
                    open.host_moved = true;
                }
                // A tree that took the actionable away or changed what it
                // shows or runs ends the confirmation unanswered; one that
                // left it as it was, such as a timer's tick, keeps it.
                let actionable_changed = match &self.confirm {
                    Some(Confirmation {
                        target: ConfirmTarget::ViewActionable { path, shown, .. },
                        ..
                    }) => open
                        .shown_tree()
                        .is_some_and(|tree| node_at(&tree.tree, path) != Some(shown)),
                    Some(Confirmation {
                        target: ConfirmTarget::Row(_),
                        ..
                    })
                    | None => false,
                };
                if actionable_changed {
                    self.confirm = None;
                }
                if first_tree && let Some(remembered) = open.remembered.take() {
                    let found = open
                        .keyboard
                        .keyboard
                        .select_key(Some(&remembered.key_path), &remembered.key);
                    // So did a first tree of its own that lacks the
                    // remembered item; a rebuild's open answers the user's
                    // Escape and is no such tree.
                    if gadget_initiated && !found {
                        open.host_moved = true;
                    }
                }
                if subscribes_selection && !open.subscribes_selection {
                    // The first tree that asks for the selection hears it.
                    open.told_selection = None;
                }
                open.subscribes_selection = subscribes_selection;
                self.tell_view_selection(None, Some(&*window), cx);
                if tree_arrived {
                    // A new tree asks the pictures the pool refused again.
                    self.content_images
                        .update(cx, |images, cx| images.ask_refused_again(cx));
                }
                self.apply_view_effects(id, effects, stamp, gadget_initiated, window, cx);
            }
            ViewMessage::Failed { reason, .. } => {
                let back = self
                    .view
                    .as_ref()
                    .is_some_and(|open| open.rebuild || stacks(&open.activation));
                // Nothing opened. A view typed or a shortcut asked for
                // leaves the field its text.
                self.view = None;
                let name = gadget_effects::gadget_name(&gadget, cx);
                let line = FooterLine::error(format!("{name}: {reason}"));
                if back {
                    // The level the view would have covered, or that a
                    // rebuild could not show, gives way to the one below.
                    self.go_back(window, cx);
                }
                self.footer_line = Some(line);
            }
            ViewMessage::Ended { reason, .. } => {
                self.confirm = None;
                let ended = self.view.take();
                let name = gadget_effects::gadget_name(&gadget, cx);
                let noticed = self.crash_noticed(&gadget, cx);
                let line = end_line(reason, &name, noticed).map(FooterLine::error);
                self.return_to_bottom(ended.map(|open| open.activation), window, cx);
                self.footer_line = line;
            }
        }
    }

    /// The effects of a call of session `id` (3.5.8). An effect with the
    /// stamp of an older interaction than the latest is dropped: the user
    /// has moved on. The counter is read once, so a `set-query` that does
    /// not count as an interaction leaves the next effect current. Once an
    /// effect closed the session or replaced it, the rest belongs to a
    /// view that no longer shows and goes.
    fn apply_view_effects(
        &mut self,
        id: u64,
        effects: Vec<torchsnap_gadget_ui::Effect>,
        stamp: Option<UserStamp>,
        gadget_initiated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use torchsnap_gadget_ui::Effect;
        let latest = session::interaction(cx).current();
        let current = stamp.is_some_and(|stamp| stamp.value == latest);
        for effect in effects {
            let Some(open) = self.view.as_ref().filter(|open| open.session.id == id) else {
                log::debug!(
                    "dropped the {} of the closed view session {id}",
                    effect.name()
                );
                return;
            };
            let gadget = open.session.gadget.clone();
            match effect {
                Effect::ShowMessage(text) if stamp.is_none() || current => {
                    let name = gadget_effects::gadget_name(&gadget, cx);
                    self.footer_line = Some(FooterLine::error(format!("{name}: {text}")));
                }
                // The host judged `close` by the call alone; what it does
                // here decides whether it needs the user's latest stamp.
                Effect::CloseView => self.close_asked(current, window, cx),
                Effect::SetQuery(text) if current => self.set_view_query(&text, window, cx),
                Effect::Select(target) if current => {
                    self.select_asked(&target, gadget_initiated, window, cx);
                }
                Effect::Dismiss if current => cx.defer(session::dismiss),
                Effect::OpenSettings if current => {
                    cx.defer(move |cx| {
                        // `open` logs a failure itself.
                        torchsnap_base::best_effort::discard(
                            registry::open(
                                OpenRequest::Settings {
                                    section: Some(gadget.to_string()),
                                },
                                cx,
                            ),
                            "open logs its own failure",
                        );
                    });
                }
                Effect::OpenView(request) if current => {
                    let stamp = stamp.expect("a current effect has a stamp");
                    self.open_requested_view(
                        RequestedView {
                            gadget,
                            view: request.view,
                            argument: request.argument,
                            query: request.query.unwrap_or_default(),
                        },
                        OpenOrigin::View,
                        stamp,
                        window,
                        cx,
                    );
                }
                other => log::debug!(
                    "dropped the {} of {gadget}'s view: the user did something since",
                    other.name()
                ),
            }
        }
    }

    /// A view's `close`: what Escape would do at the view with its query
    /// empty, by the Prefix table whatever the user's Escape setting, so a
    /// gadget's close never closes the launcher where Escape would not.
    /// Going back a level needs no stamp, as it leaves the user in the
    /// launcher; closing the launcher or the typed prefix needs the user's
    /// latest one.
    fn close_asked(&mut self, current: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.view else {
            return;
        };
        let outcome = escape::escape_outcome(&EscapeState {
            overlay_open: false,
            focus_in_surface: false,
            field_empty: false,
            query_after_prefix: "",
            field_differs: false,
            activation: &open.activation,
            mode: escape::EscapeMode::Prefix,
        });
        match outcome {
            EscapeOutcome::Back => self.go_back(window, cx),
            EscapeOutcome::Dismiss if current => cx.defer(session::dismiss),
            EscapeOutcome::RemovePrefix if current => {
                self.input
                    .update(cx, |input, cx| input.set_text("", window, cx));
            }
            other => log::debug!("dropped a view's close to {other:?}: the user moved on"),
        }
    }

    /// A view's `set-query`: the field shows the text after the view's
    /// prefix, as if typed, without routing it, and the view hears it as
    /// an unstamped `query-changed`, which is no interaction of the user.
    fn set_view_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut() else {
            return;
        };
        let text = single_line(text);
        open.query.clone_from(&text);
        let field = open.shown_query();
        open.settle_selection(true);
        open.excerpts.clear();
        let sent =
            session::session(cx)
                .port
                .send(&open.session, ViewInput::Query(text.clone()), None);
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            open.outstanding.sent(seq, now, Some(text));
            open.initial_for = Some(seq);
            self.arm_busy_timer(cx);
        }
        self.write_field(&field, window, cx);
        self.tell_view_selection(None, Some(&*window), cx);
        cx.notify();
    }

    /// A view's `select`: the selection moves to the actionable keyed `key`
    /// in the first stop that holds it. The move holds the dwell when the
    /// gadget's call was its own change, not the answer to the user's input.
    fn select_asked(
        &mut self,
        target: &SelectTarget,
        gadget_initiated: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some(open) = &mut self.view else {
            return;
        };
        let stop = target.stop_key_path.as_deref();
        if !open.keyboard.keyboard.select_key(stop, &target.key) {
            log::debug!(
                "a view's select named {} in {stop:?}, which it does not show",
                target.key
            );
            return;
        }
        open.remembered = None;
        open.host_moved = true;
        open.last_change = Some((now, gadget_initiated));
        self.tell_view_selection(None, Some(window), cx);
        cx.notify();
    }

    /// Runs `slot` of the selected actionable, as the user's `activation`
    /// asked. Nothing runs for a slot it does not fill, and an actionable
    /// that may have changed under the key asks to be pressed again. A
    /// selection still resting reaches the view before the action.
    pub(super) fn run_view_slot(
        &mut self,
        slot: Slot,
        activation: UserActivation,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        // While a confirmation waits its buttons answer; no slot key runs.
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = &self.view else {
            return;
        };
        let Some((version, tree)) = open.painted.clone() else {
            return;
        };
        let Some(ui_tree_path) = open.selected_ui_tree_path(window) else {
            return;
        };
        self.run_view_action(
            (version, &tree),
            &ui_tree_path,
            slot,
            activation,
            window,
            cx,
        );
    }

    /// Runs `slot` of the actionable at `ui_tree_path` of `tree`, the tree of its
    /// version, or asks first for a destructive action, or holds it back
    /// while the tree may have changed under the user. `window` decides the
    /// selection the dwell goes by.
    fn run_view_action(
        &mut self,
        (version, tree): (u64, &ViewTree),
        ui_tree_path: &str,
        slot: Slot,
        activation: UserActivation,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some((action, entry)) = tree.actions.action(ui_tree_path, slot) else {
            return;
        };
        let Some(open) = &mut self.view else {
            return;
        };
        if open.in_dwell(now, window) {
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
        open.user_input(now);
        // Read from the settings model, so a switch flipped a moment ago
        // counts before it is saved.
        let asks = session::session(cx)
            .settings
            .read(cx)
            .get::<torchsnap_base::settings::keys::ConfirmDestructive>();
        if action.destructive && asks {
            let title = entry.label.as_str().to_owned();
            let label = slots::action_label(
                &Action {
                    slot,
                    label: action.label.clone(),
                    destructive: true,
                },
                &title,
            );
            self.ask(
                Confirmation {
                    slot,
                    label,
                    title,
                    target: ConfirmTarget::ViewActionable {
                        version,
                        path: ui_tree_path.to_owned(),
                        key: entry.key.clone(),
                        shown: node_at(&tree.tree, ui_tree_path)
                            .cloned()
                            .unwrap_or_else(|| {
                                Primitive::from(torchsnap_ui_kit::primitives::DivProps::default())
                            }),
                    },
                },
                cx,
            );
            return;
        }
        let Some(open) = &self.view else {
            return;
        };
        let id = open.session.id;
        self.send_held_selection(id, cx);
        let Some(open) = self.view.as_ref() else {
            return;
        };
        let ran = session::session(cx).port.activate(
            &open.session,
            version,
            ui_tree_path,
            slot,
            activation,
        );
        if !ran {
            log::debug!("the host dropped the activation of {ui_tree_path} in view session {id}");
        }
    }

    /// Runs the destructive action that waited on an actionable of the
    /// view, as the user's fresh `activation` confirmed it. It runs on the
    /// tree painted now: a tree that changed the actionable ended the
    /// question, so it still shows and runs as when the question opened,
    /// while the host may have dropped the table of that older version once
    /// a newer one was painted.
    fn confirm_view_action(
        &mut self,
        slot: Slot,
        (version, path): (u64, String),
        activation: UserActivation,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some(open) = &mut self.view else {
            return;
        };
        open.user_input(now);
        let id = open.session.id;
        self.send_held_selection(id, cx);
        let Some(open) = self.view.as_ref() else {
            return;
        };
        let version = open
            .painted
            .as_ref()
            .filter(|(_, tree)| tree.actions.action(&path, slot).is_some())
            .map_or(version, |(painted, _)| *painted);
        let ran =
            session::session(cx)
                .port
                .activate(&open.session, version, &path, slot, activation);
        if !ran {
            log::debug!("the host dropped the confirmed activation of {path} in view session {id}");
        }
    }

    /// A click or key press on link `index` of the markdown at `path` of
    /// session `session`'s tree `version` in `window`: the host opens it if
    /// the gadget may open its scheme. A tree that changed under the user
    /// holds it back as it holds the slots.
    pub(super) fn open_view_link(
        &mut self,
        session: u64,
        version: u64,
        path: &str,
        index: usize,
        window: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        // A click drawn by a view that is no longer shown, or one a
        // pending confirmation covers, opens nothing.
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == session) else {
            return;
        };
        if open.in_dwell(now, window) {
            // The footer clears itself on input, after the input ran, so
            // the line is set once that is over.
            cx.spawn(async move |this, cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                    this.footer_line = Some(FooterLine::warning(CHANGED_NOTICE));
                    cx.notify();
                }));
            })
            .detach();
            return;
        }
        open.user_input(now);
        #[expect(
            clippy::disallowed_methods,
            reason = "the click is the user's input that runs the view's action"
        )]
        let activation = UserActivation::from_user_input(session::interaction(cx).bump());
        let Some(open) = self.view.as_ref() else {
            return;
        };
        if !session::session(cx).port.open_view_link(
            &open.session,
            version,
            path,
            index,
            activation,
        ) {
            log::debug!(
                "the host did not open link {index} of {path} in view session {}",
                open.session.id
            );
        }
    }

    /// Asks `confirmation` before its destructive action runs. Its dialog
    /// opens with the action's button selected.
    pub(super) fn ask(&mut self, confirmation: Confirmation, cx: &mut Context<Self>) {
        self.confirm_keys.open(&confirmation);
        self.confirm = Some(confirmation);
        cx.notify();
    }

    /// The confirmation's action button: pressing it is the user's input
    /// that confirms.
    pub(super) fn click_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The actionable must show and run as when the question opened, in
        // the tree painted now; otherwise the question ends unanswered.
        if !self.confirmation_holds_on_painted() {
            self.confirm = None;
            cx.notify();
            return;
        }
        let Some(confirmation) = self.confirm.take() else {
            return;
        };
        match confirmation.target {
            ConfirmTarget::ViewActionable { version, path, .. } => {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the key press is the user's input that confirms the view's action"
                )]
                let activation = UserActivation::from_user_input(session::interaction(cx).bump());
                self.confirm_view_action(confirmation.slot, (version, path), activation, cx);
            }
            ConfirmTarget::Row(entry) => {
                self.execute(Runnable::row(&entry), confirmation.slot, window, cx);
            }
        }
        cx.notify();
    }

    /// Closes the confirmation without running its action.
    pub(super) fn cancel_confirmation(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
        }
    }

    /// The launcher paints the open view in `window`: a tree it did not
    /// paint before is reported, so the host drops the action tables of
    /// older ones.
    pub(super) fn paint_view(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        let Some(version) = open.paint(window) else {
            return;
        };
        // A question asked on the tree painted before ends unanswered when
        // the stop reads or runs otherwise in this one.
        if !self.confirmation_holds_on_painted() {
            self.confirm = None;
        }
        if let Some(open) = self.view.as_ref() {
            session::session(cx)
                .port
                .report_painted(&open.session, version);
        }
    }

    /// Whether a waiting question about a view's actionable is still about
    /// the actionable as the painted tree has it. A question about a row,
    /// or none, holds.
    fn confirmation_holds_on_painted(&self) -> bool {
        let Some(Confirmation {
            target: ConfirmTarget::ViewActionable { path, shown, .. },
            ..
        }) = &self.confirm
        else {
            return true;
        };
        self.view
            .as_ref()
            .and_then(|open| open.painted.as_ref())
            .is_some_and(|(_, tree)| node_at(&tree.tree, path) == Some(shown))
    }

    /// Whether the launcher's notice already names `gadget`'s crash.
    fn crash_noticed(&self, gadget: &GadgetId, cx: &Context<Self>) -> bool {
        self.notice.is_some()
            && self.gadgets.as_ref().is_some_and(|model| {
                model
                    .read(cx)
                    .crashed_gadgets()
                    .iter()
                    .any(|(id, _)| id == gadget)
            })
    }

    /// Whether the view shows as busy now.
    pub(super) fn view_busy(&self, cx: &Context<Self>) -> bool {
        let now = cx.background_executor().now();
        self.view
            .as_ref()
            .is_some_and(|open| open.outstanding.busy(now))
    }
}

#[cfg(test)]
#[path = "view_session_tests.rs"]
mod tests;
