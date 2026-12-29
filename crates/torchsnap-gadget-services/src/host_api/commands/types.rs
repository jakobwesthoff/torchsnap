// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Search Types
//
// Shared types for the search pipeline. CatalogEntry is
// internal (Rust only). `torchsnap-app` turns the rest into its
// own launcher types.
// =========================================================

use std::borrow::Cow;
use std::sync::Arc;

use crate::host_api::frecency::FrecencyTarget;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};
use torchsnap_gadget_ui::ui::Matcher;
use torchsnap_ui_kit::{Actions, Icon};

use crate::host_api::entry_icon::EntryIcon;

// =========================================================
// What a native gadget answers to an executed action
// =========================================================

pub use torchsnap_gadget_ui::{Effect, ViewRequest};

/// What a native gadget's `execute` and `handle_shortcut` return: the
/// effects on the gadget's own UI, which the host holds against the
/// entry point they came from.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeOutcome {
    pub effects: Vec<Effect>,
    /// The console operation of the call that answered, so the records the
    /// host writes about these effects join it. `None` for a gadget that
    /// has no such call and while the console is off.
    pub op: Option<torchsnap_base::console::OpId>,
}

impl NativeOutcome {
    /// Nothing to do: the launcher keeps its state.
    pub fn none() -> Self {
        Self {
            effects: Vec::new(),
            op: None,
        }
    }

    /// Hide the launcher.
    pub fn dismiss() -> Self {
        Self {
            effects: vec![Effect::Dismiss],
            op: None,
        }
    }

    /// Open the executing gadget's section in Settings.
    pub fn open_settings() -> Self {
        Self {
            effects: vec![Effect::OpenSettings],
            op: None,
        }
    }

    /// Open the gadget's view `view`.
    pub fn open_view(view: &str) -> Self {
        Self {
            effects: vec![Effect::OpenView(ViewRequest::named(view))],
            op: None,
        }
    }
}

// =========================================================
// Entry Types
//
// An entry's actions sit in the UI kit's fixed slots, and the
// slot alone decides how the user runs an action (ADR 6). Each
// action carries a command: a gadget-defined value the host
// stores with the entry and hands back to the gadget's
// `execute()`. `C` is the command type. The host holds commands
// as opaque `String`s; native gadgets use their own type
// through `gadgets::Search`, which encodes it to a `String`.
// =========================================================

/// The largest icon file the launcher decodes. An icon is a small
/// picture; a bigger file is refused instead of decoded.
pub const MAX_ICON_FILE_BYTES: usize = 1024 * 1024;

/// The longest `data:` URL of an icon the host passes on: a base64 payload
/// of [`MAX_ICON_FILE_BYTES`] plus its header.
pub const MAX_DATA_URL_BYTES: usize = MAX_ICON_FILE_BYTES / 3 * 4 + 4 + 256;

/// A pre-scored result returned by a gadget's `search()` method.
///
/// Intentionally omits `source` — gadget authors should not set or
/// even think about this field. The host attaches it when wrapping
/// into `SourcedEntry` via `SourcedEntry::new`.
#[derive(Debug, Clone)]
pub struct ScoredEntry<C = String> {
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    pub title_positions: Utf16Positions,
    pub subtitle_positions: Utf16Positions,
    pub actions: Actions<C>,
}

impl<C> ScoredEntry<C> {
    /// Convert the commands of every action; see
    /// [`Actions::try_map`].
    pub fn try_map_commands<D, E>(
        self,
        mut convert: impl FnMut(&C) -> Result<D, E>,
    ) -> Result<ScoredEntry<D>, E> {
        Ok(ScoredEntry {
            actions: self
                .actions
                .try_map(&mut convert)
                .map_err(|(_, error)| error)?,
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            icon: self.icon,
            score: self.score,
            title_positions: self.title_positions,
            subtitle_positions: self.subtitle_positions,
        })
    }
}

impl FrecencyTarget for ScoredEntry {
    fn item_id(&self) -> &ItemId {
        &self.id
    }
    fn boost_score(&mut self, bonus: u32) {
        self.score = self.score.saturating_add(bonus);
    }
}

