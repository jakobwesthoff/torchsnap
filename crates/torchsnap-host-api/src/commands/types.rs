// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Search Types
//
// Shared types for the search pipeline. CatalogEntry is
// internal (Rust only). Everything else is serializable;
// `torchsnap-app` turns it into its own launcher types.
// =========================================================

use serde::{Deserialize, Serialize};

use crate::frecency::FrecencyTarget;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::{GadgetId, ItemId};

// =========================================================
// What a native gadget answers to an executed action
// =========================================================

pub use torchsnap_gadget_ui::{Effect, ViewRequest};

/// Work a gadget asks the host to do outside the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEffect {
    Quit,
    ShowSettings,
    ShowDevtools,
}

/// What a native gadget's `execute` and `handle_shortcut` return: the
/// effects on the gadget's own UI, which the host holds against the
/// entry point they came from, and the host's own share, which it
/// carries out first.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeOutcome {
    pub effects: Vec<Effect>,
    pub host: Option<HostEffect>,
}

impl NativeOutcome {
    /// Nothing to do: the launcher keeps its state.
    pub fn none() -> Self {
        Self {
            effects: Vec::new(),
            host: None,
        }
    }

    /// Hide the launcher.
    pub fn dismiss() -> Self {
        Self {
            effects: vec![Effect::Dismiss],
            host: None,
        }
    }

    /// Open the executing gadget's section in Settings.
    pub fn open_settings() -> Self {
        Self {
            effects: vec![Effect::OpenSettings],
            host: None,
        }
    }

    /// Open the gadget's view `view`.
    pub fn open_view(view: &str) -> Self {
        Self {
            effects: vec![Effect::OpenView(ViewRequest::named(view))],
            host: None,
        }
    }

    // The host hides the launcher when it runs a result action's host
    // share, so the effects stay empty here and a shortcut press, which
    // has no launcher to hide, drops nothing.
    fn host_effect(host: HostEffect) -> Self {
        Self {
            effects: Vec::new(),
            host: Some(host),
        }
    }

    pub fn quit() -> Self {
        Self::host_effect(HostEffect::Quit)
    }

    pub fn show_settings() -> Self {
        Self::host_effect(HostEffect::ShowSettings)
    }

    pub fn show_devtools() -> Self {
        Self::host_effect(HostEffect::ShowDevtools)
    }
}

// =========================================================
// Action Types
//
// An entry's actions sit in fixed slots, and the slot alone
// decides how the user runs an action (ADR 55). Each action
// carries a command: a gadget-defined value the host stores
// with the entry and hands back to the gadget's `execute()`.
// `C` is the command type. The host holds commands as opaque
// `String`s; native gadgets use their own type through
// `gadgets::Search`, which encodes it to a `String`.
// =========================================================

/// The slots of an entry's actions, in the order the launcher
/// lists them. The launcher maps each slot
/// to its key binding and default label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Slot {
    Primary,
    Secondary,
    Copy,
    Reveal,
    Delete,
    OpenSettings,
}

/// The model crate names the same six slots.
impl From<Slot> for torchsnap_ui_kit::Slot {
    fn from(slot: Slot) -> Self {
        match slot {
            Slot::Primary => Self::Primary,
            Slot::Secondary => Self::Secondary,
            Slot::Copy => Self::Copy,
            Slot::Reveal => Self::Reveal,
            Slot::Delete => Self::Delete,
            Slot::OpenSettings => Self::OpenSettings,
        }
    }
}

/// The host's slot for one the model crate names; a slot a later model
/// crate adds has none.
impl TryFrom<torchsnap_ui_kit::Slot> for Slot {
    type Error = torchsnap_ui_kit::Slot;

    fn try_from(slot: torchsnap_ui_kit::Slot) -> Result<Self, Self::Error> {
        use torchsnap_ui_kit::Slot as Model;
        Ok(match slot {
            Model::Primary => Self::Primary,
            Model::Secondary => Self::Secondary,
            Model::Copy => Self::Copy,
            Model::Reveal => Self::Reveal,
            Model::Delete => Self::Delete,
            Model::OpenSettings => Self::OpenSettings,
            other => return Err(other),
        })
    }
}

