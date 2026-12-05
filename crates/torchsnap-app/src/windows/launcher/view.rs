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
use torchsnap_ui::scroll::scrollbar::Metrics;
use torchsnap_ui::scroll::source::ScrollSource;
use torchsnap_ui::text::text_field::ActiveOption;

use super::actions::Step;
use super::announce::VIEW_SPEECH_WINDOW;
use super::confirm::{ConfirmTarget, Confirmation};
use super::escape::{self, Activation, EscapeOutcome, EscapeState};
use super::gadget_view::{self, ListLayout, SurfaceMeasure, SurfaceStop};
use super::view_stack::{OpenOrigin, RequestedView};
use super::view_stops::{self, StopGeometry, StopKey, ViewStops};
use super::{
    CHANGE_DWELL, CHANGED_NOTICE, FooterLine, Launcher, Runnable, announce, gadget_effects, session,
};
use crate::ports::launcher::{Action, ActionSlot};
use crate::ports::launcher::{
    OpenViewRequest, Route, ViewEnd, ViewImages, ViewInput, ViewMarkdown, ViewMessage, ViewRefused,
    ViewSession, ViewTree, ViewWindow,
};
use crate::shared::launcher_parts::slots::{self, FooterState};
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::views::activation::UserActivation;

/// How long a view may work on what the user sent before the launcher
/// shows that it is busy.
pub(super) const BUSY_AFTER: Duration = Duration::from_millis(150);

/// How long the selection rests on a stop before the view hears of it,
/// so arrowing through a list sends one `selection-changed`, not one per
/// row.
pub(super) const SELECTION_REST: Duration = Duration::from_millis(50);

/// How long a place the room shows may wait for its item before it draws a
/// stand-in. A window that arrives within it draws its items with no
/// stand-in drawn first.
pub(super) const STAND_IN_AFTER: Duration = Duration::from_millis(120);

/// The view's scroll as the scrollbar's source. The scrollbar has no access
/// to the launcher, so it reads the metrics the launcher's last render left
/// here and leaves the offset a drag or a track click asks for, which the
/// launcher's next render applies; the scrollbar's own notify brings that
/// render about.
#[derive(Clone, Default)]
pub(super) struct ViewScrollbar(std::rc::Rc<std::cell::RefCell<ViewScrollbarState>>);

#[derive(Default)]
struct ViewScrollbarState {
    metrics: Option<Metrics>,
    asked: Option<f32>,
}

impl ViewScrollbar {
    /// The offset the scrollbar asked for since the last call.
    pub(super) fn take_asked(&self) -> Option<f32> {
        self.0.borrow_mut().asked.take()
    }

    pub(super) fn set_metrics(&self, metrics: Metrics) {
        self.0.borrow_mut().metrics = Some(metrics);
    }
}

impl ScrollSource for ViewScrollbar {
    fn metrics(&self) -> Metrics {
        let state = self.0.borrow();
        let metrics = state.metrics.unwrap_or(Metrics {
            content: 0.0,
            viewport: 0.0,
            offset: 0.0,
        });
        Metrics {
            offset: state.asked.unwrap_or(metrics.offset),
            ..metrics
        }
    }

    fn set_offset(&self, offset: f32) {
        let mut state = self.0.borrow_mut();
        let most = state.metrics.map_or(0.0, |metrics| metrics.max_offset());
        state.asked = Some(offset.clamp(0.0, most));
    }
}

