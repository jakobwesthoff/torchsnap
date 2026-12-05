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

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Task, Window};
use torchsnap_core::gadgets::UserStamp;
use torchsnap_gadget_ui::filter::Filtered;

use super::actions::Step;
use super::escape::Activation;
use super::view_stops::{self, StopGeometry, StopKey};
use super::{FooterLine, Launcher, gadget_effects, session};
use crate::ports::launcher::{
    OpenViewRequest, Route, ViewEnd, ViewInput, ViewMessage, ViewSession, ViewTree,
};
use crate::shared::gadget_view::{self, ListLayout, SurfaceMeasure, SurfaceStop};
use crate::shared::launcher_parts::slots::FooterState;

/// How long a view may work on what the user sent before the launcher
/// shows that it is busy.
pub(super) const BUSY_AFTER: Duration = Duration::from_millis(150);

/// How long the selection rests on a stop before the view hears of it,
/// so arrowing through a list sends one `selection-changed`, not one per
/// row.
pub(super) const SELECTION_REST: Duration = Duration::from_millis(50);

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
            .is_some_and(|since| now.saturating_duration_since(since) >= BUSY_AFTER)
    }
}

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
    pub(super) gadget: String,
    pub(super) view: String,
    pub(super) argument: Option<String>,
    pub(super) query: String,
    /// The interaction that opened it; `None` for a rebuild.
    pub(super) stamp: Option<UserStamp>,
    /// The view stack went back to the view.
    pub(super) rebuild: bool,
    pub(super) activation: Activation,
    /// The stop to select in the first tree, when it holds it.
    pub(super) remembered: Option<StopKey>,
}

/// The view the launcher shows.
pub(super) struct OpenedView {
    pub(super) session: ViewSession,
    pub(super) view: String,
    pub(super) argument: Option<String>,
    pub(super) activation: Activation,
    /// The view stack went back to this view.
    pub(super) rebuild: bool,
    /// The stop the view had selected when the stack left it, selected
    /// again in the first tree if it holds it.
    pub(super) remembered: Option<StopKey>,
    /// The text after the prefix.
    pub(super) query: String,
    /// The last good tree and its version.
    pub(super) tree: Option<(u64, Arc<ViewTree>)>,
    /// The query the last good tree answered.
    tree_query: Option<String>,
    pub(super) trouble: Option<ViewTrouble>,
    pub(super) outstanding: Outstanding,
    pub(super) selected: Option<StopKey>,
    /// The selected stop's place among the stops, where a key that leaves
    /// the tree clamps to.
    selected_position: usize,
    /// How far the view is scrolled, in points.
    pub(super) scroll: f32,
    /// The view's layout as the last frame laid it out.
    pub(super) measure: SurfaceMeasure,
    /// What the matcher kept of the list, for the query and tree version
    /// it was filtered for.
    filtered: Option<(String, u64, Option<Arc<Filtered>>)>,
    /// The view's subscriptions ask for the selection.
    subscribes_selection: bool,
    /// The selection the view was last told of, or waits to be told of.
    told_selection: Option<Option<String>>,
    /// Sends the selection once it rested for [`SELECTION_REST`].
    rest: Option<Task<()>>,
    /// Draws the busy indicator once [`BUSY_AFTER`] has passed.
    busy_timer: Option<Task<()>>,
    /// Hands the session's messages to the launcher.
    _pump: Task<()>,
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
            self.tree = Some((version, tree));
            self.tree_query = answered.clone().or_else(|| Some(self.query.clone()));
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

    /// What the matcher keeps of the list for the current query; `None`
    /// for a list the gadget filters.
    pub(super) fn filtered(&mut self) -> Option<Arc<Filtered>> {
        let (version, tree) = self.tree.as_ref()?;
        let fresh = self
            .filtered
            .as_ref()
            .is_some_and(|(query, filtered_version, _)| {
                *query == self.query && filtered_version == version
            });
        if !fresh {
            let filtered = tree
                .collection()
                .and_then(|collection| collection.filter_by(&self.query))
                .map(Arc::new);
            self.filtered = Some((self.query.clone(), *version, filtered));
        }
        self.filtered
            .as_ref()
            .and_then(|(_, _, filtered)| filtered.clone())
    }