/// One action: what the launcher shows and what running it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action<C = String> {
    /// `None` shows the slot's default label in the launcher.
    pub label: Option<String>,
    pub command: C,
    /// Running it cannot be undone, such as Empty Trash. The launcher asks
    /// first when the user turned that on.
    pub destructive: bool,
}

impl<C> Action<C> {
    /// An action with its own label.
    pub fn labeled(label: impl Into<String>, command: C) -> Self {
        Self {
            label: Some(label.into()),
            command,
            destructive: false,
        }
    }

    /// An action the launcher shows under its slot's default label.
    pub fn unlabeled(command: C) -> Self {
        Self {
            label: None,
            command,
            destructive: false,
        }
    }

    /// The same action, marked as one that cannot be undone.
    #[must_use]
    pub fn destructive(self) -> Self {
        Self {
            destructive: true,
            ..self
        }
    }
}

/// The actions of an entry, one optional field per slot. The
/// builder covers the slots native gadgets fill; the others are
/// set through the public fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryActions<C = String> {
    pub primary: Option<Action<C>>,
    pub secondary: Option<Action<C>>,
    pub copy: Option<Action<C>>,
    pub reveal: Option<Action<C>>,
    pub delete: Option<Action<C>>,
    pub open_settings: Option<Action<C>>,
}

// Written out instead of derived: the derive would require
// `C: Default`, and an empty slot set needs no command at all.
impl<C> Default for EntryActions<C> {
    fn default() -> Self {
        Self {
            primary: None,
            secondary: None,
            copy: None,
            reveal: None,
            delete: None,
            open_settings: None,
        }
    }
}

impl<C> EntryActions<C> {
    /// No actions.
    pub fn new() -> Self {
        Self::default()
    }

    /// The Enter action. The launcher has no default label for it.
    #[must_use]
    pub fn primary(mut self, label: impl Into<String>, command: C) -> Self {
        self.primary = Some(Action::labeled(label, command));
        self
    }

    /// The Cmd+Enter action. The launcher has no default label for it.
    #[must_use]
    pub fn secondary(mut self, label: impl Into<String>, command: C) -> Self {
        self.secondary = Some(Action::labeled(label, command));
        self
    }

    /// Marks the action in `slot` as one that cannot be undone; an empty
    /// slot stays empty.
    #[must_use]
    pub fn destructive(mut self, slot: Slot) -> Self {
        let action = match slot {
            Slot::Primary => &mut self.primary,
            Slot::Secondary => &mut self.secondary,
            Slot::Copy => &mut self.copy,
            Slot::Reveal => &mut self.reveal,
            Slot::Delete => &mut self.delete,
            Slot::OpenSettings => &mut self.open_settings,
        };
        *action = action.take().map(Action::destructive);
        self
    }

    /// The action in `slot`, if filled.
    pub fn get(&self, slot: Slot) -> Option<&Action<C>> {
        match slot {
            Slot::Primary => self.primary.as_ref(),
            Slot::Secondary => self.secondary.as_ref(),
            Slot::Copy => self.copy.as_ref(),
            Slot::Reveal => self.reveal.as_ref(),
            Slot::Delete => self.delete.as_ref(),
            Slot::OpenSettings => self.open_settings.as_ref(),
        }
    }

    /// The filled slots, in [`Slot`] order.
    pub fn iter(&self) -> impl Iterator<Item = (Slot, &Action<C>)> {
        [
            Slot::Primary,
            Slot::Secondary,
            Slot::Copy,
            Slot::Reveal,
            Slot::Delete,
            Slot::OpenSettings,
        ]
        .into_iter()
        .filter_map(|slot| self.get(slot).map(|action| (slot, action)))
    }