/// What [`OpenedView::windowed_places`] finds, as places of the whole list.
struct WindowedPlaces {
    visible: std::ops::Range<u32>,
    held: std::ops::Range<u32>,
    total: u32,
}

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
    /// The image bytes the session holds, as of its last update.
    pub(super) images: ViewImages,
    /// The parsed markdown of the newest tree, as of the last update.
    pub(super) markdown: ViewMarkdown,
    /// The query the last good tree answered.
    tree_query: Option<String>,
    pub(super) trouble: Option<ViewTrouble>,
    pub(super) outstanding: Outstanding,
    pub(super) selected: Option<StopKey>,
    /// The input of the newest query, by its sequence number: the tree that
    /// answers it selects its own initial stop, unless the user moved first.
    initial_for: Option<u64>,
    /// The selected stop's place among the stops, where a key that leaves
    /// the tree clamps to.
    selected_position: usize,
    /// The selected item's place in the whole list, so a window that no
    /// longer holds it keeps it selected.
    selected_index: Option<usize>,
    /// The window of the long list last asked for and not yet answered, so
    /// the same places are not asked for twice.
    asked_window: Option<(u32, u32)>,
    /// The last window the gadget sent held fewer places than the one
    /// asked for, though the list has them: the next ask leaves out the
    /// page above the visible places.
    short_window: bool,
    /// Since when the room shows a place the tree does not hold.
    pub(super) missing_since: Option<Instant>,
    /// The scrollbar beside the view's room.
    pub(super) scrollbar: ViewScrollbar,
    /// The scroll of the detail the surface shows, for Ctrl+D and Ctrl+U.
    pub(super) detail_scroll: gadget_view::DetailScroll,
    /// The host of the view's markdown link that has focus.
    pub(super) link_focus: gadget_view::LinkFocus,
    /// Draws the stand-ins once a place has waited [`STAND_IN_AFTER`].
    stand_in_timer: Option<Task<()>>,
    /// How far the view is scrolled, in points.
    pub(super) scroll: f32,
    /// The view's layout as the last frame laid it out.
    pub(super) measure: SurfaceMeasure,
    /// The height of the area the view is drawn in, as the last frame laid
    /// it out; `None` before the first frame. The rows the view builds and
    /// asks for follow it.
    viewport: Option<f32>,
    /// What the matcher kept of the list, for the query and tree version
    /// it was filtered for.
    filtered: Option<(String, u64, Option<Arc<Filtered>>)>,
    /// The view's subscriptions ask for the selection.
    subscribes_selection: bool,
    /// The selection the view was last told of, or waits to be told of.
    told_selection: Option<Option<String>>,
    /// The selection waiting for its rest, with the stamp of the move.
    held_selection: Option<(Option<String>, Option<UserStamp>)>,
    /// Sends the held selection once it rested for [`SELECTION_REST`].
    rest: Option<Task<()>>,
    /// The tree the launcher painted last, by its version.
    painted: Option<(u64, Arc<ViewTree>)>,
    /// The selected stop as it read or ran otherwise in a painted tree the
    /// gadget made on its own, and when that tree arrived. A later
    /// tree that leaves the stop as it is does not end the dwell.
    selected_changed: Option<(StopKey, Instant)>,
    /// When an update last changed what the view shows, by a new tree or
    /// a `select`, and whether the gadget made that change on its own.
    last_change: Option<(Instant, bool)>,
    /// When the user last typed, moved, pointed or ran something here.
    input_at: Option<Instant>,
    /// Something other than the user moved the selection since their last
    /// input: a `select`, or a tree the gadget made on its own that took
    /// the selected key away.
    host_moved: bool,
    /// What the view's announcer says now, and since when.
    pub(super) spoken: Option<(String, Instant)>,
    /// Speaks a change that came within [`VIEW_SPEECH_WINDOW`] of the last
    /// announcement, once the window is over.
    speech_timer: Option<Task<()>>,
    /// Draws the busy indicator once [`BUSY_AFTER`] has passed.
    busy_timer: Option<Task<()>>,
    /// The launcher hid and closed the session in the host. The view stays
    /// drawn while the window fades out and hears nothing more.
    pub(super) closed: bool,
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
        let width = self.list_width();
        let tree = self.shown_tree()?;
        let collection = tree.collection()?;
        Some(gadget_view::list_layout(
            collection,
            filtered.as_deref(),
            width,
        ))
    }

    /// The width the shown list fills: the card's, or with a split its
    /// pane's share of it.
    pub(super) fn list_width(&self) -> f32 {
        self.shown_tree()
            .and_then(|tree| tree.split())
            .map_or(gadget_view::LIST_WIDTH, |split| {
                gadget_view::LIST_WIDTH * split.share().fraction()
            })
    }

    /// The stops of the shown tree, in order.
    pub(super) fn stops(&mut self) -> (ViewStops, Option<ListLayout>) {
        let filtered = self.filtered();
        let layout = self.layout();
        let stops = match self.shown_tree() {
            Some(tree) => view_stops::stops(tree, layout.as_ref(), filtered.as_deref()),
            None => ViewStops::default(),
        };
        let stops = match (&self.selected, self.selected_index) {
            (Some(StopKey::Item(key)), Some(index)) => stops.knowing(key, index),
            _ => stops,
        };
        (stops, layout)
    }

    /// Whether the shown detail is taller than its pane.
    pub(super) fn detail_overflows(&self) -> bool {
        self.detail_scroll.borrow().overflows()
    }

    /// Scrolls the shown detail half its height, down for `down`.
    pub(super) fn scroll_detail(&self, down: bool, cx: &mut gpui::App) {
        self.detail_scroll.borrow().scroll_half_page(down, cx);
    }

    /// Whether the shown list is a grid, which has a caption under the room.
    pub(super) fn shows_grid(&self) -> bool {
        self.shown_tree()
            .and_then(|tree| tree.collection())
            .is_some_and(|collection| {
                matches!(
                    collection.layout(),
                    torchsnap_gadget_ui::ui::CollectionLayout::Grid(..)
                )
            })
    }

    /// How many columns the shown list has: a grid's, 1 for rows. It does
    /// not depend on the matcher, so it needs no layout.
    pub(super) fn columns(&self) -> u32 {
        let Some(collection) = self.shown_tree().and_then(|tree| tree.collection()) else {
            return 1;
        };
        match collection.layout() {
            torchsnap_gadget_ui::ui::CollectionLayout::Rows(_) => 1,
            torchsnap_gadget_ui::ui::CollectionLayout::Grid(size, aspect) => {
                torchsnap_gadget_ui::ui::geometry::GridGeometry::fit(
                    gadget_view::LIST_WIDTH - 2.0 * torchsnap_gadget_ui::ui::layout::GRID_INSET,
                    size,
                    aspect,
                )
                .columns
            }
            // A layout the host does not know yet reads as a plain list.
            _ => 1,
        }
    }

    /// The view's whole height and the furthest it scrolls in `room`, as
    /// the stops' geometry knows them.
    fn scroll_extent(&mut self, window_height: f32) -> (f32, f32) {
        let (stops, layout) = self.stops();
        let geometry = StopGeometry {
            stops: &stops,
            layout: layout.as_ref(),
            measure: self.measure,
        };
        let most = geometry.max_scroll(window_height);
        (most + window_height, most)
    }

    /// The height of one wheel line: the shown list's row or cell height,
    /// a single row's without a list.
    pub(super) fn line_height(&mut self) -> f32 {
        self.layout()
            .map_or(torchsnap_ui::list::ListRow::HEIGHT, |layout| {
                layout.geometry.row_height()
            })
    }

    /// Scrolls just enough to show the selected stop in `room`.
    fn scroll_selected_into_view(&mut self, window_height: f32) {
        let (stops, layout) = self.stops();
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let geometry = StopGeometry {
            stops: &stops,
            layout: layout.as_ref(),
            measure: self.measure,
        };
        self.scroll = geometry.scroll_to_show(&selected, self.scroll, window_height);
    }

    /// Selects `stop` at `position` among `stops`.
    fn select(&mut self, stop: Option<StopKey>, position: usize, stops: &ViewStops) {
        self.selected_index = stop.as_ref().and_then(|stop| stops.place(stop));
        self.selected_position = position;
        self.selected = stop;
    }

    /// The window of the long list the shown places need, when they come
    /// within half a page of an edge of what the tree holds that is not the
    /// list's own edge: a page above and below the visible places. `None`
    /// for a list held whole, a tree that answers an older query, or while
    /// the window asked for last still covers the visible places with half
    /// a page to spare.
    fn window_to_ask(&mut self, window_height: f32) -> Option<ViewWindow> {
        let WindowedPlaces {
            visible,
            held,
            total,
        } = self.windowed_places(window_height)?;
        let page = u32::try_from(visible.len()).unwrap_or(u32::MAX).max(1);
        let near_start = held.start > 0 && visible.start < held.start + page / 2;
        let near_end = held.end < total && visible.end + page / 2 > held.end;
        if !near_start && !near_end {
            return None;
        }
        // Scrolling on while the host works on the last ask must not ask
        // again for every point the view moves.
        let needed = visible.start.saturating_sub(page / 2)..(visible.end + page / 2).min(total);
        if let Some((asked_start, asked_count)) = self.asked_window
            && asked_start <= needed.start
            && needed.end <= asked_start + asked_count
        {
            return None;
        }
        let count = page.saturating_mul(3);
        // After a short window the gadget sends fewer places than asked,
        // so a page above the visible ones would push the last of them out
        // again; the ask starts at the first visible place, with the same
        // count. A tree holds one window, so starting past the places it
        // sent would drop the visible ones among them.
        let start = if self.short_window {
            visible.start
        } else {
            visible.start.saturating_sub(page)
        };
        self.asked_window = Some((start, count));
        let selected = match &self.selected {
            Some(StopKey::Item(key)) => Some(key.clone()),
            _ => None,
        };
        Some(ViewWindow {
            start,
            count,
            selected,
            visible,
        })
    }

    /// Whether the shown tree holds fewer places than the window from
    /// `start` of `count` the launcher asked for, though the list has them.
    fn came_short(&self, start: u32, count: u32) -> bool {
        let Some(collection) = self.shown_tree().and_then(|tree| tree.collection()) else {
            return false;
        };
        let expected = count.min(collection.total().saturating_sub(start));
        let delivered = u32::try_from(collection.items().len()).unwrap_or(u32::MAX);
        delivered < expected
    }

    /// The places of a list the gadget sends in windows: those the room
    /// shows and those the shown tree holds. `None` for a list held whole,
    /// one the launcher filters, a tree that answers an older query, or a
    /// room that shows no place of the list.
    fn windowed_places(&mut self, window_height: f32) -> Option<WindowedPlaces> {
        if self.tree_query.as_deref() != Some(self.query.as_str()) {
            return None;
        }
        let layout = self.layout()?;
        let collection = self.shown_tree()?.collection()?;
        if collection.is_whole() || matches!(layout.order, gadget_view::ListOrder::Filtered(_)) {
            return None;
        }
        let list_scroll = (self.scroll - self.measure.list_top).max(0.0);
        let visible = layout
            .geometry
            .items_in(list_scroll..list_scroll + window_height);
        if visible.is_empty() {
            return None;
        }
        let held_start = collection.offset();
        let held_end = held_start + u32::try_from(collection.items().len()).unwrap_or(u32::MAX);
        Some(WindowedPlaces {
            visible,
            held: held_start..held_end,
            total: collection.total(),
        })
    }

    /// Whether the room shows a place the tree does not hold.
    fn misses_shown_places(&mut self, window_height: f32) -> bool {
        self.windowed_places(window_height).is_some_and(|places| {
            places.visible.start < places.held.start || places.visible.end > places.held.end
        })
    }

    /// Whether the places the room shows and the tree does not hold draw
    /// their stand-ins at `now`.
    pub(super) fn stand_ins_due(&mut self, now: Instant, window_height: f32) -> bool {
        self.missing_since
            .is_some_and(|since| now.saturating_duration_since(since) >= STAND_IN_AFTER)
            && self.misses_shown_places(window_height)
    }

    /// Puts the selection where it belongs after the tree or the query
    /// changed: on the initial stop for a new query or the first tree,
    /// else on the same key, or where it was when the key went.
    pub(super) fn settle_selection(&mut self, reset: bool) {
        // The host answers where the selected item stands in the whole
        // list, also when the window does not hold it.
        if let Some(index) = self
            .shown_tree()
            .and_then(|tree| tree.collection())
            .and_then(|collection| collection.selected_index())
            && matches!(self.selected, Some(StopKey::Item(_)))
        {
            self.selected_index = Some(index as usize);
        }
        let (stops, _) = self.stops();
        let tree = self.shown_tree().cloned();
        let selected = match (&self.selected, tree) {
            (Some(selected), _) if !reset => {
                view_stops::follow(selected, self.selected_position, &stops)
            }
            (_, Some(tree)) => view_stops::initial_stop(&tree, &stops),
            (_, None) => None,
        };
        let position = selected
            .as_ref()
            .and_then(|selected| stops.position(selected))
            .unwrap_or(0);
        self.select(selected, position, &stops);
    }

    /// Selects `stop` when the shown tree holds it.
    fn select_if_present(&mut self, stop: StopKey) {
        let (stops, _) = self.stops();
        if let Some(position) = stops.position(&stop) {
            self.select(Some(stop), position, &stops);
        }
    }

    /// The stop the surface draws as selected.
    pub(super) fn surface_selection(&self) -> Option<SurfaceStop> {
        let tree = self.shown_tree()?;
        view_stops::surface_stop(self.selected.as_ref()?, tree)
    }

    /// The filled slots of the selected stop and the title the footer
    /// names them by; none without a selected stop that has actions.
    pub(super) fn selected_actions(&self) -> (Vec<Action>, String) {
        self.selected
            .as_ref()
            .zip(self.shown_tree())
            .and_then(|(stop, tree)| view_stops::stop_actions(stop, tree))
            .unwrap_or_default()
    }

    /// The footer for the selected stop: its filled slots.
    pub(super) fn footer_state(&self) -> FooterState {
        let (actions, title) = self.selected_actions();
        FooterState::for_entry(&actions, &title)
    }

    /// The selected stop as the field's active option: its label, its place
    /// among the stops and their number. The inline, when there is one, is
    /// the first option, the list's items follow, and an empty list's
    /// empty state is an option of its own.
    pub(super) fn active_option(&mut self) -> Option<ActiveOption> {
        let (stops, layout) = self.stops();
        let filtered = self.filtered();
        let tree = Arc::clone(self.shown_tree()?);
        let selected = self.selected.as_ref()?;
        let position = stops.position(selected)?;
        let label = match selected {
            StopKey::Inline(_) => {
                let inline = tree.inline()?;
                gadget_view::inline_label(inline.title(), inline.content())
            }
            StopKey::Item(key) => {
                let held = tree
                    .collection()?
                    .items()
                    .iter()
                    .filter_map(|slot| slot.item())
                    .find(|item| item.key() == key);
                // An item the window no longer holds keeps its option at
                // its known place, read like a place still loading.
                let Some(item) = held else {
                    return Some(ActiveOption {
                        key: format!("\u{0}view/{}/{selected:?}", self.session.id).into(),
                        label: "Loading".into(),
                        position: position + 1,
                        size: stops.len(),
                    });
                };
                let title = match item.title() {
                    "" => gadget_view::UNTITLED,
                    title => title,
                };
                // A cell says where it stands in the grid; its subtitle
                // shows in the caption under the grid.
                let cell_place = layout
                    .as_ref()
                    .filter(|layout| layout.columns() > 1)
                    .zip(stops.list_position(selected))
                    .map(|(layout, position)| {
                        layout
                            .geometry
                            .row_of(u32::try_from(position).unwrap_or(u32::MAX))
                    });
                match (cell_place, item.subtitle()) {
                    (Some((row, column)), _) => {
                        format!("{title}, row {}, column {}", row + 1, column + 1)
                    }
                    (None, Some(subtitle)) => format!("{title}, {subtitle}"),
                    (None, None) => title.to_owned(),
                }
            }
            StopKey::Inert(_) => "Item not shown".to_owned(),
            StopKey::Pending(_) => "Loading".to_owned(),
            StopKey::Empty => {
                let collection = tree.collection()?;
                let no_matches = collection.no_matches()
                    || filtered.as_deref().is_some_and(Filtered::no_matches);
                match collection.empty().filter(|_| !no_matches) {
                    Some(empty) => match empty.description() {
                        Some(description) => format!("{}, {description}", empty.title()),
                        None => empty.title().to_owned(),
                    },
                    None => "No matches".to_owned(),
                }
            }
        };
        Some(ActiveOption {
            key: format!("\u{0}view/{}/{selected:?}", self.session.id).into(),
            label: label.into(),
            position: position + 1,
            size: stops.len(),
        })
    }

    /// The user typed, moved, pointed at or ran something in the view.
    pub(super) fn user_input(&mut self, at: Instant) {
        self.input_at = Some(at);
        self.host_moved = false;
    }

    /// The launcher paints the shown tree. Returns its version when the
    /// tree is one it did not paint before.
    fn paint(&mut self) -> Option<u64> {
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
        let shown = (*version, Arc::clone(tree));
        let before = self.painted.replace(shown).map(|(_, tree)| tree);
        // The selected stop is compared with the tree painted just before:
        // a change counts from the update that brought it, when the gadget
        // made it on its own.
        if let (Some(selected), Some(before), Some((_, painted)), Some((at, true))) =
            (&self.selected, &before, &self.painted, self.last_change)
            && view_stops::stop_fingerprint(selected, before)
                != view_stops::stop_fingerprint(selected, painted)
        {
            self.selected_changed = Some((selected.clone(), at));
        }
        Some(*version)
    }

    /// Whether running the selected stop at `now` is held back, as what it
    /// shows may have changed under the user's key (R3's dwell). Only a
    /// change the user did not cause counts: an update the gadget made on
    /// its own, less than [`CHANGE_DWELL`] ago, with no input of
    /// theirs since. It holds while the selected stop reads or runs
    /// otherwise than before such an update, also through later trees that
    /// leave it as it is, or when something other than the user moved the
    /// selection. The first tree of a session has nothing to compare with.
    pub(super) fn in_dwell(&self, now: Instant) -> bool {
        let recent = |at: Instant| {
            now.saturating_duration_since(at) < CHANGE_DWELL
                && !self.input_at.is_some_and(|input| input >= at)
        };
        let moved = self.host_moved
            && self
                .last_change
                .is_some_and(|(at, gadget)| gadget && recent(at));
        let changed = self
            .selected_changed
            .as_ref()
            .is_some_and(|(key, at)| self.selected.as_ref() == Some(key) && recent(*at));
        moved || changed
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
            remembered: match &remembered {
                Some(StopKey::Item(key)) => Some(key.clone()),
                _ => None,
            },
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
                let line = match refused {
                    ViewRefused::NoSuchView => format!("{name}: this view is not available"),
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
            session,
            view,
            argument,
            activation,
            rebuild,
            remembered,
            query,
            tree: None,
            images: ViewImages::default(),
            markdown: ViewMarkdown::default(),
            tree_query: None,
            trouble: None,
            outstanding: Outstanding::opened(now),
            selected: None,
            initial_for: None,
            selected_position: 0,
            selected_index: None,
            asked_window: None,
            short_window: false,
            missing_since: None,
            scrollbar: ViewScrollbar::default(),
            detail_scroll: gadget_view::DetailScroll::default(),
            link_focus: gadget_view::LinkFocus::default(),
            stand_in_timer: None,
            scroll: 0.0,
            measure: SurfaceMeasure {
                list_top: 0.0,
                inline: None,
                height: 0.0,
                above: 0.0,
            },
            viewport: None,
            filtered: None,
            subscribes_selection: false,
            told_selection: None,
            held_selection: None,
            rest: None,
            painted: None,
            selected_changed: None,
            last_change: None,
            input_at: None,
            closed: false,
            host_moved: false,
            spoken: None,
            speech_timer: None,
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
        let now = cx.background_executor().now();
        let Some(open) = self.view.as_mut().filter(|open| !open.closed) else {
            return;
        };
        open.user_input(now);
        // Typing answers no confirmation: it goes unanswered.
        self.confirm = None;
        // The new query's answer selects its own initial stop, not the one
        // a rebuild remembered.
        open.remembered = None;
        open.query.clone_from(&query);
        // A new query selects its initial stop again.
        open.settle_selection(true);
        open.scroll = 0.0;
        open.asked_window = None;
        let sent = session::session(cx).port.send(
            &open.session,
            ViewInput::Query(query.clone()),
            Some(stamp),
        );
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            let idle = open.outstanding.waiting_since().is_none();
            open.outstanding.sent(seq, now, Some(query));
            open.initial_for = Some(seq);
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
        // A place the window does not hold is told once it holds an item.
        if matches!(open.selected, Some(StopKey::Pending(_))) {
            return;
        }
        let selection = open.selected.as_ref().and_then(StopKey::selection);
        if open.told_selection.as_ref() == Some(&selection) {
            return;
        }
        open.told_selection = Some(selection.clone());
        open.held_selection = Some((selection, stamp));
        let id = open.session.id;
        // A newer selection drops the task of the older one.
        open.rest = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SELECTION_REST).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.send_held_selection(id, cx);
            }));
        }));
    }

    /// Sends the selection that waits for its rest to session `id` now.
    fn send_held_selection(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(open) = self
            .view
            .as_mut()
            .filter(|open| open.session.id == id && !open.closed)
        else {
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
        }
    }

    /// Moves the view's selection by one key press.
    pub(super) fn move_view_selection(
        &mut self,
        step: Step,
        stamp: UserStamp,
        cx: &mut Context<Self>,
    ) {
        let window_height = self.list_window_height();
        let now = cx.background_executor().now();
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut() else {
            return;
        };
        open.user_input(now);
        // A move before the first tree overrides the stop remembered for it,
        // and one before the answer to a query the answer's initial stop,
        // even when no stop shows yet to move to.
        open.remembered = None;
        open.initial_for = None;
        let (stops, layout) = open.stops();
        let geometry = StopGeometry {
            stops: &stops,
            layout: layout.as_ref(),
            measure: open.measure,
        };
        let grid = layout.as_ref().is_some_and(|layout| layout.columns() > 1);
        let target = match (step, &open.selected) {
            (Step::Next, Some(selected)) if grid => geometry.down(selected),
            (Step::Previous, Some(selected)) if grid => geometry.up(selected),
            (Step::Left, Some(selected)) => geometry.beside(selected, false),
            (Step::Right, Some(selected)) => geometry.beside(selected, true),
            (Step::Left | Step::Right, None) => None,
            (Step::Next, selected) => view_stops::step(&stops, selected.as_ref(), 1),
            (Step::Previous, selected) => view_stops::step(&stops, selected.as_ref(), -1),
            (Step::PageDown, Some(selected)) => geometry.page_down(selected, window_height),
            (Step::PageUp, Some(selected)) => geometry.page_up(selected, window_height),
            (Step::PageDown | Step::PageUp, None) => stops.first(),
        };
        let Some(target) = target else {
            return;
        };
        open.scroll = geometry.scroll_to_show(&target, open.scroll, window_height);
        let position = stops.position(&target).unwrap_or(0);
        open.select(Some(target), position, &stops);
        self.tell_view_selection(Some(stamp), cx);
        self.ask_view_window(cx);
        cx.notify();
    }

    /// The pointer arrived on a stop of the view: it takes the selection.
    pub(super) fn hover_view_stop(&mut self, stop: SurfaceStop, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self.view.as_mut() else {
            return;
        };
        // The pointer on the view overrides the stop a rebuild remembered.
        open.remembered = None;
        let Some(key) = open
            .shown_tree()
            .and_then(|tree| view_stops::stop_of(stop, tree))
        else {
            return;
        };
        if open.selected.as_ref() == Some(&key) {
            return;
        }
        open.user_input(now);
        open.initial_for = None;
        let (stops, _) = open.stops();
        let position = stops.position(&key).unwrap_or(0);
        open.select(Some(key), position, &stops);
        let stamp = session::interaction(cx).bump();
        self.tell_view_selection(Some(stamp), cx);
        cx.notify();
    }

    /// The wheel scrolls the view as one, within its height.
    pub(super) fn scroll_view(&mut self, delta: f32, cx: &mut Context<Self>) {
        let Some(open) = &self.view else {
            return;
        };
        let to = open.scroll + delta;
        self.scroll_view_to(to, cx);
    }

    /// Scrolls the view to `offset`, within its height.
    pub(super) fn scroll_view_to(&mut self, offset: f32, cx: &mut Context<Self>) {
        let window_height = self.list_window_height();
        let Some(open) = &mut self.view else {
            return;
        };
        let (_, most) = open.scroll_extent(window_height);
        let scroll = offset.clamp(0.0, most);
        if scroll != open.scroll {
            open.scroll = scroll;
            self.ask_view_window(cx);
            cx.notify();
        }
    }

    /// Applies the offset the scrollbar asked for and leaves it the
    /// metrics of this render.
    pub(super) fn follow_view_scrollbar(&mut self, cx: &mut Context<Self>) {
        let window_height = self.list_window_height();
        let Some(asked) = self.view.as_ref().map(|open| open.scrollbar.take_asked()) else {
            return;
        };
        if let Some(offset) = asked {
            self.scroll_view_to(offset, cx);
        }
        let Some(open) = &mut self.view else {
            return;
        };
        let (content, _) = open.scroll_extent(window_height);
        open.scrollbar.set_metrics(Metrics {
            content,
            viewport: window_height,
            offset: open.scroll,
        });
    }

    /// Asks the host for the window of the view's long list that the shown
    /// places need, if they need one, and times the stand-ins of the shown
    /// places the tree does not hold.
    pub(super) fn ask_view_window(&mut self, cx: &mut Context<Self>) {
        let window_height = self.list_window_height();
        let now = cx.background_executor().now();
        let Some(open) = self.view.as_mut().filter(|open| !open.closed) else {
            return;
        };
        if let Some(window) = open.window_to_ask(window_height) {
            session::session(cx)
                .port
                .collection_window(&open.session, window);
        }
        if !open.misses_shown_places(window_height) {
            open.missing_since = None;
            open.stand_in_timer = None;
        } else if open.missing_since.is_none() {
            open.missing_since = Some(now);
            open.stand_in_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STAND_IN_AFTER).await;
                torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
            }));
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
            // The frame of a tree with fewer places is the first to
            // measure its height; the scroll stays within it.
            let window_height = self.list_window_height();
            if let Some(open) = &mut self.view {
                let (_, most) = open.scroll_extent(window_height);
                open.scroll = open.scroll.min(most);
            }
            self.ask_view_window(cx);
            cx.notify();
        }
    }

    /// The room the view's list pages in: the whole room, or with a split
    /// the list's pane below what stands above it. The surface keeps that
    /// content short enough to leave the pane one row of the list.
    pub(super) fn list_window_height(&self) -> f32 {
        let window_height = self.view_window_height();
        match &self.view {
            Some(open) if open.shown_tree().is_some_and(|tree| tree.split().is_some()) => {
                (window_height - open.measure.above).max(0.0)
            }
            _ => window_height,
        }
    }

    /// The height the view's area has: as the last frame laid it out, and
    /// before the first frame the whole card's, which is more than the area
    /// can have.
    pub(super) fn view_window_height(&self) -> f32 {
        self.view
            .as_ref()
            .and_then(|open| open.viewport)
            .unwrap_or_else(|| self.frame_card_height())
    }

    /// The height of the view's area as GPUI laid it out. A height that
    /// differs from the known one draws once more, so the rows the area
    /// shows follow it.
    pub(super) fn view_viewport_measured(&mut self, height: f32, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        if open.viewport != Some(height) {
            open.viewport = Some(height);
            let window_height = self.list_window_height();
            if let Some(open) = &mut self.view {
                let (_, most) = open.scroll_extent(window_height);
                open.scroll = open.scroll.min(most);
            }
            self.ask_view_window(cx);
            cx.notify();
        }
    }

    /// Ends the view's session, if one shows.
    pub(super) fn close_view(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        if let Some(open) = self.view.take() {
            if !open.closed {
                session::session(cx).port.close(&open.session);
            }
            cx.notify();
        }
    }

    /// The launcher hides: the host closes the view's session at once, so
    /// its timers stop and the gadget's next view may open, while the
    /// fading window keeps drawing the view as it was.
    pub(super) fn close_view_session(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        if let Some(open) = self.view.as_mut().filter(|open| !open.closed) {
            open.closed = true;
            open.rest = None;
            open.busy_timer = None;
            open.speech_timer = None;
            open.stand_in_timer = None;
            session::session(cx).port.close(&open.session);
        }
    }

    /// A window shown again after a hide drops the view the hide closed,
    /// and the levels below it. Returns whether there was one.
    pub(super) fn forget_closed_view(&mut self) -> bool {
        if !self.view.as_ref().is_some_and(|open| open.closed) {
            return false;
        }
        self.view = None;
        self.stack.clear();
        true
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
        let Some(open) = self
            .view
            .as_mut()
            .filter(|open| open.session.id == id && !open.closed)
        else {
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
                markdown,
                ..
            } => {
                let name = gadget_effects::gadget_name(&gadget, cx);
                let now = cx.background_executor().now();
                let window_height = self.list_window_height();
                let Some(open) = self.view.as_mut() else {
                    return;
                };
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
                open.markdown = markdown;
                let before = open.selected.clone();
                let line = open.apply_update(version, tree, refused, failed, covered, &name);
                if let Some(line) = line {
                    self.footer_line = Some(FooterLine::error(line));
                }
                open.settle_selection(first_tree || answers_newest_query);
                // A tree the gadget made on its own that took the selected
                // key away moved the selection under the user.
                if !first_tree && gadget_initiated && open.selected != before {
                    open.host_moved = true;
                }
                // A tree that took the stop away or changed what it reads
                // or runs ends the confirmation unanswered; one that left it
                // as it was, such as a timer's tick, keeps it.
                let stop_changed = match &self.confirm {
                    Some(Confirmation {
                        target:
                            ConfirmTarget::ViewStop {
                                stop, fingerprint, ..
                            },
                        ..
                    }) => open.shown_tree().is_some_and(|tree| {
                        view_stops::stop_fingerprint(stop, tree)
                            .is_none_or(|print| Some(print) != *fingerprint)
                    }),
                    Some(Confirmation {
                        target: ConfirmTarget::Row(_),
                        ..
                    })
                    | None => false,
                };
                if stop_changed {
                    self.confirm = None;
                }
                if first_tree && let Some(remembered) = open.remembered.take() {
                    open.select_if_present(remembered.clone());
                    // So did a first tree of its own that lacks the
                    // remembered stop; a rebuild's open answers the user's
                    // Escape and is no such tree.
                    if gadget_initiated && open.selected.as_ref() != Some(&remembered) {
                        open.host_moved = true;
                    }
                }
                if subscribes_selection && !open.subscribes_selection {
                    // The first tree that asks for the selection hears it.
                    open.told_selection = None;
                }
                open.subscribes_selection = subscribes_selection;
                if tree_arrived {
                    // A tree answers the window asked for; an initial place
                    // it does not hold comes into sight and loads. A tree
                    // with fewer places keeps the scroll within its height.
                    open.short_window = open
                        .asked_window
                        .is_some_and(|(start, count)| open.came_short(start, count));
                    open.asked_window = None;
                    let (_, most) = open.scroll_extent(window_height);
                    open.scroll = open.scroll.min(most);
                    if matches!(open.selected, Some(StopKey::Pending(_))) {
                        open.scroll_selected_into_view(window_height);
                    }
                }
                self.tell_view_selection(None, cx);
                self.ask_view_window(cx);
                self.speak_view(cx);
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
                Effect::SetQuery(text) if current => self.set_view_query(text, window, cx),
                Effect::Select(key) if current => {
                    self.select_asked(&key, gadget_initiated, cx);
                }
                Effect::Dismiss if current => cx.defer(session::dismiss),
                Effect::OpenSettings if current => {
                    cx.defer(move |cx| {
                        // `open` logs a failure itself.
                        torchsnap_core::best_effort::discard(
                            registry::open(
                                OpenRequest::Settings {
                                    section: Some(gadget),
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
    fn set_view_query(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut().filter(|open| !open.closed) else {
            return;
        };
        let field = match &open.activation {
            Activation::Prefix { prefix } => format!("{prefix}{text}"),
            _ => text.clone(),
        };
        open.query.clone_from(&text);
        open.settle_selection(true);
        open.scroll = 0.0;
        let sent =
            session::session(cx)
                .port
                .send(&open.session, ViewInput::Query(text.clone()), None);
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            open.outstanding.sent(seq, now, Some(text));
            open.initial_for = Some(seq);
        }
        self.write_field(&field, window, cx);
        self.tell_view_selection(None, cx);
        cx.notify();
    }

    /// A view's `select`: the selection moves to the stop with `key` when
    /// the view shows it. The move holds the dwell when the gadget's call
    /// was its own change, not the answer to the user's input.
    fn select_asked(&mut self, key: &str, gadget_initiated: bool, cx: &mut Context<Self>) {
        let window_height = self.list_window_height();
        let now = cx.background_executor().now();
        let Some(open) = &mut self.view else {
            return;
        };
        let (stops, layout) = open.stops();
        // A long list answers the place of the key it selects, which the
        // window may not hold.
        let select_index = open
            .shown_tree()
            .and_then(|tree| tree.collection())
            .and_then(|collection| collection.select_index())
            .map(|index| index as usize);
        let found = stops.find_key(key).or_else(|| {
            let index = select_index?;
            let stops = stops.clone().knowing(key, index);
            let target = stops.at_place(index)?;
            Some((stops.position(&target)?, target))
        });
        let Some((position, target)) = found else {
            log::debug!("a view's select named {key}, which it does not show");
            return;
        };
        let geometry = StopGeometry {
            stops: &stops,
            layout: layout.as_ref(),
            measure: open.measure,
        };
        open.scroll = geometry.scroll_to_show(&target, open.scroll, window_height);
        open.remembered = None;
        open.selected_index = select_index.or_else(|| stops.place(&target));
        open.selected_position = position;
        open.selected = Some(target);
        open.host_moved = true;
        open.last_change = Some((now, gadget_initiated));
        self.tell_view_selection(None, cx);
        cx.notify();
    }

    /// Runs `slot` of the selected stop, as the user's `activation` asked.
    /// Nothing runs for a slot the stop does not fill, and a stop that may
    /// have changed under the key asks to be pressed again. A selection
    /// still resting reaches the view before the action.
    pub(super) fn run_view_slot(
        &mut self,
        slot: ActionSlot,
        activation: UserActivation,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        // While a confirmation waits its buttons answer; no slot key runs.
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = &mut self.view else {
            return;
        };
        let Some((version, tree)) = open.painted.clone() else {
            return;
        };
        let Some((stop, action)) = open.selected.clone().and_then(|stop| {
            let action = view_stops::stop_action(&stop, &tree, slot)?;
            Some((stop, action))
        }) else {
            return;
        };
        let path = action.path;
        if open.in_dwell(now) {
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
            .get::<torchsnap_core::settings::keys::ConfirmDestructive>();
        let Some(open) = &mut self.view else {
            return;
        };
        if action.destructive && asks {
            let (actions, title) = view_stops::stop_actions(&stop, &tree).unwrap_or_default();
            let label = actions
                .iter()
                .find(|filled| filled.slot == slot)
                .map(|filled| slots::action_label(filled, &title))
                .unwrap_or_else(|| title.clone());
            self.confirm = Some(Confirmation {
                slot,
                label,
                title,
                target: ConfirmTarget::ViewStop {
                    version,
                    fingerprint: view_stops::stop_fingerprint(&stop, &tree),
                    path,
                    stop,
                },
            });
            cx.notify();
            return;
        }
        let id = open.session.id;
        self.send_held_selection(id, cx);
        let Some(open) = self.view.as_ref().filter(|open| !open.closed) else {
            return;
        };
        let ran =
            session::session(cx)
                .port
                .activate(&open.session, version, &path, slot, activation);
        if !ran {
            log::debug!("the host dropped the activation of {path} in view session {id}");
        }
    }

    /// Runs the destructive action that waited on a stop of the view, as
    /// the user's fresh `activation` confirmed it. It runs on the tree
    /// painted now: a tree that changed the stop ended the question, so the
    /// stop still reads and runs as when it opened, while the host may have
    /// dropped the table of that older version once a newer one was
    /// painted.
    fn confirm_view_action(
        &mut self,
        slot: ActionSlot,
        (version, path, stop): (u64, String, StopKey),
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
        let Some(open) = self.view.as_ref().filter(|open| !open.closed) else {
            return;
        };
        let (version, painted_path) = open
            .painted
            .as_ref()
            .and_then(|(version, tree)| {
                let action = view_stops::stop_action(&stop, tree, slot)?;
                Some((*version, action.path))
            })
            .unwrap_or((version, path.clone()));
        let ran = session::session(cx).port.activate(
            &open.session,
            version,
            &painted_path,
            slot,
            activation,
        );
        if !ran {
            log::debug!("the host dropped the confirmed activation of {path} in view session {id}");
        }
    }

    /// A click or key press on the markdown link at `path` of the painted
    /// tree: the host opens it if the gadget may open its scheme. A tree
    /// that changed under the user holds it back as it holds the slots.
    pub(super) fn open_view_link(&mut self, path: String, session: u64, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        // A click drawn by a view that is no longer shown, or one a
        // pending confirmation covers, opens nothing.
        if self.confirm.is_some() {
            return;
        }
        let Some(open) = self
            .view
            .as_mut()
            .filter(|open| !open.closed && open.session.id == session)
        else {
            return;
        };
        let Some((version, _)) = open.painted.clone() else {
            return;
        };
        if open.in_dwell(now) {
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
        if !session::session(cx)
            .port
            .open_view_link(&open.session, version, &path, activation)
        {
            log::debug!(
                "the host did not open the link {path} of view session {}",
                open.session.id
            );
        }
    }

    /// The confirmation's action button: pressing it is the user's input
    /// that confirms.
    pub(super) fn click_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The stop must read and run as when the question opened, in the
        // tree painted now; otherwise the question ends unanswered.
        if !self.confirmation_holds_on_painted() {
            self.confirm = None;
            cx.notify();
            return;
        }
        let Some(confirmation) = self.confirm.take() else {
            return;
        };
        match confirmation.target {
            ConfirmTarget::ViewStop {
                version,
                path,
                stop,
                ..
            } => {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the key press is the user's input that confirms the view's action"
                )]
                let activation = UserActivation::from_user_input(session::interaction(cx).bump());
                self.confirm_view_action(confirmation.slot, (version, path, stop), activation, cx);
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

    /// A click on a stop of the view: it takes the selection and runs its
    /// Enter action.
    pub(super) fn click_view_stop(&mut self, stop: SurfaceStop, cx: &mut Context<Self>) {
        // While a confirmation waits only its buttons answer the pointer.
        if self.confirm.is_some() {
            return;
        }
        // Taking the selection is an interaction of its own: the click's
        // number comes after it, so the action runs as the latest one.
        self.hover_view_stop(stop, cx);
        #[expect(
            clippy::disallowed_methods,
            reason = "the click is the user's input that runs the view's action"
        )]
        let activation = UserActivation::from_user_input(session::interaction(cx).bump());
        self.run_view_slot(ActionSlot::Primary, activation, cx);
    }

    /// Lets the view's announcer say what the shown tree says by itself,
    /// when that changed: at once, or once [`VIEW_SPEECH_WINDOW`] has
    /// passed since its last announcement. A change within the window
    /// waits, and the newest text is said when it is over.
    pub(super) fn speak_view(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(open) = &mut self.view else {
            return;
        };
        let Some(sentence) = open
            .shown_tree()
            .and_then(|tree| gadget_view::announced_text(tree))
            .map(|text| announce::view_sentence(&text))
        else {
            return;
        };
        if open
            .spoken
            .as_ref()
            .is_some_and(|(said, _)| *said == sentence)
        {
            return;
        }
        let wait = open.spoken.as_ref().map_or(Duration::ZERO, |(_, at)| {
            VIEW_SPEECH_WINDOW.saturating_sub(now.saturating_duration_since(*at))
        });
        if wait.is_zero() {
            open.spoken = Some((sentence, now));
            open.speech_timer = None;
            cx.notify();
            return;
        }
        if open.speech_timer.is_some() {
            return;
        }
        let id = open.session.id;
        open.speech_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                let Some(open) = this.view.as_mut().filter(|open| open.session.id == id) else {
                    return;
                };
                open.speech_timer = None;
                this.speak_view(cx);
            }));
        }));
    }

    /// The launcher paints the open view: a tree it did not paint before
    /// is reported, so the host drops the action tables of older ones.
    pub(super) fn paint_view(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.view else {
            return;
        };
        let Some(version) = open.paint() else {
            return;
        };
        // A question asked on the tree painted before ends unanswered when
        // the stop reads or runs otherwise in this one.
        if !self.confirmation_holds_on_painted() {
            self.confirm = None;
        }
        if let Some(open) = self.view.as_ref().filter(|open| !open.closed) {
            session::session(cx)
                .port
                .report_painted(&open.session, version);
        }
    }

    /// Whether a waiting question about a view's stop is still about the
    /// stop as the painted tree has it. A question about a row, or none,
    /// holds.
    fn confirmation_holds_on_painted(&self) -> bool {
        let Some(Confirmation {
            target: ConfirmTarget::ViewStop {
                stop, fingerprint, ..
            },
            ..
        }) = &self.confirm
        else {
            return true;
        };
        self.view
            .as_ref()
            .and_then(|open| open.painted.as_ref())
            .is_some_and(|(_, tree)| view_stops::stop_fingerprint(stop, tree) == *fingerprint)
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