    /// The shown list's order and geometry.
    pub(super) fn layout(&mut self) -> Option<ListLayout> {
        let filtered = self.filtered();
        let tree = self.shown_tree()?;
        let collection = tree.collection()?;
        Some(gadget_view::list_layout(collection, filtered.as_deref()))
    }

    /// The stops of the shown tree, in order.
    pub(super) fn stops(&mut self) -> (Vec<StopKey>, Option<ListLayout>) {
        let filtered = self.filtered();
        let layout = self.layout();
        let stops = match self.shown_tree() {
            Some(tree) => view_stops::stops(tree, layout.as_ref(), filtered.as_deref()),
            None => Vec::new(),
        };
        (stops, layout)
    }

    /// Puts the selection where it belongs after the tree or the query
    /// changed: on the initial stop for a new query or the first tree,
    /// else on the same key, or where it was when the key went.
    pub(super) fn settle_selection(&mut self, reset: bool) {
        let (stops, _) = self.stops();
        let tree = self.shown_tree().cloned();
        let selected = match (&self.selected, tree) {
            (Some(selected), _) if !reset => {
                view_stops::follow(selected, self.selected_position, &stops)
            }
            (_, Some(tree)) => view_stops::initial_stop(&tree, &stops),
            (_, None) => None,
        };
        self.selected_position = selected
            .as_ref()
            .and_then(|selected| stops.iter().position(|stop| stop == selected))
            .unwrap_or(0);
        self.selected = selected;
    }

    /// Selects `stop` when the shown tree holds it.
    fn select_if_present(&mut self, stop: StopKey) {
        let (stops, _) = self.stops();
        if let Some(position) = stops.iter().position(|candidate| *candidate == stop) {
            self.selected_position = position;
            self.selected = Some(stop);
        }
    }

    /// The stop the surface draws as selected.
    pub(super) fn surface_selection(&self) -> Option<SurfaceStop> {
        let tree = self.shown_tree()?;
        view_stops::surface_stop(self.selected.as_ref()?, tree)
    }

    /// The footer for the selected stop: its filled slots.
    pub(super) fn footer_state(&self) -> FooterState {
        let found = self
            .selected
            .as_ref()
            .zip(self.shown_tree())
            .and_then(|(stop, tree)| view_stops::stop_actions(stop, tree));
        found
            .map(|(actions, title)| FooterState::for_entry(&actions, &title))
            .unwrap_or_default()
    }

    pub(super) fn trouble_line(&self) -> Option<&str> {
        match &self.trouble {
            Some(ViewTrouble::Refused(line) | ViewTrouble::RefusedForNewQuery(line)) => Some(line),
            None => None,
        }
    }
}