    /// Convert every command, failing on the first command that
    /// does not convert.
    pub fn try_map<D, E>(
        self,
        mut convert: impl FnMut(C) -> Result<D, E>,
    ) -> Result<EntryActions<D>, E> {
        let mut slot = |action: Option<Action<C>>| -> Result<Option<Action<D>>, E> {
            action
                .map(|action| {
                    Ok(Action {
                        label: action.label,
                        command: convert(action.command)?,
                        destructive: action.destructive,
                    })
                })
                .transpose()
        };
        Ok(EntryActions {
            primary: slot(self.primary)?,
            secondary: slot(self.secondary)?,
            copy: slot(self.copy)?,
            reveal: slot(self.reveal)?,
            delete: slot(self.delete)?,
            open_settings: slot(self.open_settings)?,
        })
    }
}

/// What the launcher receives per action: the slot and the
/// gadget's label. Commands never leave the host.
#[derive(Serialize)]
struct SlotLabel<'a> {
    slot: Slot,
    label: Option<&'a str>,
}

/// Serialized as a list of `{ slot, label }` in slot order.
impl<C> Serialize for EntryActions<C> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter().map(|(slot, action)| SlotLabel {
            slot,
            label: action.label.as_deref(),
        }))
    }
}

// =========================================================
// Entry Types
// =========================================================

/// The largest icon file the launcher decodes. An icon is a small
/// picture; a bigger file is refused instead of decoded.
pub const MAX_ICON_FILE_BYTES: usize = 1024 * 1024;

/// The longest `EntryIcon::DataUrl` the host passes on: a base64 payload
/// of [`MAX_ICON_FILE_BYTES`] plus its header.
pub const MAX_DATA_URL_BYTES: usize = MAX_ICON_FILE_BYTES / 3 * 4 + 4 + 256;

/// Icon specification for result entries. The launcher resolves
/// these to actual rendered elements.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum EntryIcon {
    /// Name of a Heroicon (e.g. "x-circle", "cog-6-tooth").
    HeroIcon(String),
    /// Base64-encoded data URL for inline images.
    /// Not currently constructed but available for future gadgets.
    #[allow(dead_code)]
    DataUrl(String),
    /// Absolute filesystem path to a cached image file.
    AssetIcon(String),
    /// A Unicode emoji character rendered as text in the icon slot.
    Emoji(String),
    /// Platform-native application identifier (on macOS a bundle
    /// identifier). Rewritten to `AssetIcon` — or dropped — by the
    /// WASM response pass before entries reach the launcher.
    AppIcon(String),
}

/// A pre-scored result returned by a gadget's `search()` method.
///
/// Intentionally omits `source` — gadget authors should not set or
/// even think about this field. The host attaches it when wrapping
/// into `SourcedEntry` via `SourcedEntry::new`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredEntry<C = String> {
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    pub title_positions: Utf16Positions,
    pub subtitle_positions: Utf16Positions,
    pub actions: EntryActions<C>,
}

