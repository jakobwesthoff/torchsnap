// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::ScoredInline;
use crate::node::{Content, Tone};
use crate::ui::Key;
use crate::{Action, Actions};

/// An icon for a row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Icon {
    HeroIcon(String),
    DataUrl(String),
    /// A path relative to the gadget root, or a `torchsnap-favicon://`
    /// reference the host handed out.
    AssetIcon(String),
    Emoji(String),
    /// A platform application identifier, such as a macOS bundle id.
    AppIcon(String),
}

impl Icon {
    /// The icon a wire kind name and value stand for. `None` for a kind
    /// outside the closed set, which the validator has refused before.
    pub(crate) fn from_wire(kind: &str, value: &str) -> Option<Icon> {
        let value = value.to_owned();
        Some(match kind {
            "hero-icon" => Icon::HeroIcon(value),
            "data-url" => Icon::DataUrl(value),
            "asset-icon" => Icon::AssetIcon(value),
            "emoji" => Icon::Emoji(value),
            "app-icon" => Icon::AppIcon(value),
            _ => return None,
        })
    }
}

/// What a row of a view's list shows at its right edge. A row shows at
/// most three; the host drops the rest with a diagnostic. A row of the
/// result list shows none.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Accessory {
    Text(String),
    /// A point in time, written out relative to now.
    Time {
        unix_seconds: i64,
    },
    Badge {
        label: String,
        tone: Tone,
    },
    /// An icon, spoken by its label; without one a screen reader skips it.
    #[non_exhaustive]
    Icon {
        icon: Icon,
        label: Option<String>,
    },
}

impl Accessory {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn time(unix_seconds: i64) -> Self {
        Self::Time { unix_seconds }
    }

    pub fn badge(label: impl Into<String>, tone: Tone) -> Self {
        Self::Badge {
            label: label.into(),
            tone,
        }
    }

    /// An icon a screen reader skips. An icon that tells something the
    /// row does not say in words takes [`Accessory::labelled_icon`].
    pub fn icon(icon: Icon) -> Self {
        Self::Icon { icon, label: None }
    }

    /// An icon a screen reader speaks as `label`.
    pub fn labelled_icon(icon: Icon, label: impl Into<String>) -> Self {
        Self::Icon {
            icon,
            label: Some(label.into()),
        }
    }
}

/// One row of a result list. The fields are private so the row can grow
/// without a source change in gadgets: they build it with [`item`].
#[derive(Debug, Clone, PartialEq)]
pub struct Item<M> {
    key: Key,
    title: String,
    subtitle: Option<String>,
    icon: Option<Icon>,
    keywords: Vec<String>,
    title_highlights: Vec<u32>,
    subtitle_highlights: Vec<u32>,
    accessories: Vec<Accessory>,
    cell: Option<Cell>,
    actions: Actions<M>,
}

/// What a grid's cell shows of its item: an icon, or a few leaves (texts,
/// icons, badges, times) in stacks. The item's title is the cell's name and
/// its caption, so a cell need not repeat it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell(pub(crate) Content);

impl Cell {
    /// One icon filling the cell.
    pub fn icon(icon: Icon) -> Self {
        Self(crate::build::icon(icon).into())
    }

    /// Leaves in stacks. The host refuses a tree whose cell holds anything
    /// else.
    pub fn leaves(content: impl Into<Content>) -> Self {
        Self(content.into())
    }

    pub fn content(&self) -> &Content {
        &self.0
    }
}

/// Start a row: `key` identifies it within its list, `title` is what the
/// user reads.
pub fn item<M>(key: impl Into<Key>, title: impl Into<String>) -> Item<M> {
    Item {
        key: key.into(),
        title: title.into(),
        subtitle: None,
        icon: None,
        keywords: Vec::new(),
        title_highlights: Vec::new(),
        subtitle_highlights: Vec::new(),
        accessories: Vec::new(),
        cell: None,
        actions: Actions::new(),
    }
}

impl<M> Item<M> {
    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.subtitle = Some(text.into());
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn keywords(mut self, keywords: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// UTF-16 code unit offsets to highlight in the title.
    pub fn title_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.title_highlights = offsets;
        self
    }

