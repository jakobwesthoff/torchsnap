// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks the rows of a search response and of a published catalog, which
//! stay data records in gadget API 0.18: the trees of views, inline views
//! and stats are trees of primitives (`primitive_check`).
//!
//! The decoder (`decode`) has refused what the types cannot hold, among
//! them a text that is no line. Here the passes run cheapest first and any
//! refusal ends the call, as it does for a tree: counts and sizes first,
//! then one walk over the rows that refuses the first row to break a rule.
//! Nothing is repaired: a refused answer shows no rows, and the refusal
//! names the row.

use std::collections::HashSet;

use crate::decode::decode;
use crate::primitive_check::actions;
use crate::report::{Caps, Refusal, RefusalKind};
use crate::valid_rows::{ValidItem, ValidResults};
use torchsnap_gadget_ui::model::{Item, Results};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::text::{clean_text, is_blank};
use torchsnap_ui_kit::{Actions, Icon};

fn refuse(kind: RefusalKind, detail: impl Into<String>) -> Refusal {
    Refusal {
        kind,
        detail: detail.into(),
    }
}

// =========================================================
// Pass 1: counts and sizes
// =========================================================

/// Sizes that can be read without cleaning anything: node count, string
/// bytes, list lengths. The decoder has bounded what the text may hold,
/// so this pass runs over memory that is already of a known size.
struct Tally<'a> {
    caps: &'a Caps,
    text_bytes: usize,
    list_elements: usize,
}

impl<'a> Tally<'a> {
    fn new(caps: &'a Caps) -> Self {
        Self {
            caps,
            text_bytes: 0,
            list_elements: 0,
        }
    }

    fn text(&mut self, text: &str) {
        self.text_bytes += text.len();
    }

    fn key(&mut self, key: &str, at: &str) -> Result<(), Refusal> {
        if key.len() > self.caps.raw_key_bytes {
            return Err(refuse(
                RefusalKind::KeyTooLong,
                format!(
                    "{at}: a key of {} bytes, the limit before cleaning is {}",
                    key.len(),
                    self.caps.raw_key_bytes
                ),
            ));
        }
        self.text(key);
        Ok(())
    }

    /// A list of elements of one property: over the cap of one list it
    /// refuses the tree, and every list counts toward the whole tree's.
    fn list(&mut self, length: usize, at: &str) -> Result<(), Refusal> {
        if length > self.caps.list_elements {
            return Err(refuse(
                RefusalKind::ListTooLong,
                format!(
                    "{at}: a list has {length} elements, the limit is {}",
                    self.caps.list_elements
                ),
            ));
        }
        self.list_elements += length;
        Ok(())
    }

    fn finish_node(&self) -> Result<(), Refusal> {
        if self.list_elements > self.caps.tree_list_elements {
            return Err(refuse(
                RefusalKind::TooManyListElements,
                format!(
                    "the lists of the tree hold more than {} elements together",
                    self.caps.tree_list_elements
                ),
            ));
        }
        if self.text_bytes > self.caps.tree_text_bytes {
            return Err(refuse(
                RefusalKind::TooMuchText,
                format!(
                    "the tree holds more than {} bytes of text",
                    self.caps.tree_text_bytes
                ),
            ));
        }
        Ok(())
    }

    fn actions(&mut self, actions: &Actions<String>) {
        for (_, action) in actions.iter() {
            self.text(&action.command);
            if let Some(label) = &action.label {
                self.text(label);
            }
        }
    }

    fn icon(&mut self, icon: &Icon) {
        self.text(icon_value(icon));
    }

