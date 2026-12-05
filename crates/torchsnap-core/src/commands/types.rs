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
use crate::unicode::Utf16Positions;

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
impl From<Slot> for torchsnap_gadget_ui::Slot {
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

/// Icon specification for result entries. The launcher resolves
/// these to actual rendered elements.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    pub id: String,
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
    fn item_id(&self) -> &str {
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
    pub id: String,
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
    pub source: String,
    #[serde(flatten)]
    pub inner: ScoredEntry,
}

impl SourcedEntry {
    /// Wrap a `ScoredEntry` with its originating gadget ID.
    pub fn new(source: String, inner: ScoredEntry) -> Self {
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
    fn item_id(&self) -> &str {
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
/// validated it and resolved its icons. It is drawn above the results
/// when it wins against the other gadgets' offers.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineOffer {
    /// The gadget that drew it.
    pub owner: String,
    /// Identity within the gadget; the launcher keys its selection and a
    /// refresh by it.
    pub key: String,
    pub title: String,
    /// 0 to 1 000; the best offer wins.
    pub score: u32,
    /// The commands are the strings the gadget encoded its messages to.
    pub actions: EntryActions,
    pub content: torchsnap_gadget_ui::model::ValidNode<EntryIcon>,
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
        gadget: String,
        text: String,
    },
    /// A gadget answered its last search again, because it asked for a
    /// refresh. The entries replace the ones the launcher holds for
    /// `source`.
    Refreshed {
        source: String,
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
    Gadget { id: String },
    Catalog,
}

#[cfg(test)]
mod scored_entry_tests {
    use super::*;

    fn sample_scored_entry() -> ScoredEntry {
        ScoredEntry {
            id: "test-id".to_string(),
            title: "Test Title".to_string(),
            subtitle: Some("A subtitle".to_string()),
            icon: Some(EntryIcon::HeroIcon("star".to_string())),
            score: 42,
            title_positions: Utf16Positions(vec![0, 1, 2]),
            subtitle_positions: Utf16Positions::empty(),
            actions: EntryActions {
                copy: Some(Action::unlabeled("secret-copy".to_string())),
                ..EntryActions::new().primary("Open", "secret-open".to_string())
            },
        }
    }

    #[test]
    fn actions_serialize_as_slot_and_label_without_commands() {
        let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
        assert_eq!(
            json["actions"],
            serde_json::json!([
                { "slot": "primary", "label": "Open" },
                { "slot": "copy", "label": null },
            ])
        );
        assert!(
            !json.to_string().contains("secret"),
            "commands must never reach the launcher: {json}"
        );
    }

    #[test]
    fn commands_do_not_leak_through_sourced_entry_flatten() {
        let sourced = SourcedEntry::new("gadget".to_string(), sample_scored_entry());
        let json = serde_json::to_value(&sourced).expect("serialize");
        assert!(!json.to_string().contains("secret"), "{json}");
    }

    #[test]
    fn the_inline_and_note_messages_never_serialize() {
        let note = SearchMessage::Note {
            gadget: "calculator".to_owned(),
            text: "refused".to_owned(),
        };
        assert!(serde_json::to_value(&note).is_err());
        assert!(serde_json::to_value(SearchMessage::Inline(None)).is_err());
    }

    #[test]
    fn slots_serialize_in_camel_case() {
        let json = serde_json::to_value([Slot::Primary, Slot::OpenSettings]).expect("serialize");
        assert_eq!(json, serde_json::json!(["primary", "openSettings"]));
        let slot: Slot = serde_json::from_str("\"openSettings\"").expect("deserialize");
        assert_eq!(slot, Slot::OpenSettings);
    }

    #[test]
    fn serialization_contains_expected_fields() {
        let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
        assert!(json.get("id").is_some());
        assert!(json.get("title").is_some());
        assert!(json.get("subtitle").is_some());
        assert!(json.get("icon").is_some());
        assert!(json.get("score").is_some());
        assert!(json.get("titlePositions").is_some());
        assert!(json.get("subtitlePositions").is_some());
        assert!(json.get("actions").is_some());
    }

    #[test]
    fn serialization_field_values_match() {
        let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
        assert_eq!(json["id"], "test-id");
        assert_eq!(json["title"], "Test Title");
        assert_eq!(json["subtitle"], "A subtitle");
        assert_eq!(json["score"], 42);
    }

    #[test]
    fn sourced_entry_serializes_flat() {
        let sourced = SourcedEntry::new("my-gadget".to_string(), sample_scored_entry());
        let json = serde_json::to_value(&sourced).expect("serialize");

        assert_eq!(json["source"], "my-gadget");
        assert_eq!(json["id"], "test-id");
        assert_eq!(json["title"], "Test Title");
        assert!(
            json.get("inner").is_none(),
            "flatten must not produce an 'inner' key"
        );
    }

    #[test]
    fn cmp_sort_key_score_descending() {
        let high = SourcedEntry::new(
            "a".into(),
            ScoredEntry {
                score: 100,
                ..sample_scored_entry()
            },
        );
        let low = SourcedEntry::new(
            "a".into(),
            ScoredEntry {
                score: 50,
                ..sample_scored_entry()
            },
        );
        assert!(high.cmp_sort_key(&low).is_lt(), "higher score sorts first");
    }

    #[test]
    fn cmp_sort_key_source_ascending_on_tie() {
        let a = SourcedEntry::new("alpha".into(), sample_scored_entry());
        let b = SourcedEntry::new("beta".into(), sample_scored_entry());
        assert!(
            a.cmp_sort_key(&b).is_lt(),
            "lower source sorts first on score tie"
        );
    }

    #[test]
    fn cmp_sort_key_id_ascending_on_double_tie() {
        let mut e1 = sample_scored_entry();
        e1.id = "aaa".to_string();
        let mut e2 = sample_scored_entry();
        e2.id = "zzz".to_string();
        let a = SourcedEntry::new("same".into(), e1);
        let b = SourcedEntry::new("same".into(), e2);
        assert!(
            a.cmp_sort_key(&b).is_lt(),
            "lower id sorts first on source+score tie"
        );
    }

    // Fixtures where code point
    // order and UTF-16 unit order disagree.
    #[test]
    fn cmp_sort_key_orders_ids_by_code_point() {
        let sorted = |ids: &[&str]| {
            let mut entries: Vec<SourcedEntry> = ids
                .iter()
                .map(|id| {
                    let mut inner = sample_scored_entry();
                    inner.id = id.to_string();
                    SourcedEntry::new("same".into(), inner)
                })
                .collect();
            entries.sort_by(SourcedEntry::cmp_sort_key);
            entries.into_iter().map(|e| e.inner.id).collect::<Vec<_>>()
        };

        assert_eq!(
            sorted(&["\u{1F600}", "\u{FDFD}"]),
            ["\u{FDFD}", "\u{1F600}"]
        );
        assert_eq!(
            sorted(&["a\u{1F600}", "a\u{E000}", "a\u{D7FF}"]),
            ["a\u{D7FF}", "a\u{E000}", "a\u{1F600}"]
        );
        assert_eq!(
            sorted(&["\u{1F601}", "\u{1F600}"]),
            ["\u{1F600}", "\u{1F601}"]
        );
    }
}

#[cfg(test)]
mod entry_actions_tests {
    use super::*;

    fn unlabeled(command: u32) -> Option<Action<u32>> {
        Some(Action::unlabeled(command))
    }

    fn all_slots() -> EntryActions<u32> {
        EntryActions {
            copy: unlabeled(3),
            reveal: unlabeled(4),
            delete: Some(Action::labeled("Forget", 5)),
            open_settings: unlabeled(6),
            ..EntryActions::new().secondary("Leave", 2).primary("Join", 1)
        }
    }

    #[test]
    fn empty_actions_have_no_slots() {
        let actions = EntryActions::<u32>::new();
        assert_eq!(actions.iter().count(), 0);
        assert!(actions.get(Slot::Primary).is_none());
    }

    #[test]
    fn get_returns_the_action_in_each_slot() {
        let actions = all_slots();
        for (slot, command) in [
            (Slot::Primary, 1),
            (Slot::Secondary, 2),
            (Slot::Copy, 3),
            (Slot::Reveal, 4),
            (Slot::Delete, 5),
            (Slot::OpenSettings, 6),
        ] {
            assert_eq!(
                actions.get(slot).map(|a| a.command),
                Some(command),
                "{slot:?}"
            );
        }
    }

    #[test]
    fn iter_lists_filled_slots_in_slot_order() {
        let actions = EntryActions {
            delete: unlabeled(5),
            ..EntryActions::new().primary("Join", 1)
        };
        let slots: Vec<Slot> = actions.iter().map(|(slot, _)| slot).collect();
        assert_eq!(slots, [Slot::Primary, Slot::Delete]);
    }

    #[test]
    fn builder_labels_primary_and_secondary() {
        let actions = all_slots();
        assert_eq!(actions.primary, Some(Action::labeled("Join", 1)));
        assert_eq!(actions.secondary, Some(Action::labeled("Leave", 2)));
        assert_eq!(actions.copy, unlabeled(3));
    }

    #[test]
    fn try_map_converts_every_command_and_keeps_labels() {
        let mapped = all_slots()
            .try_map(|n| Ok::<_, ()>(n.to_string()))
            .expect("all convert");
        assert_eq!(
            mapped.delete,
            Some(Action::labeled("Forget", "5".to_string()))
        );
        assert_eq!(mapped.iter().count(), 6);
    }

    #[test]
    fn try_map_keeps_which_actions_cannot_be_undone() {
        let mapped = all_slots()
            .destructive(Slot::Delete)
            .try_map(|n| Ok::<_, ()>(n.to_string()))
            .expect("all convert");
        let destructive: Vec<Slot> = mapped
            .iter()
            .filter(|(_, action)| action.destructive)
            .map(|(slot, _)| slot)
            .collect();
        assert_eq!(destructive, [Slot::Delete]);
    }

    #[test]
    fn marking_a_slot_destructive_marks_only_that_filled_slot() {
        let actions = EntryActions::new()
            .primary("Join", 1)
            .destructive(Slot::Primary)
            .destructive(Slot::Copy);
        assert_eq!(
            actions.primary,
            Some(Action::labeled("Join", 1).destructive())
        );
        assert!(actions.copy.is_none(), "an empty slot stays empty");
        assert!(!Action::labeled("Join", 1).destructive);
        assert!(!Action::unlabeled(1).destructive);
    }

    #[test]
    fn marking_each_slot_destructive_touches_that_slot_only() {
        for slot in [
            Slot::Primary,
            Slot::Secondary,
            Slot::Copy,
            Slot::Reveal,
            Slot::Delete,
            Slot::OpenSettings,
        ] {
            let marked: Vec<Slot> = all_slots()
                .destructive(slot)
                .iter()
                .filter(|(_, action)| action.destructive)
                .map(|(slot, _)| slot)
                .collect();
            assert_eq!(marked, [slot]);
        }
    }

    #[test]
    fn each_slot_converts_to_the_model_slot_of_the_same_name() {
        use torchsnap_gadget_ui::Slot as Model;
        for (slot, model) in [
            (Slot::Primary, Model::Primary),
            (Slot::Secondary, Model::Secondary),
            (Slot::Copy, Model::Copy),
            (Slot::Reveal, Model::Reveal),
            (Slot::Delete, Model::Delete),
            (Slot::OpenSettings, Model::OpenSettings),
        ] {
            assert_eq!(Model::from(slot), model, "{slot:?}");
        }
    }

    #[test]
    fn try_map_fails_when_one_command_fails() {
        let result = all_slots().try_map(|n| if n == 4 { Err("bad") } else { Ok(n) });
        assert_eq!(result, Err("bad"));
    }
}

#[cfg(test)]
mod result_source_tests {
    use super::ResultSource;

    #[test]
    fn gadget_variant_serializes_with_type_and_id_fields() {
        let json = serde_json::to_value(ResultSource::Gadget {
            id: "bangs".to_string(),
        })
        .expect("serialize gadget source");
        assert_eq!(json, serde_json::json!({ "type": "gadget", "id": "bangs" }));
    }

    #[test]
    fn catalog_variant_serializes_with_only_type_field() {
        let json = serde_json::to_value(ResultSource::Catalog).expect("serialize catalog source");
        assert_eq!(json, serde_json::json!({ "type": "catalog" }));
    }

    #[test]
    fn a_search_message_has_no_view_fields() {
        let json = serde_json::to_value(super::SearchMessage::SearchResults {
            source: ResultSource::Catalog,
            entries: Vec::new(),
            matched_prefix: None,
        })
        .expect("serialize search results");
        let mut keys: Vec<&str> = json
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["entries", "matchedPrefix", "source", "type"]);
    }

    #[test]
    fn gadget_id_round_trips_special_characters() {
        let json = serde_json::to_value(ResultSource::Gadget {
            id: "my-weird.gadget-id".to_string(),
        })
        .expect("serialize weird id");
        assert_eq!(
            json["id"],
            serde_json::Value::String("my-weird.gadget-id".into())
        );
    }
}

#[cfg(test)]
mod native_outcome_tests {
    use super::*;

    #[test]
    fn native_outcome_constructors_set_effects_and_host_share() {
        let cases = [
            (NativeOutcome::none(), vec![], None),
            (NativeOutcome::dismiss(), vec![Effect::Dismiss], None),
            (
                NativeOutcome::open_settings(),
                vec![Effect::OpenSettings],
                None,
            ),
            (
                NativeOutcome::open_view("history"),
                vec![Effect::OpenView(ViewRequest::named("history"))],
                None,
            ),
            (NativeOutcome::quit(), vec![], Some(HostEffect::Quit)),
            (
                NativeOutcome::show_settings(),
                vec![],
                Some(HostEffect::ShowSettings),
            ),
            (
                NativeOutcome::show_devtools(),
                vec![],
                Some(HostEffect::ShowDevtools),
            ),
        ];
        for (outcome, effects, host) in cases {
            assert_eq!(outcome.effects, effects);
            assert_eq!(outcome.host, host);
        }
    }
}