/// A raw catalog entry before scoring. Internal to the Rust side —
/// gadgets produce these, the host scores them, and [`Hits`] is what
/// reaches the launcher.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEntry<C = String, I = EntryIcon> {
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    /// `I` is the gadget's own icon for an entry a gadget published and the
    /// host has not checked yet.
    pub icon: Option<I>,
    /// Additional match targets beyond the title. These are used
    /// for scoring but their match positions are not highlighted.
    pub keywords: Vec<String>,
    pub actions: Actions<C>,
}

impl<C, I> CatalogEntry<C, I> {
    /// The entry with the icon `convert` makes of its own, if it makes one.
    pub fn and_then_icon<J>(self, convert: impl FnOnce(I) -> Option<J>) -> CatalogEntry<C, J> {
        CatalogEntry {
            icon: self.icon.and_then(convert),
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            keywords: self.keywords,
            actions: self.actions,
        }
    }

    /// Convert the commands of every action; see
    /// [`Actions::try_map`].
    pub fn try_map_commands<D, E>(
        self,
        mut convert: impl FnMut(&C) -> Result<D, E>,
    ) -> Result<CatalogEntry<D, I>, E> {
        Ok(CatalogEntry {
            actions: self
                .actions
                .try_map(&mut convert)
                .map_err(|(_, error)| error)?,
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            icon: self.icon,
            keywords: self.keywords,
        })
    }
}

/// A `ScoredEntry` attributed to its originating gadget: one row of a
/// gadget's answer.
#[derive(Debug, Clone)]
pub struct SourcedEntry {
    /// Which gadget produced this entry (gadget ID).
    pub source: GadgetId,
    pub inner: ScoredEntry,
}

impl SourcedEntry {
    /// Wrap a `ScoredEntry` with its originating gadget ID.
    pub fn new(source: GadgetId, inner: ScoredEntry) -> Self {
        Self { source, inner }
    }

    /// Deterministic composite sort key: score DESC, source ASC, id ASC.
    /// Strings compare in Unicode code point order (`str::cmp`).
    ///
    /// This ordering is the single source of truth.
    pub fn cmp_sort_key(&self, other: &Self) -> std::cmp::Ordering {
        other
            .inner
            .score
            .cmp(&self.inner.score)
            .then_with(|| self.source.cmp(&other.source))
            .then_with(|| self.inner.id.cmp(&other.inner.id))
    }
}

impl FrecencyTarget for SourcedEntry {
    fn item_id(&self) -> &ItemId {
        &self.inner.id
    }
    fn boost_score(&mut self, bonus: u32) {
        self.inner.score = self.inner.score.saturating_add(bonus);
    }
}

// =========================================================
// The rows of a search
// =========================================================

/// The rows one source has for one query, best first.
///
/// Shared by the entry store, which runs a row, and the launcher, which
/// draws it. A row reads as it did when the query was answered, whatever
/// a gadget published since.
#[derive(Debug)]
pub struct Hits {
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    /// The host matched the published lists. A hit points into them, so a
    /// match copies no entry.
    Matched {
        /// Marks the letters of a row when it is read.
        matcher: Matcher,
        lists: Vec<(GadgetId, Arc<[CatalogEntry]>)>,
        ranked: Vec<CatalogHit>,
    },
    /// A gadget answered the query with these rows.
    Answered(Vec<SourcedEntry>),
}

/// One matched entry: where it stands and what it scored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogHit {
    /// The list, among those given to [`Hits::matched`].
    pub list: u32,
    /// The entry within that list.
    pub entry: u32,
    pub score: u32,
}

/// One row of [`Hits`], lent.
#[derive(Debug)]
pub struct Row<'a> {
    pub source: &'a GadgetId,
    pub id: &'a ItemId,
    /// As the row draws it. Borrowed unless the entry's title is not a
    /// clean line.
    pub title: Cow<'a, str>,
    pub subtitle: Option<&'a str>,
    pub icon: Option<&'a EntryIcon>,
    pub actions: &'a Actions<String>,
    pub score: u32,
}

impl Hits {
    /// The hits of a match against the published lists, in the order they
    /// are shown. `matcher` is the one that scored them.
    pub fn matched(
        matcher: Matcher,
        lists: Vec<(GadgetId, Arc<[CatalogEntry]>)>,
        ranked: Vec<CatalogHit>,
    ) -> Self {
        Self {
            kind: Kind::Matched {
                matcher,
                lists,
                ranked,
            },
        }
    }

