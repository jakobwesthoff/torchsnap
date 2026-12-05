// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

use crate::ScoredInline;
use crate::node::{Content, Tone};
use crate::ui::Key;
use crate::{Action, Actions};

/// An icon for a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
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
    pub fn from_wire(kind: &str, value: &str) -> Option<Icon> {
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case", rename_all_fields = "kebab-case")]
#[non_exhaustive]
pub enum Accessory {
    Text(String),
    /// A point in time, written out relative to now.
    Time {
        unix_seconds: i64,
    },
    Badge {
        label: String,
        #[serde(default)]
        tone: Tone,
    },
    /// An icon, spoken by its label; without one a screen reader skips it.
    #[non_exhaustive]
    Icon {
        icon: Icon,
        #[serde(default, skip_serializing_if = "Option::is_none")]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct Item<M> {
    key: Key,
    #[serde(default)]
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<Icon>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    title_highlights: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subtitle_highlights: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    accessories: Vec<Accessory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cell: Option<Cell>,
    #[serde(default, skip_serializing_if = "Actions::is_empty")]
    actions: Actions<M>,
}

/// What a grid's cell shows of its item: an icon, or a few leaves (texts,
/// icons, badges, times) in stacks. The item's title is the cell's name and
/// its caption, so a cell need not repeat it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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

    /// The nodes the row takes in a tree: its own, one per accessory and
    /// those of its cell.
    pub fn wire_nodes(&self) -> usize {
        1 + self.accessories.len()
            + self
                .cell
                .as_ref()
                .map_or(0, |cell| cell.content().wire_nodes())
    }

    /// The row with every command turned into another by `convert`. A
    /// command that does not convert fails the row, naming its slot.
    pub(crate) fn map_commands<D>(
        &self,
        convert: &mut crate::encode::Convert<'_, M, D>,
    ) -> Result<Item<D>, crate::encode::EncodeError> {
        Ok(Item {
            key: self.key.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            icon: self.icon.clone(),
            keywords: self.keywords.clone(),
            title_highlights: self.title_highlights.clone(),
            subtitle_highlights: self.subtitle_highlights.clone(),
            accessories: self.accessories.clone(),
            cell: self.cell.clone(),
            actions: self.actions.map_commands(convert)?,
        })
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
#[non_exhaustive]
pub struct Scored<M> {
    pub score: u32,
    pub item: Item<M>,
}

/// The rows of a search response or of a published catalog, as the tree
/// carries them: a catalog's rows hold no score, since the host scores
/// them itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "C: Serialize", deserialize = "C: Deserialize<'de>"))]
pub struct Results<C> {
    pub items: Vec<ResultItem<C>>,
}

/// One row of [`Results`] and its score, when it has one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "C: Serialize", deserialize = "C: Deserialize<'de>"))]
pub struct ResultItem<C> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<u32>,
    pub item: Item<C>,
}

impl<C> Results<C> {
    /// The nodes the rows take: the results root and each row with its
    /// accessories and cell.
    pub fn wire_nodes(&self) -> usize {
        1 + self
            .items
            .iter()
            .map(|row| row.item.wire_nodes())
            .sum::<usize>()
    }
}

/// What a gadget's search answers.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct QueryResponse<M> {
    /// `None`: the gadget does not take part in this query. `Some`
    /// replaces the rows it sent before for this query.
    pub results: Option<Vec<Scored<M>>>,
    /// The gadget's answer for the inline slot above the results. At
    /// most one inline view shows, the best one of all gadgets.
    pub inline: Option<ScoredInline<M>>,
}

impl<M> QueryResponse<M> {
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
#[path = "item_tests.rs"]
mod tests;