    /// UTF-16 code unit offsets to highlight in the subtitle.
    pub fn subtitle_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.subtitle_highlights = offsets;
        self
    }

    /// Add something to show at the row's right edge, in a view's list.
    pub fn accessory(mut self, accessory: Accessory) -> Self {
        self.accessories.push(accessory);
        self
    }

    /// What the item's cell shows in a grid. A list's row has no cell; the
    /// host drops it there.
    pub fn cell(mut self, cell: Cell) -> Self {
        self.cell = Some(cell);
        self
    }

    /// The Enter action. The launcher has no default label for it.
    pub fn primary(mut self, label: impl Into<String>, message: M) -> Self {
        self.actions = self.actions.primary(label, message);
        self
    }

    /// The Cmd+Enter action. The launcher has no default label for it.
    pub fn secondary(mut self, label: impl Into<String>, message: M) -> Self {
        self.actions = self.actions.secondary(label, message);
        self
    }

    pub fn copy(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.copy(action);
        self
    }

    pub fn reveal(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.reveal(action);
        self
    }

    pub fn delete(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.delete(action);
        self
    }

    pub fn open_settings(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.open_settings(action);
        self
    }

    /// Set every action slot at once, replacing the ones set so far. For
    /// a row whose actions are built apart from the row, as the catalog
    /// entries of a gadget are.
    pub fn with_actions(mut self, actions: Actions<M>) -> Self {
        self.actions = actions;
        self
    }

    /// Rank the row among a search's results.
    pub fn scored(self, score: u32) -> Scored<M> {
        Scored { score, item: self }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn title_text(&self) -> &str {
        &self.title
    }

    pub fn subtitle_text(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }

    pub fn icon_ref(&self) -> Option<&Icon> {
        self.icon.as_ref()
    }

    pub fn keyword_list(&self) -> &[String] {
        &self.keywords
    }

    pub fn title_highlight_offsets(&self) -> &[u32] {
        &self.title_highlights
    }

    pub fn subtitle_highlight_offsets(&self) -> &[u32] {
        &self.subtitle_highlights
    }

    pub fn accessory_list(&self) -> &[Accessory] {
        &self.accessories
    }

    pub fn cell_ref(&self) -> Option<&Cell> {
        self.cell.as_ref()
    }

    pub fn actions(&self) -> &Actions<M> {
        &self.actions
    }

    /// The row's parts, for an encoder that takes the row apart.
    pub fn into_parts(self) -> ItemParts<M> {
        ItemParts {
            key: self.key,
            title: self.title,
            subtitle: self.subtitle,
            icon: self.icon,
            keywords: self.keywords,
            title_highlights: self.title_highlights,
            subtitle_highlights: self.subtitle_highlights,
            accessories: self.accessories,
            cell: self.cell,
            actions: self.actions,
        }
    }
}

/// The parts of an [`Item`], as [`Item::into_parts`] returns them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ItemParts<M> {
    pub key: Key,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<Icon>,
    pub keywords: Vec<String>,
    pub title_highlights: Vec<u32>,
    pub subtitle_highlights: Vec<u32>,
    pub accessories: Vec<Accessory>,
    pub cell: Option<Cell>,
    pub actions: Actions<M>,
}

/// A row and its rank. Built with [`Item::scored`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Scored<M> {
    pub score: u32,
    pub item: Item<M>,
}

/// What a gadget's search answers.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SearchResponse<M> {
    /// `None`: the gadget does not take part in this query. `Some`
    /// replaces the rows it sent before for this query.
    pub results: Option<Vec<Scored<M>>>,
    /// The gadget's answer for the inline slot above the results. At
    /// most one inline view shows, the best one of all gadgets.
    pub inline: Option<ScoredInline<M>>,
}

impl<M> SearchResponse<M> {
    pub fn nothing() -> Self {
        Self {
            results: None,
            inline: None,
        }
    }

    pub fn results(results: Vec<Scored<M>>) -> Self {
        Self {
            results: Some(results),
            inline: None,
        }
    }

    /// An answer that is an inline view only. The gadget takes no part
    /// in the result list.
    pub fn inline(inline: ScoredInline<M>) -> Self {
        Self::nothing().with_inline(inline)
    }

    /// Add an inline view to the answer.
    pub fn with_inline(mut self, inline: ScoredInline<M>) -> Self {
        self.inline = Some(inline);
        self
    }