/// The footer line for a session that ended without the launcher
/// closing it. A gadget turned off by the user says nothing; a crash the
/// launcher's notice already names needs no second line.
pub(super) fn end_line(reason: ViewEnd, name: &str, crash_noticed: bool) -> Option<String> {
    match reason {
        ViewEnd::Crashed if crash_noticed => None,
        ViewEnd::Crashed => Some(format!("{name}: stopped working")),
        ViewEnd::Disabled => None,
        ViewEnd::Failed => Some(format!("{name}: could not continue")),
    }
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
            self.send_view_query(text, cx);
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
                    self.send_view_query(after, cx);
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
        };
        let opened = session::session(cx).port.open_view(
            request,
            Box::new(move |message| {
                // A send error means the launcher closed the view.
                torchsnap_core::best_effort::discard(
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
                self.footer_line = Some(FooterLine::error(format!(
                    "{name}: the view could not open"
                )));
                cx.notify();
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
        self.view = Some(OpenedView {
            session,
            view,
            argument,
            activation,
            rebuild,
            remembered,
            query,
            tree: None,
            tree_query: None,
            trouble: None,
            outstanding: Outstanding::opened(now),
            selected: None,
            selected_position: 0,
            scroll: 0.0,
            measure: SurfaceMeasure {
                list_top: 0.0,
                inline: None,
                height: 0.0,
            },
            filtered: None,
            subscribes_selection: false,
            told_selection: None,
            rest: None,
            busy_timer: Some(self.busy_timer(cx)),
            _pump: pump,
        });
        cx.notify();
    }

    /// A task that redraws once the view has worked for [`BUSY_AFTER`],
    /// so the busy indicator shows.
    fn busy_timer(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY_AFTER).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
        })
    }

    fn send_view_query(&mut self, query: String, cx: &mut Context<Self>) {
        let stamp = session::interaction(cx).bump();
        let Some(open) = &mut self.view else {
            return;
        };
        open.query.clone_from(&query);
        // A new query selects its initial stop again.
        open.settle_selection(true);
        open.scroll = 0.0;
        let sent = session::session(cx).port.send(
            &open.session,
            ViewInput::Query(query.clone()),
            Some(stamp),
        );
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            let idle = open.outstanding.waiting_since().is_none();
            open.outstanding.sent(seq, now, Some(query));
            if idle {
                let timer = self.busy_timer(cx);
                if let Some(open) = &mut self.view {
                    open.busy_timer = Some(timer);
                }
            }
        }
        self.tell_view_selection(None, cx);
        cx.notify();
    }

    /// Tells the view where the selection rests, once it rested for
    /// [`SELECTION_REST`] and only when the view asks for it and the key
    /// changed. `stamp` is the user's move, `None` for a move of the host.
    pub(super) fn tell_view_selection(&mut self, stamp: Option<UserStamp>, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        if !open.subscribes_selection {
            return;
        }
        let selection = open.selected.as_ref().and_then(StopKey::selection);
        if open.told_selection.as_ref() == Some(&selection) {
            return;
        }
        open.told_selection = Some(selection.clone());
        let id = open.session.id;
        // A newer selection drops the task of the older one.
        open.rest = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SELECTION_REST).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.send_view_selection(id, selection, stamp, cx);
            }));
        }));
    }

    fn send_view_selection(
        &mut self,
        id: u64,
        selection: Option<String>,
        stamp: Option<UserStamp>,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == id) else {
            return;
        };
        let sent =
            session::session(cx)
                .port
                .send(&open.session, ViewInput::Selected(selection), stamp);
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            open.outstanding.sent(seq, now, None);
        }
    }

    /// Moves the view's selection by one key press.
    pub(super) fn move_view_selection(
        &mut self,
        step: Step,
        stamp: UserStamp,
        cx: &mut Context<Self>,
    ) {
        let room = self.view_room();
        let Some(open) = &mut self.view else {
            return;
        };
        let (stops, layout) = open.stops();
        let geometry = StopGeometry {
            stops: &stops,
            layout: layout.as_ref(),
            measure: open.measure,
        };
        let target = match (step, &open.selected) {
            (Step::Next, selected) => view_stops::step(&stops, selected.as_ref(), 1),
            (Step::Previous, selected) => view_stops::step(&stops, selected.as_ref(), -1),
            (Step::PageDown, Some(selected)) => geometry.page_down(selected, room),
            (Step::PageUp, Some(selected)) => geometry.page_up(selected, room),
            (Step::PageDown | Step::PageUp, None) => stops.first().cloned(),
        };
        let Some(target) = target else {
            return;
        };
        open.scroll = geometry.scroll_to_show(&target, open.scroll, room);
        // A move before the first tree overrides the stop remembered for it.
        open.remembered = None;
        open.selected_position = stops.iter().position(|stop| *stop == target).unwrap_or(0);
        open.selected = Some(target);
        self.tell_view_selection(Some(stamp), cx);
        cx.notify();
    }

    /// The pointer arrived on a stop of the view: it takes the selection.
    pub(super) fn hover_view_stop(&mut self, stop: SurfaceStop, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        let Some(key) = open
            .shown_tree()
            .and_then(|tree| view_stops::stop_of(stop, tree))
        else {
            return;
        };
        if open.selected.as_ref() == Some(&key) {
            return;
        }
        let (stops, _) = open.stops();
        open.selected_position = stops
            .iter()
            .position(|candidate| *candidate == key)
            .unwrap_or(0);
        open.selected = Some(key);
        let stamp = session::interaction(cx).bump();
        self.tell_view_selection(Some(stamp), cx);
        cx.notify();
    }

    /// The wheel scrolls the view as one, within its height.
    pub(super) fn scroll_view(&mut self, delta: f32, cx: &mut Context<Self>) {
        let room = self.view_room();
        let Some(open) = &mut self.view else {
            return;
        };
        let max = (open.measure.height - room).max(0.0);
        let scroll = (open.scroll + delta).clamp(0.0, max);
        if scroll != open.scroll {
            open.scroll = scroll;
            cx.notify();
        }
    }

    /// The view's layout as GPUI laid it out. A layout that differs from
    /// the known one draws once more, so the rows the room shows follow it.
    pub(super) fn view_measured(&mut self, measure: SurfaceMeasure, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        if open.measure != measure {
            open.measure = measure;
            cx.notify();
        }
    }

    /// The room a view takes: a full page of rows.
    pub(super) fn view_room(&self) -> f32 {
        self.page_rows(self.notice_height(), 0.0) as f32 * torchsnap_ui::list::ListRow::HEIGHT
    }

    /// Ends the view's session, if one shows.
    pub(super) fn close_view(&mut self, cx: &mut Context<Self>) {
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
                ..
            } => {
                let name = gadget_effects::gadget_name(&gadget, cx);
                let Some(open) = self.view.as_mut() else {
                    return;
                };
                let first_tree = open.tree.is_none() && tree.is_some();
                let line = open.apply_update(version, tree, refused, failed, covered, &name);
                if let Some(line) = line {
                    self.footer_line = Some(FooterLine::error(line));
                }
                open.settle_selection(first_tree);
                if first_tree && let Some(remembered) = open.remembered.take() {
                    open.select_if_present(remembered);
                }
                if subscribes_selection && !open.subscribes_selection {
                    // The first tree that asks for the selection hears it.
                    open.told_selection = None;
                }
                open.subscribes_selection = subscribes_selection;
                self.tell_view_selection(None, cx);
                self.open_views_asked(&gadget, effects, stamp, window, cx);
            }
            ViewMessage::Failed { reason, .. } => {
                let rebuild = self.view.as_ref().is_some_and(|open| open.rebuild);
                // Nothing opened; the field keeps its text.
                self.view = None;
                let name = gadget_effects::gadget_name(&gadget, cx);
                let line = FooterLine::error(format!("{name}: {reason}"));
                if rebuild {
                    // The level the stack went back to cannot show: one
                    // more level back.
                    self.go_back(window, cx);
                }
                self.footer_line = Some(line);
            }
            ViewMessage::Ended { reason, .. } => {
                let ended = self.view.take();
                let name = gadget_effects::gadget_name(&gadget, cx);
                let noticed = self.crash_noticed(&gadget, cx);
                let line = end_line(reason, &name, noticed).map(FooterLine::error);
                self.return_to_bottom(ended.map(|open| open.activation), window, cx);
                self.footer_line = line;
            }
        }
    }

    /// Opens the view a view's call asked for with `open-view`, when the
    /// call answers the user's latest interaction.
    fn open_views_asked(
        &mut self,
        gadget: &str,
        effects: Vec<torchsnap_gadget_ui::Effect>,
        stamp: Option<UserStamp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let latest = session::interaction(cx).current();
        let Some(stamp) = stamp.filter(|stamp| stamp.value == latest) else {
            return;
        };
        let asked = effects.into_iter().find_map(|effect| match effect {
            torchsnap_gadget_ui::Effect::OpenView(request) => Some(request),
            _ => None,
        });
        if let Some(request) = asked {
            self.open_requested_view(
                super::view_stack::RequestedView {
                    gadget: gadget.to_owned(),
                    view: request.view,
                    argument: request.argument,
                    query: request.query.unwrap_or_default(),
                },
                super::view_stack::OpenOrigin::View,
                stamp,
                window,
                cx,
            );
        }
    }

    /// Whether the launcher's notice already names `gadget`'s crash.
    fn crash_noticed(&self, gadget: &str, cx: &Context<Self>) -> bool {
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
#[path = "view_tests.rs"]
mod tests;
