// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the validator of rows hands out: the rows of a search response and
//! of a published catalog that passed every rule.

use std::hash::{DefaultHasher, Hash, Hasher};

use torchsnap_ui_kit::Actions;

/// Feed every filled slot's label, command and destructive flag into
/// `hasher`, in slot order.
fn hash_actions(actions: &Actions<String>, hasher: &mut DefaultHasher) {
    for (slot, action) in actions.iter() {
        slot.wire_name().hash(hasher);
        action.label.hash(hasher);
        action.command.hash(hasher);
        action.destructive.hash(hasher);
    }
}

/// One row of a results tree that passed the validator.
///
/// Only this crate builds or changes one. The host reads it through the
/// accessors and takes it apart with [`ValidItem::into_parts`].
///
/// ```compile_fail
/// // The fields are private, so no code outside the crate can put
/// // together a row whose title the validator never cleaned.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::{Actions, Icon, ui};
/// let _forged: model::ValidItem<Icon> = model::ValidItem {
///     key: "row".to_owned(),
///     title: "\u{202e}unclean".to_owned(),
///     subtitle: None,
///     score: 1_000,
///     title_highlights: Vec::new(),
///     subtitle_highlights: Vec::new(),
///     keywords: Vec::new(),
///     icon: None,
///     actions: Actions::new(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidItem<I> {
    pub(crate) key: String,
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    pub(crate) score: u32,
    pub(crate) title_highlights: Vec<u32>,
    pub(crate) subtitle_highlights: Vec<u32>,
    pub(crate) keywords: Vec<String>,
    pub(crate) icon: Option<I>,
    pub(crate) actions: Actions<String>,
}

/// The parts of a [`ValidItem`], as [`ValidItem::into_parts`] returns
/// them. Nothing takes them back, so building one forges nothing.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ValidItemParts<I> {
    pub key: String,
    pub path: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub score: u32,
    pub title_highlights: Vec<u32>,
    pub subtitle_highlights: Vec<u32>,
    pub keywords: Vec<String>,
    pub icon: Option<I>,
    pub actions: Actions<String>,
}

impl<I> ValidItem<I> {
    /// The key the gadget gave the row, after cleaning. No two rows of
    /// one results tree share it.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Where the row stands: `/` and its key.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Cleaned, never blank.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }

    pub fn score(&self) -> u32 {
        self.score
    }

    /// Offsets into the title in UTF-16 units.
    pub fn title_highlights(&self) -> &[u32] {
        &self.title_highlights
    }

    /// Offsets into the subtitle in UTF-16 units.
    pub fn subtitle_highlights(&self) -> &[u32] {
        &self.subtitle_highlights
    }

    pub fn keywords(&self) -> &[String] {
        &self.keywords
    }

    pub fn icon(&self) -> Option<&I> {
        self.icon.as_ref()
    }

    /// The commands are the strings the gadget encoded its messages to.
    pub fn actions(&self) -> &Actions<String> {
        &self.actions
    }

    /// A digest of what the user reads and runs on this row: the title,
    /// the subtitle and the actions. Highlights, keywords and the icon do
    /// not count.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.title.hash(&mut hasher);
        self.subtitle.hash(&mut hasher);
        hash_actions(&self.actions, &mut hasher);
        hasher.finish()
    }

    /// The same row with its icons passed through `resolve`. An icon
    /// `resolve` refuses is dropped; the row stays.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidItem<J> {
        ValidItem {
            key: self.key,
            path: self.path,
            title: self.title,
            subtitle: self.subtitle,
            score: self.score,
            title_highlights: self.title_highlights,
            subtitle_highlights: self.subtitle_highlights,
            keywords: self.keywords,
            icon: self.icon.and_then(&mut *resolve),
            actions: self.actions,
        }
    }

    /// The row's parts, for a host that moves them into its own types.
    pub fn into_parts(self) -> ValidItemParts<I> {
        ValidItemParts {
            key: self.key,
            path: self.path,
            title: self.title,
            subtitle: self.subtitle,
            score: self.score,
            title_highlights: self.title_highlights,
            subtitle_highlights: self.subtitle_highlights,
            keywords: self.keywords,
            icon: self.icon,
            actions: self.actions,
        }
    }
}

/// A results tree that passed the validator.
///
/// Only this crate builds one, so its rows are the ones the validator
/// kept, within the caps and with no key twice.
///
/// ```compile_fail,E0451
/// // The field is private, so no code outside the crate can join the
/// // rows of two valid results into one that holds the key `a` twice.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::ui;
/// use torchsnap_gadget_ui_host::model::Caps;
/// let rows = [ui::item("a", "A").scored(1)];
/// let encoded = model::encode_results(&rows, |_: &u8| unreachable!("no actions"));
/// let valid = || model::validate_results(&encoded.tree, &Caps::HOST).expect("valid").value;
/// let _forged = model::ValidResults {
///     items: valid().into_items().into_iter().chain(valid().into_items()).collect(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidResults<I> {
    pub(crate) items: Vec<ValidItem<I>>,
    /// How many rows past the row limit the validator cut.
    pub(crate) cut: usize,
}

impl<I> ValidResults<I> {
    /// The rows in the gadget's order.
    pub fn items(&self) -> &[ValidItem<I>] {
        &self.items
    }

    /// How many rows past the row limit the validator cut.
    pub fn cut(&self) -> usize {
        self.cut
    }

    /// The rows in the gadget's order, for a host that moves them into
    /// its own types.
    pub fn into_items(self) -> Vec<ValidItem<I>> {
        self.items
    }

    /// The same rows with every icon passed through `resolve`. A row
    /// whose icon `resolve` refuses stays and has no icon.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidResults<J> {
        ValidResults {
            items: self
                .items
                .into_iter()
                .map(|item| item.map_icons(resolve))
                .collect(),
            cut: self.cut,
        }
    }
}