    /// The rows of a gadget's answer, in the order they are shown.
    pub fn answered(rows: Vec<SourcedEntry>) -> Self {
        Self {
            kind: Kind::Answered(rows),
        }
    }

    pub fn len(&self) -> usize {
        match &self.kind {
            Kind::Matched { ranked, .. } => ranked.len(),
            Kind::Answered(rows) => rows.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The score and gadget of the row at `at`, what a list of several
    /// sources sorts by. Unlike [`Self::row`] it never cleans a title.
    ///
    /// Panics when `at` is not below [`Self::len`], as every reader of a
    /// row does.
    pub fn rank(&self, at: usize) -> (u32, &GadgetId) {
        match &self.kind {
            Kind::Matched { lists, ranked, .. } => {
                let hit = ranked[at];
                (hit.score, &lists[hit.list as usize].0)
            }
            Kind::Answered(rows) => (rows[at].inner.score, &rows[at].source),
        }
    }

    pub fn row(&self, at: usize) -> Row<'_> {
        match &self.kind {
            Kind::Matched { lists, ranked, .. } => {
                let hit = ranked[at];
                let (source, entries) = &lists[hit.list as usize];
                let entry = &entries[hit.entry as usize];
                Row {
                    source,
                    id: &entry.id,
                    title: torchsnap_ui_kit::text::clean_line_cow(&entry.title),
                    subtitle: entry.subtitle.as_deref(),
                    icon: entry.icon.as_ref(),
                    actions: &entry.actions,
                    score: hit.score,
                }
            }
            Kind::Answered(rows) => {
                let SourcedEntry { source, inner } = &rows[at];
                Row {
                    source,
                    id: &inner.id,
                    title: Cow::Borrowed(&inner.title),
                    subtitle: inner.subtitle.as_deref(),
                    icon: inner.icon.as_ref(),
                    actions: &inner.actions,
                    score: inner.score,
                }
            }
        }
    }

    /// The letters of the title the query matched, as UTF-16 offsets: the
    /// matcher's for a matched entry, the gadget's own for an answer. None
    /// are marked for an entry only its keywords hold, as a keyword is not
    /// drawn.
    pub fn title_marks(&self, at: usize) -> Cow<'_, [u32]> {
        match &self.kind {
            Kind::Matched { matcher, .. } => Cow::Owned(matcher.highlights(&self.row(at).title)),
            Kind::Answered(rows) => Cow::Borrowed(&rows[at].inner.title_positions.0),
        }
    }

    /// The marks of the subtitle. A matched entry has none, as the host
    /// matches titles and keywords only.
    pub fn subtitle_marks(&self, at: usize) -> &[u32] {
        match &self.kind {
            Kind::Matched { .. } => &[],
            Kind::Answered(rows) => &rows[at].inner.subtitle_positions.0,
        }
    }

    /// Where the row `address` stands. A walk over the rows, meant for an
    /// action and not for a key press.
    pub fn find(&self, address: &EntryRef) -> Option<usize> {
        match &self.kind {
            Kind::Matched { lists, ranked, .. } => ranked.iter().position(|hit| {
                let (source, entries) = &lists[hit.list as usize];
                *source == address.gadget && entries[hit.entry as usize].id == address.item
            }),
            Kind::Answered(rows) => rows
                .iter()
                .position(|row| row.source == address.gadget && row.inner.id == address.item),
        }
    }
}

// =========================================================
// Gadget-to-Host Channel
//
// Gadgets push results into a `ResultChannel` during search.
// The host reads `GadgetResponse` values from the receiving end
// and translates them into `SearchMessage`s for the launcher.
// =========================================================

/// Return type of a gadget's `search()`. It only passes between gadget
/// and host within the same process.
#[derive(Debug, Clone)]
pub enum GadgetResponse<C = String> {
    /// Standard result list entries.
    Results(Vec<ScoredEntry<C>>),
    /// A search answer from a gadget with the `inline-view` permission, or
    /// one that carries an inline view: the inline answer next to the
    /// rows. `results: None` is a gadget that takes no part in the list.
    WithInline {
        inline: InlineAnswer,
        results: Option<Vec<ScoredEntry<C>>>,
    },
}

