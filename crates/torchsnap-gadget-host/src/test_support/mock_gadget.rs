// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::{BundledDevIds, GadgetSlot, SlotLinks, build_slot};
use crate::search::{CurrentSearch, RefreshHub};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;
use torchsnap_base::console::Collector;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::{
    ActionOutcome, CatalogEntry, GadgetResponse, Hits, ResultSource, ScoredEntry, SourcedEntry,
};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, HostLinks};
use torchsnap_gadget_services::host_api::search_order::{SearchGeneration, SearchOrder};
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Actions;

// -------------------------------------------------------
// Mock Gadget
//
// Configurable stub implementing `Gadget` for unit tests.
// Each field controls a specific trait method's return
// value. Defaults produce an empty, enabled, prefix-free
// gadget.
// -------------------------------------------------------

pub(crate) struct MockGadget {
    id: GadgetId,
    enabled: bool,
    prefixes: Vec<String>,
    pub(crate) views: Vec<torchsnap_gadget_ui::ViewInfo>,
    has_sessions: bool,
    searches: std::sync::atomic::AtomicUsize,
    /// `search` panics from this call on, counted from 1.
    panics_from_search: Option<usize>,
    panics_in_entries: bool,
    pub(crate) catalog_entries: Vec<CatalogEntry>,
    search_response: Option<GadgetResponse>,
    may_offer_inline: bool,
    answers_root_query: bool,
    execute_response: ActionOutcome,
}

impl MockGadget {
    pub(crate) fn new(id: &str) -> Self {
        Self {
            id: gid(id),
            enabled: true,
            prefixes: vec![],
            views: vec![],
            has_sessions: false,
            searches: std::sync::atomic::AtomicUsize::new(0),
            panics_from_search: None,
            panics_in_entries: false,
            catalog_entries: vec![],
            search_response: None,
            may_offer_inline: false,
            answers_root_query: true,
            execute_response: ActionOutcome::none(),
        }
    }

    pub(crate) fn with_prefixes(mut self, prefixes: &[&str]) -> Self {
        self.prefixes = prefixes.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Views by name and prefix, as the gadget would describe them.
    pub(crate) fn with_views(mut self, views: &[(&str, Option<&str>)]) -> Self {
        self.views = views
            .iter()
            .map(|(name, prefix)| {
                torchsnap_gadget_ui::ViewInfo::new(*name, prefix.map(str::to_owned), false)
            })
            .collect();
        self
    }

    /// The gadget has view sessions, as one whose run takes calls. They
    /// open none.
    pub(crate) fn with_sessions(mut self) -> Self {
        self.has_sessions = true;
        self
    }

    pub(crate) fn panicking_from_search(mut self, call: usize) -> Self {
        self.panics_from_search = Some(call);
        self
    }

    pub(crate) fn panicking_in_entries(mut self) -> Self {
        self.panics_in_entries = true;
        self
    }

    pub(crate) fn with_catalog_entries(mut self, entries: Vec<CatalogEntry>) -> Self {
        self.catalog_entries = entries;
        self
    }

    /// How many times `search` ran.
    pub(crate) fn searches(&self) -> usize {
        self.searches.load(Ordering::SeqCst)
    }

    pub(crate) fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn with_search_response(mut self, response: GadgetResponse) -> Self {
        self.search_response = Some(response);
        self
    }

    /// The gadget may offer an inline view, as one with the
    /// `inline-view` permission.
    pub(crate) fn with_inline_permission(mut self) -> Self {
        self.may_offer_inline = true;
        self
    }

    /// The manifest says `[query] root = false`.
    pub(crate) fn leaving_the_root_search(mut self) -> Self {
        self.answers_root_query = false;
        self
    }

    pub(crate) fn with_execute_response(mut self, response: ActionOutcome) -> Self {
        self.execute_response = response;
        self
    }
}

/// The sessions of a `MockGadget`: it opens none, so no call finds one.
struct NoSessions;

impl torchsnap_gadget_services::host_api::views::ViewSessions for NoSessions {
    fn open(
        &self,
        _: torchsnap_gadget_services::host_api::views::OpenView,
        _: torchsnap_gadget_services::host_api::views::ViewSink,
    ) -> Result<
        torchsnap_gadget_services::host_api::views::SessionId,
        torchsnap_gadget_services::host_api::views::OpenRefused,
    > {
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed)
    }

    fn send(
        &self,
        _: torchsnap_gadget_services::host_api::views::SessionId,
        _: torchsnap_gadget_services::host_api::views::UiEvent,
        _: Option<UserStamp>,
    ) -> Option<u64> {
        None
    }

    fn close(&self, _: torchsnap_gadget_services::host_api::views::SessionId) {}

    fn want_excerpt(
        &self,
        _: torchsnap_gadget_services::host_api::views::SessionId,
        _: torchsnap_gadget_services::host_api::views::CollectionExcerpt,
    ) {
    }

    fn activate(
        &self,
        _: torchsnap_gadget_services::host_api::views::SessionId,
        _: u64,
        _: &str,
        _: torchsnap_ui_kit::Slot,
        _: UserStamp,
    ) -> Option<torchsnap_gadget_services::host_api::views::Activated> {
        None
    }

    fn report_painted(&self, _: torchsnap_gadget_services::host_api::views::SessionId, _: u64) {}