impl<C> ScoredEntry<C> {
    /// Convert the commands of every action; see
    /// [`EntryActions::try_map`].
    pub fn try_map_commands<D, E>(
        self,
        convert: impl FnMut(C) -> Result<D, E>,
    ) -> Result<ScoredEntry<D>, E> {
        Ok(ScoredEntry {
            actions: self.actions.try_map(convert)?,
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
/// gadgets produce these, the catalog registry scores them, and
/// `SourcedEntry` is what reaches the launcher.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEntry<C = String> {
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    /// Additional match targets beyond the title. These are used
    /// for scoring but their match positions are not highlighted.
    pub keywords: Vec<String>,
    pub actions: EntryActions<C>,
}

impl<C> CatalogEntry<C> {
    /// Convert the commands of every action; see
    /// [`EntryActions::try_map`].
    pub fn try_map_commands<D, E>(
        self,
        convert: impl FnMut(C) -> Result<D, E>,
    ) -> Result<CatalogEntry<D>, E> {
        Ok(CatalogEntry {
            actions: self.actions.try_map(convert)?,
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            icon: self.icon,
            keywords: self.keywords,
        })
    }
}

/// A `ScoredEntry` attributed to its originating gadget, ready
/// for the launcher.
///
/// Uses `#[serde(flatten)]` so the serialized form is a flat
/// object (no nesting). This is fine because `SourcedEntry` is
/// serialize-only. If `Deserialize` is ever needed, note that
/// `flatten` degrades deserialization error messages and uses a
/// slower `Map`-based collection path — at that point consider
/// whether manual field copying is preferable.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcedEntry {
    /// Which gadget produced this entry (gadget ID).
    pub source: GadgetId,
    #[serde(flatten)]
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
// Gadget-to-Host Channel
//
// Gadgets push results into a `ResultChannel` during search.
// The host reads `GadgetResponse` values from the receiving end
// and translates them into `SearchMessage`s for the launcher.
// =========================================================

/// Return type of a gadget's `search()`. Not serialized: it only
/// passes between gadget and host within the same process.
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
    pub actions: EntryActions,
    /// Display only: the host refused an actionable, a collection or a
    /// scrolling `div` in it.
    pub content: torchsnap_ui_kit::Primitive<String>,
    /// The picture icons the content shows that passed the host's gate,
    /// with what the launcher draws for each. An icon missing here draws
    /// nothing.
    pub icons: std::collections::HashMap<torchsnap_ui_kit::Icon, EntryIcon>,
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
// The size gap between `SearchResults` and `Done` is large, but
// these values are transient — created, sent through a sink,
// and dropped immediately. They are never stored in
// collections or passed around by value in hot paths, so the
// extra stack space of `Done` matching `SearchResults` is not
// a practical concern.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SearchMessage {
    /// A batch of search results from a catalog or query gadget.
    ///
    /// The `rename_all` on the enum only renames variant tags, not
    /// fields within variants. Fields need explicit renaming.
    #[serde(rename_all = "camelCase")]
    SearchResults {
        /// The launcher keys its per-source accumulator off
        /// this so a source going from results to empty on a
        /// later keystroke can evict its prior entries.
        source: ResultSource,
        entries: Vec<SourcedEntry>,
        /// The prefix that triggered exclusive routing. Sent to the
        /// launcher so it knows which prefix was
        /// matched. `None` when no prefix routing occurred.
        matched_prefix: Option<String>,
    },
    /// The inline view that wins for the search on screen, or `None` when
    /// no gadget offers one. The first one of a search is definitive: the
    /// launcher keeps the previous search's inline view, marked stale,
    /// until it arrives or `Done` does. Not serialized: its commands are
    /// the launcher's to never see.
    #[serde(skip)]
    Inline(Option<InlineView>),
    /// The host refused something a gadget sent that the user would have
    /// seen. The launcher shows the line in its footer, naming the gadget.
    #[serde(skip)]
    Note {
        gadget: GadgetId,
        text: String,
    },
    /// A gadget answered its last search again, because it asked for a
    /// refresh. The entries replace the ones the launcher holds for
    /// `source`.
    Refreshed {
        source: GadgetId,
        entries: Vec<SourcedEntry>,
    },
    Done,
}

/// `Catalog` is one aggregated batch mixing rows from every
/// catalog-providing gadget — it replaces the catalog layer
/// wholesale, not per-gadget.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ResultSource {
    Gadget { id: GadgetId },
    Catalog,
}

#[cfg(test)]
#[path = "types_scored_entry_tests.rs"]
mod scored_entry_tests;

#[cfg(test)]
#[path = "types_entry_actions_tests.rs"]
mod entry_actions_tests;

#[cfg(test)]
#[path = "types_result_source_tests.rs"]
mod result_source_tests;

#[cfg(test)]
#[path = "types_native_outcome_tests.rs"]
mod native_outcome_tests;
