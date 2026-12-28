// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's checked tree of primitives with the tables the host derives
//! from it once: the actions of each actionable, the overlay's dismiss
//! command and each markdown document's links, the parsed documents, the
//! images and picture icons to draw, and each list or grid with its
//! excerpt. Every table is keyed by the node's path on the kit's scheme
//! (`torchsnap_ui_kit::path`) under the empty start, the path the renderer
//! names the node by below its root segment.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use torchsnap_gadget_ui::link::ValidLink;
use torchsnap_gadget_ui_host::index::index;
use torchsnap_markdown::Document;
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Action, Actions, Icon, Primitive, Slot};

use crate::host_api::entry_icon::EntryIcon;

/// A view's tree as the host took it.
#[derive(Debug, Clone)]
pub struct ViewTree {
    /// Shared with each frame the launcher draws of it, so drawing does
    /// not copy the tree.
    pub tree: Arc<Primitive<String>>,
    /// Shared on its own, so a session keeps the tables of the versions it
    /// may still activate without keeping their trees.
    pub actions: Arc<ViewActions>,
    /// Each markdown document, parsed, by its node's path.
    pub markdown: HashMap<String, Arc<Document>>,
    /// The images the tree shows, so the session keeps only their bytes.
    pub images: HashSet<ImageSource>,
    /// The picture icons the tree shows that passed the host's gate, with
    /// what the launcher draws for each. An icon missing here draws
    /// nothing.
    pub icons: HashMap<Icon, EntryIcon>,
    /// The lists and grids of the tree, in tree order.
    pub collections: Vec<CollectionEntry>,
}

/// The documents of a tree's markdown nodes by node path, and the links
/// each keeps, by the same path, in reading order.
#[derive(Debug, Default)]
pub struct ParsedMarkdown {
    pub documents: HashMap<String, Arc<Document>>,
    pub links: HashMap<String, Vec<ValidLink>>,
}

impl ViewTree {
    /// Derives the tables of `tree`, a tree the host's check took: the
    /// actions by actionable path, the overlay's dismiss command, the
    /// lists and grids, and the images. `markdown` parses the markdown
    /// nodes, given as path and source in tree order, and `icons` gives
    /// what the launcher draws for each picture icon it lets through.
    pub fn from_checked(
        tree: Primitive<String>,
        markdown: impl FnOnce(&[(String, &str)]) -> ParsedMarkdown,
        icons: impl FnOnce(&[&Icon]) -> HashMap<Icon, EntryIcon>,
    ) -> Self {
        // The index borrows the tree, so every table is owned before the
        // tree moves into the view.
        let indexed = index(&tree);
        let sources: Vec<(String, &str)> = indexed
            .markdown
            .iter()
            .map(|(path, source)| (path.clone(), *source))
            .collect();
        let parsed = markdown(&sources);
        let icons = icons(&indexed.icons);
        let images = indexed
            .images
            .iter()
            .map(|&source| source.clone())
            .collect();
        let actionables = indexed
            .actionables
            .iter()
            .map(|actionable| {
                (
                    actionable.path.clone(),
                    ActionableEntry {
                        key: actionable.key.to_owned(),
                        label: actionable.label.clone(),
                        actions: actionable.actions.clone(),
                        item: actionable.item,
                        disabled: actionable.disabled,
                        query_preview: actionable.query_preview.cloned(),
                    },
                )
            })
            .collect();
        let overlay = indexed.overlay.as_ref().map(|(path, command)| {
            // The index lists the actionables in tree order, so the
            // first match is the button that comes first.
            let inside = format!("{path}/");
            let escape_label = command.and_then(|command| {
                indexed
                    .actionables
                    .iter()
                    .filter(|actionable| actionable.path.starts_with(&inside))
                    .find(|actionable| {
                        actionable
                            .actions
                            .primary
                            .as_ref()
                            .is_some_and(|primary| primary.command == *command)
                    })
                    .map(|actionable| actionable.label.clone())
            });
            OverlayEntry {
                path: path.clone(),
                dismiss: command.cloned(),
                escape_label,
            }
        });
        let collections = indexed
            .collections
            .iter()
            .map(|collection| CollectionEntry {
                path: collection.path.clone(),
                key_path: collection.key_path.clone(),
                total: collection.total,
                offset: collection.offset,
                sent: collection.sent,
            })
            .collect();
        drop(sources);
        drop(indexed);
        ViewTree {
            tree: Arc::new(tree),
            actions: Arc::new(ViewActions {
                actionables,
                overlay,
                links: parsed.links,
            }),
            markdown: parsed.documents,
            images,
            icons,
            collections,
        }
    }

    /// The list or grid whose excerpt goes by `key_path`.
    pub fn collection(&self, key_path: &str) -> Option<&CollectionEntry> {
        self.collections
            .iter()
            .find(|collection| collection.key_path == key_path)
    }
}

/// What the user can run in one version of a view's tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewActions {
    /// Each actionable by its path.
    pub actionables: HashMap<String, ActionableEntry>,
    /// The open overlay.
    pub overlay: Option<OverlayEntry>,
    /// The links of each markdown document by its node's path, numbered in
    /// reading order over the links the host keeps.
    pub links: HashMap<String, Vec<ValidLink>>,
}

impl ViewActions {
    /// The action in `slot` of the actionable at `path`, with the
    /// actionable; none for a disabled actionable.
    pub fn action(&self, path: &str, slot: Slot) -> Option<(&Action<String>, &ActionableEntry)> {
        let entry = self.actionables.get(path).filter(|entry| !entry.disabled)?;
        let action = entry
            .actions
            .iter()
            .find_map(|(each, action)| (each == slot).then_some(action))?;
        Some((action, entry))
    }

    /// The dismiss command of the overlay at `path`.
    pub fn dismiss(&self, path: &str) -> Option<&str> {
        self.overlay
            .as_ref()
            .filter(|overlay| overlay.path == path)
            .and_then(|overlay| overlay.dismiss.as_deref())
    }

    /// Link `index` of the markdown document at `path`.
    pub fn link(&self, path: &str, index: usize) -> Option<&ValidLink> {
        self.links.get(path)?.get(index)
    }
}

/// The overlay of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayEntry {
    /// Its node's path.
    pub path: String,
    /// The command Escape sends, if the gadget gave one. Escape closes an
    /// overlay either way.
    pub dismiss: Option<String>,
    /// The label of the overlay's first button, in tree order, whose
    /// primary command is the dismiss command: what the footer says Escape
    /// does, such as a dialog's "Keep" or, without a cancel button, its
    /// "Done".
    pub escape_label: Option<Line>,
}

/// An actionable of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionableEntry {
    pub key: String,
    /// What a screen reader names it by, and what the launcher's footer
    /// calls it.
    pub label: Line,
    pub actions: Actions<String>,
    /// It stands in a row or cell of a list or grid, so its key names an
    /// item for frecency.
    pub item: bool,
    /// It is disabled: [`ViewActions::action`] finds none of its actions,
    /// so neither a key nor a click nor the host runs one.
    pub disabled: bool,
    /// What the launcher's search field shows in place of the user's query
    /// while the entry is selected.
    pub query_preview: Option<Line>,
}

/// A list or grid of the tree and the excerpt of its items it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionEntry {
    /// Its node's path.
    pub path: String,
    /// The keys of its keyed ancestors and its own, `/`-joined: the name its
    /// excerpt goes by.
    pub key_path: String,
    /// The items of the whole collection.
    pub total: u32,
    /// The index of the first item sent.
    pub offset: u32,
    /// The items sent.
    pub sent: u32,
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
