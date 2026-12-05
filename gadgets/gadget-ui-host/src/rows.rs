// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks the rows of a search response and of a published catalog, which
//! stay data records in gadget API 0.12: the trees of views, inline views
//! and stats are trees of primitives (`primitive_check`).
//!
//! The decoder (`decode`) has refused what the types cannot hold. Here the
//! passes run cheapest first and any refusal ends the call: counts and
//! sizes before any text is cleaned, then one walk over the rows that
//! cleans each row's text and drops a row user data has broken.

use std::collections::HashSet;

use crate::decode::decode;
use crate::report::{Caps, Checked, DiagnosticKind, Diagnostics, Refusal, RefusalKind};
use crate::valid_rows::{ValidItem, ValidResults};
use torchsnap_gadget_ui::model::{Item, Results};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::text::{clean_text, cut_graphemes, is_blank};
use torchsnap_ui_kit::{Action, Actions, Icon, Slot};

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
        Icon::HeroIcon(value)
        | Icon::DataUrl(value)
        | Icon::AssetIcon(value)
        | Icon::Emoji(value)
        | Icon::AppIcon(value) => value,
        _ => "",
    }
}

// =========================================================
// Pass 2: the walk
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

struct Walker<'a> {
    caps: &'a Caps,
    diagnostics: Diagnostics,
}

impl Walker<'_> {
    /// Clean one-line text and cut it at the line limit.
    fn line(&mut self, raw: &str, path: &str) -> String {
        let cleaned = clean_text(raw);
        match cut_graphemes(&cleaned, self.caps.line_graphemes) {
            Some(cut) => {
                self.diagnostics.push(
                    DiagnosticKind::TextCut,
                    path,
                    format!("a line is cut at {} graphemes", self.caps.line_graphemes),
                );
                cut
            }
            None => cleaned,
        }
    }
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
/// published catalog.
pub fn validate_results(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    validate_rows(tree, "results", caps)
}

/// The rows of a published catalog, which carry no score.
pub fn validate_catalog(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    validate_rows(tree, "catalog", caps)
}

fn validate_rows(
    tree: &TreeJson,
    root: &str,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    let results: Results<String> = decode(tree, root, caps)?;
    check_nodes_of(results.wire_nodes(), caps)?;
    let mut tally = Tally::new(caps);
    for row in &results.items {
        tally.item(&row.item)?;
    }

    let mut walker = Walker {
        caps,
        diagnostics: Diagnostics::default(),
    };
    let mut keys = HashSet::new();
    let mut items = Vec::new();
    for (position, row) in results.items.iter().enumerate().take(caps.items) {
        let path = format!("/{position}");
        // The results root stands above its rows at depth 0.
        if let Some(item) = walker.item(&row.item, row.score.unwrap_or(0), &path, 1, &mut keys)? {
            items.push(item);
        }
    }
    if results.items.len() > caps.items {
        walker.diagnostics.push(
            DiagnosticKind::ChildrenCut,
            "/",
            format!(
                "{} rows over the limit of {} are cut",
                results.items.len() - caps.items,
                caps.items
            ),
        );
    }
    let cut = results.items.len().saturating_sub(caps.items);
    Ok(walker.diagnostics.finish(ValidResults { items, cut }))
}

// =========================================================
// Resolving the icons of the rows kept
// =========================================================

/// What a host makes of the icons of checked rows. It runs once, after the
/// last refusal, and only for the rows the validator keeps, so rows that
/// are refused or dropped cost the host no lookup.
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

/// Runs `resolve` over checked rows, keeping their diagnostics. Their
/// highlights stay the UTF-16 positions the host scores with.
pub(crate) fn resolve_results<R: Resolve>(
    checked: Checked<ValidResults<Icon>>,
    resolve: &mut R,
) -> Checked<ValidResults<R::Icon>> {
    checked.map(|results| results.map_icons(&mut |icon| resolve.icon(icon)))
}

/// [`validate_results`], then the resolver over the icons of the rows it
/// keeps.
pub fn validate_results_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<Checked<ValidResults<R::Icon>>, Refusal> {
    Ok(resolve_results(validate_results(tree, caps)?, resolve))
}