    fn open_link(
        &self,
        _: torchsnap_gadget_services::host_api::views::SessionId,
        _: u64,
        _: &str,
        _: usize,
        _: UserStamp,
    ) -> Result<
        torchsnap_gadget_ui::link::ValidLink,
        torchsnap_gadget_services::host_api::views::LinkRefused,
    > {
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NotOpen)
    }

    fn dismiss(
        &self,
        _: torchsnap_gadget_services::host_api::views::SessionId,
        _: u64,
        _: &str,
        _: UserStamp,
    ) -> Option<u64> {
        None
    }
}

impl Gadget for MockGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn may_offer_inline(&self) -> bool {
        self.may_offer_inline
    }

    fn answers_root_query(&self) -> bool {
        self.answers_root_query
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(self.prefixes.as_slice())
    }

    fn views(&self) -> Arc<[torchsnap_gadget_ui::ViewInfo]> {
        Arc::from(self.views.as_slice())
    }

    fn view_sessions(
        &self,
    ) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ViewSessions>> {
        self.has_sessions.then(|| Arc::new(NoSessions) as _)
    }

    fn entries(&self) -> Arc<[CatalogEntry]> {
        assert!(!self.panics_in_entries, "gadget bug in entries");
        Arc::from(self.catalog_entries.as_slice())
    }

    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let call = self.searches.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(
            self.panics_from_search.is_none_or(|first| call < first),
            "gadget bug in search"
        );
        self.search_response.clone()
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(self.execute_response.clone())
    }
}

/// An answer with rows that says nothing about an inline view.
pub(crate) fn rows_only(rows: Vec<ScoredEntry>) -> GadgetResponse {
    GadgetResponse {
        inline: None,
        results: Some(rows),
    }
}

/// Helper to build a `ScoredEntry` with minimal boilerplate.
pub(crate) fn scored_entry(id: &str, score: u32) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_string(),
        subtitle: None,
        icon: None,
        score,
        title_positions: Utf16Positions::empty(),
        subtitle_positions: Utf16Positions::empty(),
        actions: Actions::new(),
    }
}

// ---- the command of a row ---------------------------------

/// A sink whose launcher takes every message and does nothing with it.
pub(crate) fn unheard_sink() -> Arc<dyn ResultSink> {
    Arc::new(|_message| Ok(()))
}

/// A search on screen with one row, `e1` of `gadget-a`.
pub(crate) fn search_with_entry(actions: Actions<String>) -> CurrentSearch {
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    let mut entry = scored_entry("e1", 1);
    entry.actions = actions;
    keep_answer(&current, generation, "gadget-a", entry);
    current
}

/// Keeps `entry` as the answer of `gadget`.
pub(crate) fn keep_answer(
    current: &CurrentSearch,
    generation: SearchGeneration,
    gadget: &str,
    entry: ScoredEntry,
) {
    current.insert(
        generation,
        ResultSource::Gadget { id: gid(gadget) },
        Arc::new(Hits::answered(vec![SourcedEntry::new(gid(gadget), entry)])),
    );
}

/// Links of a slot that belongs to no host, for struct update.
pub(crate) fn lone_slot_links() -> SlotLinks {
    SlotLinks {
        status: Arc::default(),
        shortcut_signal: mpsc::channel(1).0,
        restarts: mpsc::unbounded_channel().0,
        clock: Arc::new(torchsnap_gadget_runtime::runtime::clock::SystemClock),
        bundled_dev_ids: BundledDevIds::default(),
        refresh: RefreshHub::new(),
        effects: HostLinks::unheard(&gid("unheard"), Collector::new(false).log()).effects,
    }
}

/// A slot with its own enable failures and a shortcut signal
/// nobody reads, for tests that do not look at either.
pub(crate) fn test_slot(gadget: Arc<dyn Gadget>, source_kind: GadgetSourceKind) -> GadgetSlot {
    let id = gadget.id().clone();
    build_slot(
        &id,
        source_kind,
        lone_slot_links(),
        Collector::new(false).log(),
        |_links| Ok(gadget),
    )
    .expect("the gadget is there already")
}

/// Helper to wrap mock gadgets in `GadgetSlot`. Tests
/// default slots to `GadgetSourceKind::System` since
/// they exercise host routing logic, not source-kind
/// plumbing — dedicated tests below cover the source-kind
/// path.
pub(crate) fn gadget_slots(gadgets: Vec<MockGadget>) -> Vec<GadgetSlot> {
    gadgets
        .into_iter()
        .map(|p| {
            let enabled = p.enabled;
            let slot = test_slot(Arc::new(p), GadgetSourceKind::System);
            slot.mark_enabled(enabled);
            slot
        })
        .collect()
}

/// The rows of `hits`, as values a test can compare.
pub(crate) fn rows_of(hits: &Hits) -> Vec<SourcedEntry> {
    (0..hits.len())
        .map(|at| {
            let row = hits.row(at);
            SourcedEntry::new(
                row.source.clone(),
                ScoredEntry {
                    id: row.id.clone(),
                    subtitle: row.subtitle.map(str::to_owned),
                    icon: row.icon.cloned(),
                    score: row.score,
                    title_positions: Utf16Positions(hits.title_marks(at).into_owned()),
                    subtitle_positions: Utf16Positions(hits.subtitle_marks(at).to_vec()),
                    actions: row.actions.clone(),
                    title: row.title.to_owned(),
                },
            )
        })
        .collect()
}