    fn item(&mut self, item: &Item<String>) -> Result<(), Refusal> {
        self.key(item.key(), "a row")?;
        self.text(item.title_text());
        self.text(item.subtitle_text().unwrap_or_default());
        self.list(item.keyword_list().len(), "a row's keywords")?;
        for keyword in item.keyword_list() {
            self.text(keyword);
        }
        self.list(item.title_highlight_offsets().len(), "a row's highlights")?;
        self.list(
            item.subtitle_highlight_offsets().len(),
            "a row's highlights",
        )?;
        if let Some(icon) = item.icon_ref() {
            self.icon(icon);
        }
        self.actions(item.actions());
        self.finish_node()
    }
}

/// The node limit for a tree that is no node: an inline's, or rows.
fn check_nodes_of(nodes: usize, caps: &Caps) -> Result<(), Refusal> {
    if nodes > caps.nodes {
        return Err(refuse(
            RefusalKind::TooManyNodes,
            format!("the tree holds {nodes} nodes, the limit is {}", caps.nodes),
        ));
    }
    Ok(())
}

fn icon_value(icon: &Icon) -> &str {
    match icon {
        Icon::Hero(value)
        | Icon::Emoji(value)
        | Icon::Asset(value)
        | Icon::App(value)
        | Icon::Data(value) => value,
        Icon::Favicon(favicon) => favicon.as_str(),
        Icon::Launchable(icon) => icon.as_str(),
    }
}

// =========================================================
// Pass 2: the rules of a row
// =========================================================

/// The refusal of a tree nested deeper than the caps allow.
pub(crate) fn too_deep(at: &str, depth: usize, caps: &Caps) -> Refusal {
    refuse(
        RefusalKind::TooDeep,
        format!(
            "{at}: the content nests to depth {depth}, the limit is {}",
            caps.depth
        ),
    )
}

/// `raw` as a key the host can use: cleaned, not blank, within the cap.
pub(crate) fn usable_key(raw: &str, caps: &Caps) -> Option<String> {
    let cleaned = clean_text(raw);
    (!cleaned.is_empty() && !is_blank(&cleaned) && cleaned.len() <= caps.key_bytes)
        .then_some(cleaned)
}

// =========================================================
// The entry points
// =========================================================

/// Check and decode the tree of a search response's rows, or of a
/// published catalog. The first row to break a rule refuses the tree.
pub fn validate_results(tree: &TreeJson, caps: &Caps) -> Result<ValidResults<Icon>, Refusal> {
    validate_rows(tree, "results", caps)
}

/// The rows of a published catalog, which carry no score.
pub fn validate_catalog(tree: &TreeJson, caps: &Caps) -> Result<ValidResults<Icon>, Refusal> {
    validate_rows(tree, "catalog", caps)
}

fn validate_rows(tree: &TreeJson, root: &str, caps: &Caps) -> Result<ValidResults<Icon>, Refusal> {
    let results: Results<String> = decode(tree, root, caps)?;
    check_nodes_of(results.wire_nodes(), caps)?;
    if results.items.len() > caps.items {
        return Err(refuse(
            RefusalKind::ListTooLong,
            format!(
                "/: {} rows, the limit is {}",
                results.items.len(),
                caps.items
            ),
        ));
    }
    let mut tally = Tally::new(caps);
    for row in &results.items {
        tally.item(&row.item)?;
    }

    let mut keys = HashSet::new();
    let mut items = Vec::new();
    for (position, row) in results.items.iter().enumerate() {
        items.push(check_item(
            &row.item,
            row.score.unwrap_or(0),
            position,
            &mut keys,
            caps,
        )?);
    }
    Ok(ValidResults { items })
}

// =========================================================
// Resolving the icons of the rows kept
// =========================================================

/// What a host makes of the icons of checked rows. It runs once, after the
/// last refusal, so a refused tree costs the host no lookup.
pub trait Resolve {
    /// The icon a host draws.
    type Icon;

    /// The icon the host draws for `icon`; `None` leaves the node without
    /// one.
    fn icon(&mut self, icon: Icon) -> Option<Self::Icon>;
}

/// Leaves every icon as the gadget wrote it.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeepIcons;

impl Resolve for KeepIcons {
    type Icon = Icon;