    /// True when the gadget does not take part in this query: no rows
    /// and no inline view.
    pub fn is_nothing(&self) -> bool {
        self.results.is_none() && self.inline.is_none()
    }

    /// The rows of the answer: empty for a gadget that does not take
    /// part and for one that answered with no rows.
    pub fn rows(&self) -> &[Scored<M>] {
        self.results.as_deref().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_row_has_only_key_and_title() {
        let row: Item<u8> = item("k", "Title");
        assert_eq!(row.key(), "k");
        assert_eq!(row.title_text(), "Title");
        assert_eq!(row.subtitle_text(), None);
        assert_eq!(row.icon_ref(), None);
        assert!(row.keyword_list().is_empty());
        assert!(row.title_highlight_offsets().is_empty());
        assert!(row.subtitle_highlight_offsets().is_empty());
        assert_eq!(row.actions().iter().count(), 0);
    }

    #[test]
    fn every_modifier_sets_its_field() {
        let row = item("k", "Title")
            .subtitle("Sub")
            .icon(Icon::Emoji("x".into()))
            .keywords(["a", "b"])
            .title_highlights(vec![0, 1])
            .subtitle_highlights(vec![2])
            .primary("Open", 1)
            .secondary("More", 2)
            .copy(3)
            .reveal(Action::labeled("Show", 4))
            .delete(5)
            .open_settings(6);
        assert_eq!(row.subtitle_text(), Some("Sub"));
        assert_eq!(row.icon_ref(), Some(&Icon::Emoji("x".into())));
        assert_eq!(row.keyword_list(), ["a", "b"]);
        assert_eq!(row.title_highlight_offsets(), [0, 1]);
        assert_eq!(row.subtitle_highlight_offsets(), [2]);
        assert_eq!(row.actions().iter().count(), 6);
        assert_eq!(row.actions().reveal, Some(Action::labeled("Show", 4)));
        assert_eq!(row.actions().copy, Some(Action::new(3)));
    }

    #[test]
    fn scored_pairs_the_row_with_its_rank() {
        let scored = item::<u8>("k", "T").scored(900);
        assert_eq!(scored.score, 900);
        assert_eq!(scored.item.key(), "k");
    }

    #[test]
    fn into_parts_gives_back_everything() {
        let parts = item("k", "T").subtitle("S").primary("Go", 9).into_parts();
        assert_eq!(parts.key, "k");
        assert_eq!(parts.title, "T");
        assert_eq!(parts.subtitle.as_deref(), Some("S"));
        assert_eq!(parts.actions.primary, Some(Action::labeled("Go", 9)));
    }

    #[test]
    fn with_actions_replaces_the_slots_set_so_far() {
        let row = item("k", "T")
            .primary("Old", 1)
            .copy(2)
            .with_actions(Actions::new().secondary("New", 3));
        assert_eq!(row.actions().primary, None);
        assert_eq!(row.actions().copy, None);
        assert_eq!(row.actions().secondary, Some(Action::labeled("New", 3)));
    }

    #[test]
    fn a_response_tells_nothing_from_no_rows_and_lends_its_rows() {
        let nothing = SearchResponse::<u8>::nothing();
        assert!(nothing.is_nothing());
        assert!(nothing.rows().is_empty());

        let empty = SearchResponse::<u8>::results(Vec::new());
        assert!(!empty.is_nothing(), "an empty list removes earlier rows");
        assert!(empty.rows().is_empty());

        let full = SearchResponse::results(vec![
            item::<u8>("a", "A").scored(2),
            item::<u8>("b", "B").scored(1),
        ]);
        assert!(!full.is_nothing());
        let keys: Vec<&str> = full.rows().iter().map(|row| row.item.key()).collect();
        assert_eq!(keys, ["a", "b"]);
    }

    #[test]
    fn a_response_can_say_nothing_or_hold_rows() {
        assert_eq!(SearchResponse::<u8>::nothing().results, None);
        let rows = vec![item::<u8>("a", "A").scored(1)];
        assert_eq!(SearchResponse::results(rows.clone()).results, Some(rows));
        assert_eq!(
            SearchResponse::<u8>::results(Vec::new()).results,
            Some(Vec::new())
        );
    }
}
