// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Action, Actions, Icon, InlineTree, Key};

/// One row of a result list. The fields are private so the row can grow
/// without a source change in gadgets: they build it with [`item`].
///
/// The row's texts are [`Line`]s: the builders clean and cut what they are
/// given, and a row on the wire whose text is not a line fails to read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
pub struct Item<M> {
    key: Key,
    #[serde(default)]
    title: Line,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subtitle: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<Icon>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords: Vec<Line>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    title_highlights: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subtitle_highlights: Vec<u32>,
    #[serde(default, skip_serializing_if = "Actions::is_empty")]
    actions: Actions<M>,
}

/// Start a row: `key` identifies it within its list, `title` is what the
/// user reads. A title that is no line (it holds control characters or is
/// longer than a line) is cleaned and cut like [`Line::sanitized`] does.
pub fn item<M>(key: impl Into<Key>, title: impl Into<Line>) -> Item<M> {
    Item {
        key: key.into(),
        title: title.into(),
        subtitle: None,
        icon: None,
        keywords: Vec::new(),
        title_highlights: Vec::new(),
        subtitle_highlights: Vec::new(),
        actions: Actions::new(),
    }
}

impl<M> Item<M> {
    pub fn subtitle(mut self, text: impl Into<Line>) -> Self {
        self.subtitle = Some(text.into());
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn keywords(mut self, keywords: impl IntoIterator<Item = impl Into<Line>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// UTF-16 code unit offsets to highlight in the title, strictly
    /// ascending.
    pub fn title_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.title_highlights = offsets;
        self
    }

    /// UTF-16 code unit offsets to highlight in the subtitle, strictly
    /// ascending.
    pub fn subtitle_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.subtitle_highlights = offsets;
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
        self.title.as_str()
    }

    pub fn subtitle_text(&self) -> Option<&str> {
        self.subtitle.as_ref().map(Line::as_str)
    }

    pub fn icon_ref(&self) -> Option<&Icon> {
        self.icon.as_ref()
    }

    pub fn keyword_list(&self) -> &[Line] {
        &self.keywords
    }

    pub fn title_highlight_offsets(&self) -> &[u32] {
        &self.title_highlights
    }

    pub fn subtitle_highlight_offsets(&self) -> &[u32] {
        &self.subtitle_highlights
    }

    pub fn actions(&self) -> &Actions<M> {
        &self.actions
    }

    /// The nodes the row takes in a tree: its own.
    pub fn wire_nodes(&self) -> usize {
        1
    }

    /// The row with every command turned into another by `convert`. A
    /// command that does not convert fails the row, naming its slot. The
    /// highlight offsets that lie outside their text stay behind: the host
    /// refuses a row that holds one, and a builder that cleaned or cut the
    /// text can leave offsets of the longer text.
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
            title_highlights: within(&self.title_highlights, Some(self.title.as_str())),
            subtitle_highlights: within(
                &self.subtitle_highlights,
                self.subtitle.as_ref().map(Line::as_str),
            ),
            actions: crate::encode::map_actions(&self.actions, convert)?,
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
            actions: self.actions,
        }
    }
}

/// The offsets of `offsets` that lie inside `text`, counted in UTF-16 code
/// units; all of them are outside a text that is not there.
fn within(offsets: &[u32], text: Option<&str>) -> Vec<u32> {
    let length = text.map_or(0, |text| text.encode_utf16().count());
    offsets
        .iter()
        .copied()
        .filter(|&offset| (offset as usize) < length)
        .collect()
}

/// The parts of an [`Item`], as [`Item::into_parts`] returns them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ItemParts<M> {
    pub key: Key,
    pub title: Line,
    pub subtitle: Option<Line>,
    pub icon: Option<Icon>,
    pub keywords: Vec<Line>,
    pub title_highlights: Vec<u32>,
    pub subtitle_highlights: Vec<u32>,
    pub actions: Actions<M>,
}

/// A row and its rank. Built with [`Item::scored`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[serde(bound(serialize = "C: Serialize", deserialize = "C: Deserialize<'de>"))]
pub struct Results<C> {
    pub items: Vec<ResultItem<C>>,
}

/// One row of [`Results`] and its score, when it has one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(bound(serialize = "C: Serialize", deserialize = "C: Deserialize<'de>"))]
pub struct ResultItem<C> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<u32>,
    pub item: Item<C>,
}

impl<C> Results<C> {
    /// The nodes the rows take: the results root and each row.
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
    pub inline: Option<InlineTree<M>>,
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
    pub fn inline(inline: InlineTree<M>) -> Self {
        Self::nothing().with_inline(inline)
    }

    /// Add an inline view to the answer.
    pub fn with_inline(mut self, inline: InlineTree<M>) -> Self {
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