/// An inline view a gadget offered with a search answer, after the host
/// checked it and resolved its icons. It is drawn above the results
/// when it wins against the other gadgets' offers.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineOffer {
    /// The gadget that drew it.
    pub owner: GadgetId,
    /// Identity within the gadget; the launcher keys its selection and a
    /// refresh by it.
    pub key: String,
    pub title: String,
    /// 0 to 1 000; the best offer wins.
    pub score: u32,
    /// The commands are the strings the gadget encoded its messages to.
    pub actions: Actions<String>,
    /// Display only: the host refused an actionable, a collection or a
    /// scrolling `div` in it.
    pub content: torchsnap_ui_kit::Primitive<String>,
    /// The picture icons the content shows that passed the host's gate,
    /// with what the launcher draws for each. An icon missing here draws
    /// nothing.
    pub icons: std::collections::HashMap<Icon, EntryIcon>,
    /// The parsed markdown of the content, by node path. A search has no
    /// session that could open a link, so every link keeps its text and
    /// has no target.
    pub markdown: std::collections::HashMap<String, std::sync::Arc<torchsnap_markdown::Document>>,
    /// The package files the content's images name, by path. Pictures
    /// by key cannot come with a search and show the placeholder.
    pub images: std::collections::HashMap<String, std::sync::Arc<[u8]>>,
}

/// The inline view the launcher shows, with the serial that names this
/// showing of it: running one of its actions presents the serial back,
/// so a key press that meant an earlier view runs nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineView {
    pub serial: u64,
    /// Shared with the host's record of the view on screen.
    pub offer: std::sync::Arc<InlineOffer>,
    /// It replaced a view the user was already looking at, because a
    /// gadget refreshed. A key press right after such a change is held
    /// back, as it is for a row.
    pub refreshed: bool,
}

/// What a gadget's answer says about its inline view.
#[derive(Debug, Clone, PartialEq)]
pub enum InlineAnswer {
    /// The gadget offers no inline view for this query. A gadget that
    /// offered one before has taken it back.
    None,
    Offer(Box<InlineOffer>),
    /// The gadget sent an inline view the host refused. The text names
    /// the rule it broke.
    Refused(String),
}

// =========================================================
// Channel Messages
// =========================================================

/// Messages streamed to the launcher during a search.
///
/// The launcher receives these progressively: catalog results
/// arrive first (sub-millisecond for static catalogs), then
/// query gadget results stream in as each gadget completes, and
/// `Done` signals that all gadgets have finished.
///
/// There is a single `SearchResults` variant for all result
/// sources (catalogs and query gadgets alike). The launcher
/// merges each message into its accumulated sorted array using
/// the same algorithm — no special-casing needed.
// The size gap between `Inline` and `Done` is large, but these values
// are transient: created, sent through a sink, and dropped at once.
// They are never stored in collections or passed around by value in hot
// paths, so the extra stack space of `Done` is not a practical concern.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SearchMessage {
    /// A batch of search results from a catalog or query gadget.
    SearchResults {
        /// The launcher keys its per-source accumulator off
        /// this so a source going from results to empty on a
        /// later keystroke can evict its prior entries.
        source: ResultSource,
        entries: Arc<Hits>,
    },
    /// The inline view that wins for the search on screen, or `None` when
    /// no gadget offers one. The first one of a search is definitive: the
    /// launcher keeps the previous search's inline view, marked stale,
    /// until it arrives or `Done` does.
    Inline(Option<InlineView>),
    /// The host refused something a gadget sent that the user would have
    /// seen. The launcher shows the line in its footer, naming the gadget.
    Note {
        gadget: GadgetId,
        text: String,
    },
    /// A gadget answered its last search again, because it asked for a
    /// refresh. The entries replace the ones the launcher holds for
    /// `source`.
    Refreshed {
        source: ResultSource,
        entries: Arc<Hits>,
    },
    Done,
}

/// `Catalog` is one aggregated batch mixing rows from every
/// catalog-providing gadget — it replaces the catalog layer
/// wholesale, not per-gadget.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResultSource {
    Gadget { id: GadgetId },
    Catalog,
}

#[cfg(test)]
#[path = "types_scored_entry_tests.rs"]
mod scored_entry_tests;

#[cfg(test)]
#[path = "types_hits_tests.rs"]
mod hits_tests;

#[cfg(test)]
#[path = "types_native_outcome_tests.rs"]
mod native_outcome_tests;