// =========================================================
// Rows
// =========================================================

impl Walker<'_> {
    /// The actions of a row, `None` when a command is over the payload cap,
    /// which drops the row.
    fn actions(&mut self, actions: &Actions<String>, path: &str) -> Option<Actions<String>> {
        let mut checked = Actions::new();
        for (slot, action) in actions.iter() {
            if action.command.len() > self.caps.action_payload {
                return None;
            }
            let label = action
                .label
                .as_deref()
                .map(|label| self.line(label, path))
                .filter(|label| !is_blank(label));
            let mut kept = match label {
                Some(label) => Action::labeled(label, action.command.clone()),
                None => Action::new(action.command.clone()),
            };
            kept.destructive = action.destructive;
            match slot {
                Slot::Primary => checked.primary = Some(kept),
                Slot::Secondary => checked.secondary = Some(kept),
                Slot::Copy => checked.copy = Some(kept),
                Slot::Reveal => checked.reveal = Some(kept),
                Slot::Delete => checked.delete = Some(kept),
                Slot::OpenSettings => checked.open_settings = Some(kept),
                // `Slot` is `non_exhaustive` for authors; a slot added
                // later has no place in `Actions` until it gets one here.
                _ => {}
            }
        }
        Some(checked)
    }

    fn offsets(&mut self, given: &[u32], name: &str, text: &str, path: &str) -> Vec<u32> {
        let length = text.encode_utf16().count();
        let kept: Vec<u32> = given
            .iter()
            .copied()
            .filter(|&offset| (offset as usize) < length)
            .collect();
        if kept.len() != given.len() {
            self.diagnostics.push(
                DiagnosticKind::HighlightsDropped,
                path,
                format!("{name} offsets outside the text are dropped"),
            );
        }
        kept
    }

    /// One row, or `None` with a diagnostic for a row that cannot be used,
    /// as user data can be bad in ways code cannot prevent: the results
    /// drop it.
    fn item(
        &mut self,
        item: &Item<String>,
        score: u32,
        position_path: &str,
        depth: usize,
        keys: &mut HashSet<String>,
    ) -> Result<Option<ValidItem<Icon>>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(position_path, depth, self.caps));
        }
        let Some(key) = usable_key(item.key(), self.caps) else {
            self.diagnostics.push(
                DiagnosticKind::KeyRejected,
                position_path,
                "a row needs a key of 1 to 128 bytes after cleaning, the row is dropped",
            );
            return Ok(None);
        };
        let path = format!("/{key}");
        if !keys.insert(key.clone()) {
            self.diagnostics.push(
                DiagnosticKind::DuplicateKey,
                &path,
                format!(
                    "the key {key:?} is used by an earlier row or the inline, the row is dropped"
                ),
            );
            return Ok(None);
        }

        let title = self.line(item.title_text(), &path);
        if is_blank(&title) {
            self.diagnostics.push(
                DiagnosticKind::MissingProperty,
                &path,
                "a row needs a title that shows something, the row is dropped",
            );
            return Ok(None);
        }
        let Some(actions) = self.actions(item.actions(), &path) else {
            self.diagnostics.push(
                DiagnosticKind::ActionTooLarge,
                &path,
                format!(
                    "an action command is over {} bytes, the row is dropped",
                    self.caps.action_payload
                ),
            );
            return Ok(None);
        };

        let subtitle = item.subtitle_text().map(|text| self.line(text, &path));
        let title_highlights = self.offsets(
            item.title_highlight_offsets(),
            "title-highlights",
            &title,
            &path,
        );
        let subtitle_highlights = self.offsets(
            item.subtitle_highlight_offsets(),
            "subtitle-highlights",
            subtitle.as_deref().unwrap_or_default(),
            &path,
        );
        let keywords = item
            .keyword_list()
            .iter()
            .map(|keyword| self.line(keyword, &path))
            .collect();
        let icon = item.icon_ref().cloned();
        Ok(Some(ValidItem {
            key,
            path,
            title,
            subtitle,
            score,
            title_highlights,
            subtitle_highlights,
            keywords,
            icon,
            actions,
        }))
    }
}