    fn icon(&mut self, icon: Icon) -> Option<Icon> {
        Some(icon)
    }
}

/// Resolves each icon with a closure.
pub struct Icons<F, J> {
    resolve: F,
    // `J` is the closure's output, so the struct names it without holding one.
    icon: std::marker::PhantomData<fn() -> J>,
}

impl<F: FnMut(Icon) -> Option<J>, J> Icons<F, J> {
    pub fn new(resolve: F) -> Self {
        Self {
            resolve,
            icon: std::marker::PhantomData,
        }
    }
}

impl<F: FnMut(Icon) -> Option<J>, J> Resolve for Icons<F, J> {
    type Icon = J;

    fn icon(&mut self, icon: Icon) -> Option<J> {
        (self.resolve)(icon)
    }
}

/// Runs `resolve` over checked rows. Their highlights stay the UTF-16
/// positions the host scores with.
pub(crate) fn resolve_results<R: Resolve>(
    results: ValidResults<Icon>,
    resolve: &mut R,
) -> ValidResults<R::Icon> {
    results.map_icons(&mut |icon| resolve.icon(icon))
}

/// [`validate_results`], then the resolver over the icons of the rows.
pub fn validate_results_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<ValidResults<R::Icon>, Refusal> {
    Ok(resolve_results(validate_results(tree, caps)?, resolve))
}

// =========================================================
// Rows
// =========================================================

/// One row, or the refusal of the rule it breaks. `position` is the row's
/// place in the list, which names it until its key is known to be usable.
fn check_item(
    item: &Item<String>,
    score: u32,
    position: usize,
    keys: &mut HashSet<String>,
    caps: &Caps,
) -> Result<ValidItem<Icon>, Refusal> {
    let key = usable_key(item.key(), caps)
        .filter(|cleaned| cleaned == item.key())
        .ok_or_else(|| {
            refuse(
                RefusalKind::MissingKey,
                format!(
                    "/{position}: a row's key is 1 to {} bytes, not blank, without control characters",
                    caps.key_bytes
                ),
            )
        })?;
    let path = format!("/{key}");
    if !keys.insert(key.clone()) {
        return Err(refuse(
            RefusalKind::DuplicateKey,
            format!("{path}: the key {key:?} is used by an earlier row"),
        ));
    }
    if is_blank(item.title_text()) {
        return Err(refuse(
            RefusalKind::BlankTitle,
            format!("{path}: a row needs a title that shows something"),
        ));
    }
    actions(item.actions(), &path, caps)?;
    let title_highlights = offsets(
        item.title_highlight_offsets(),
        "title_highlights",
        Some(item.title_text()),
        &path,
    )?;
    let subtitle_highlights = offsets(
        item.subtitle_highlight_offsets(),
        "subtitle_highlights",
        item.subtitle_text(),
        &path,
    )?;
    Ok(ValidItem {
        key,
        path,
        title: item.title_text().to_owned(),
        subtitle: item.subtitle_text().map(str::to_owned),
        score,
        title_highlights,
        subtitle_highlights,
        keywords: item
            .keyword_list()
            .iter()
            .map(|keyword| keyword.as_str().to_owned())
            .collect(),
        icon: item.icon_ref().cloned(),
        actions: item.actions().clone(),
    })
}

/// `given`, when every offset lies inside `text`, counted in UTF-16 code
/// units, the unit the host scores in.
fn offsets(given: &[u32], name: &str, text: Option<&str>, path: &str) -> Result<Vec<u32>, Refusal> {
    let length = text.map_or(0, |text| text.encode_utf16().count());
    if let Some(&offset) = given.iter().find(|&&offset| offset as usize >= length) {
        return Err(refuse(
            RefusalKind::BadValue,
            format!(
                "{path}: {name}: the offset {offset} is outside a text of {length} UTF-16 units"
            ),
        ));
    }
    Ok(given.to_vec())
}
