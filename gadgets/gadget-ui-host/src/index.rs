// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host's tables need from a checked tree of primitives, found in
//! one walk in tree order: the actionables with their actions, the
//! overlay's dismiss command, the markdown documents, the images and
//! picture icons to load, and the lists and grids whose excerpts the host
//! asks for. Every entry carries the node's path on the kit's scheme
//! (`torchsnap_ui_kit::path`) under the empty start, the one the renderer
//! names the node by below its root segment.

use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Icon, Primitive, path};

/// An actionable of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Indexed<'t, A> {
    pub path: String,
    pub key: &'t str,
    /// What a screen reader names it by.
    pub label: &'t Line,
    pub actions: &'t Actions<A>,
    /// Whether it stands in a row or cell of a list or grid, so its key
    /// names an item for frecency.
    pub item: bool,
    /// Whether it is disabled: it stays in the tables, so its row can be
    /// selected and named, but none of its actions runs.
    pub disabled: bool,
    /// What the launcher's search field shows while it is selected.
    pub query_preview: Option<&'t Line>,
}

/// A list or grid of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedCollection {
    pub path: String,
    /// The keys of its keyed ancestors and its own, `/`-joined: the name a
    /// excerpt of its rows goes by.
    pub key_path: String,
    /// The items of the whole collection.
    pub total: u32,
    /// The index of the first item sent.
    pub offset: u32,
    /// The items sent.
    pub sent: u32,
}

/// What [`index`] finds.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeIndex<'t, A> {
    pub actionables: Vec<Indexed<'t, A>>,
    /// The overlay's path and its dismiss command.
    pub overlay: Option<(String, Option<&'t A>)>,
    /// Each markdown document by its node's path.
    pub markdown: Vec<(String, &'t str)>,
    pub images: Vec<&'t ImageSource>,
    /// Icons that are pictures to load: a data URL, a package file or an
    /// application's icon.
    pub icons: Vec<&'t Icon>,
    pub collections: Vec<IndexedCollection>,
}

/// Indexes a checked tree. A placeholder of a list or grid adds its images
/// and icons only, as it holds nothing that runs or opens.
pub fn index<A>(tree: &Primitive<A>) -> TreeIndex<'_, A> {
    let mut found = TreeIndex {
        actionables: Vec::new(),
        overlay: None,
        markdown: Vec::new(),
        images: Vec::new(),
        icons: Vec::new(),
        collections: Vec::new(),
    };
    let at = Place {
        parent: "",
        keys: "",
        position: 0,
        item: false,
        placeholder: false,
    };
    node(tree, &at, &mut found);
    found
}

struct Place<'p> {
    parent: &'p str,
    keys: &'p str,
    position: usize,
    item: bool,
    placeholder: bool,
}

fn node<'t, A>(primitive: &'t Primitive<A>, at: &Place<'_>, found: &mut TreeIndex<'t, A>) {
    let key = path::key_of(primitive);
    let here = path::child(at.parent, key, at.position);
    let keys = path::key_path_child(at.keys, key);
    let below = Place {
        parent: &here,
        keys: &keys,
        position: 0,
        item: at.item,
        placeholder: at.placeholder,
    };
    match primitive {
        Primitive::Div(div) => {
            for (position, child) in div.children.iter().enumerate() {
                node(child, &Place { position, ..below }, found);
            }
        }
        Primitive::VirtualList(list) => {
            collection(
                &here,
                &keys,
                list.total,
                list.offset,
                list.rows.len(),
                at,
                found,
            );
            items(
                list.rows.built(),
                list.offset,
                &list.placeholder,
                &below,
                found,
            );
        }
        Primitive::VirtualGrid(grid) => {
            collection(
                &here,
                &keys,
                grid.total,
                grid.offset,
                grid.cells.len(),
                at,
                found,
            );
            items(
                grid.cells.built(),
                grid.offset,
                &grid.placeholder,
                &below,
                found,
            );
        }
        Primitive::Actionable(actionable) => {
            if !at.placeholder {
                found.actionables.push(Indexed {
                    path: here.clone(),
                    key: &actionable.key,
                    label: &actionable.label,
                    actions: &actionable.actions,
                    item: at.item,
                    disabled: actionable.disabled,
                    query_preview: actionable.query_preview.as_ref(),
                });
            }
            node(&actionable.child, &below, found);
        }
        Primitive::Tabgroup(group) => node(&group.child, &below, found),
        Primitive::Overlay(overlay) => {
            if !at.placeholder {
                found.overlay = Some((here.clone(), overlay.dismiss.as_ref()));
            }
            node(&overlay.child, &below, found);
        }
        Primitive::Animate(animate) => node(&animate.child, &below, found),
        Primitive::Markdown(markdown) => {
            if !at.placeholder {
                found.markdown.push((here, &markdown.source));
            }
        }
        Primitive::Image(image) => found.images.push(&image.source),
        Primitive::Icon(icon) => {
            if matches!(
                icon.icon,
                Icon::DataUrl(_) | Icon::AssetIcon(_) | Icon::AppIcon(_)
            ) {
                found.icons.push(&icon.icon);
            }
        }
        Primitive::Text(_) | Primitive::Time(_) => {}
    }
}

/// Records a list or grid, unless it stands in a placeholder.
fn collection<A>(
    path: &str,
    key_path: &str,
    total: Option<u32>,
    offset: u32,
    sent: usize,
    at: &Place<'_>,
    found: &mut TreeIndex<'_, A>,
) {
    if at.placeholder {
        return;
    }
    let sent = u32::try_from(sent).unwrap_or(u32::MAX);
    found.collections.push(IndexedCollection {
        path: path.to_owned(),
        key_path: key_path.to_owned(),
        total: total.unwrap_or(sent),
        offset,
        sent,
    });
}

/// The rows or cells of a collection, each at its index in the whole
/// collection, then its placeholder.
fn items<'t, A>(
    items: &'t [Primitive<A>],
    offset: u32,
    placeholder: &'t Primitive<A>,
    below: &Place<'_>,
    found: &mut TreeIndex<'t, A>,
) {
    for (index, item) in items.iter().enumerate() {
        let at = Place {
            position: offset as usize + index,
            item: true,
            ..*below
        };
        node(item, &at, found);
    }
    let at = Place {
        placeholder: true,
        ..*below
    };
    node(placeholder, &at, found);
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
