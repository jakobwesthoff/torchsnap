// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads a tree of layout primitives, as gadget API 0.20 sends it: the
//! JSON text is decoded strictly (`decode`), then walked once. Whatever is
//! wrong refuses the whole tree with the node's path and the reason, so
//! the author fixes it where it comes from; nothing is repaired. A text
//! that does not fit its `Line` or `Block` already fails the decode.
//!
//! The walk refuses a tree that nests deeper or holds more nodes,
//! children, items, sections or images than the caps allow; more bytes of
//! text in all its strings together than `Caps::tree_text_bytes`, since
//! every frame lays out all the text a tree shows; a list or grid taller
//! than the scroll offset reaches (`Caps::collection_points`); a key that
//! is blank, too long, holds control characters or is used by an earlier
//! sibling; a value outside its bounds (each primitive's `check`); an
//! action whose command is over the payload cap or whose label is blank
//! or no fit line; an image key that could not name an image; a spin
//! around anything but an icon with a `hero` source, the only one the
//! renderer turns.
//!
//! Where a tab stop may stand is the kit's stop walk's to say
//! (`torchsnap_ui_kit::stops`), which the renderer builds its stops from:
//! the check refuses the first placement the walk refuses, such as a list
//! inside a tabgroup, an overlay inside a row, an actionable below the root
//! of a row, a tabgroup without an actionable, a second overlay or a `div`
//! with a `pressed` look outside every actionable. A
//! tabgroup's `initial` that names none of its members is a bad value. Two
//! tabgroups, scrolling `div`s, lists or grids under one key path are a
//! duplicate key: the renderer keeps their state by it, and the host asks
//! for a collection's excerpt by it.
//!
//! Some content is display only: a stats tree, an inline view's content and
//! the placeholder of a list or grid. Nothing there runs a command or asks
//! for an excerpt, so it holds no actionable, tab group, overlay, list, grid
//! or scrolling `div`.
//!
//! Paths are the kit's (`torchsnap_ui_kit::path`) under the empty start, so
//! a refusal names the node as the host's tables and the renderer do.

use std::collections::HashSet;

use torchsnap_gadget_ui::limits::MAX_BLOB_KEY_BYTES;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::stops::{Placement, Stops};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::Animation;
use torchsnap_ui_kit::{Actions, Icon, InlineTree, MAX_INLINE_SCORE, Primitive, Report, path};

use crate::decode::decode;
use crate::report::{Caps, Refusal, RefusalKind};
use crate::rows::{too_deep, usable_key};

/// The most `image` primitives one tree holds; one more refuses the tree.
const MAX_IMAGES: usize = 256;

/// The roots a gadget sends a tree for. Each has its own rules, and a
/// refusal names the root it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// A view's tree.
    View,
    /// An inline view above the results: an [`InlineTree`].
    Inline,
    /// What a stats item of the gadget's settings page shows.
    Stats,
    /// A view item of the gadget's settings page: a launcher view's rules,
    /// without what a page has no room for.
    SettingsView,
}

impl Root {
    pub fn name(self) -> &'static str {
        match self {
            Root::View => "view",
            Root::Inline => "inline",
            Root::Stats => "stats",
            Root::SettingsView => "settings view",
        }
    }
}

/// Reads a tree from the text a gadget sent over the wire, as
/// `Primitive::from_wire(&tree, Root::View, &caps)`. The types live in the
/// kit, which every gadget builds, and the checks belong to the host
/// (ADR 129), so reading is a trait of this crate.
pub trait FromWire: Sized {
    /// Decodes and checks `tree` as the root `root`.
    fn from_wire(tree: &TreeJson, root: Root, caps: &Caps) -> Result<Self, Refusal>;
}

impl FromWire for Primitive<String> {
    fn from_wire(tree: &TreeJson, root: Root, caps: &Caps) -> Result<Self, Refusal> {
        let display_only = match root {
            Root::View | Root::SettingsView => false,
            Root::Stats => true,
            Root::Inline => {
                return Err(refuse(
                    RefusalKind::WrongRoot,
                    root.name(),
                    "an inline view reads as an inline tree, with its key and title",
                ));
            }
        };
        let node: Primitive<String> = decode(tree, root.name(), caps)?;
        Walk::new(caps).root(&node, display_only, root == Root::SettingsView)?;
        stop_placements(&node)?;
        Ok(node)
    }
}

impl FromWire for InlineTree<String> {
    fn from_wire(tree: &TreeJson, root: Root, caps: &Caps) -> Result<Self, Refusal> {
        if root != Root::Inline {
            return Err(refuse(
                RefusalKind::WrongRoot,
                root.name(),
                "an inline tree is the root of an inline view only",
            ));
        }
        let inline: InlineTree<String> = decode(tree, root.name(), caps)?;
        let at = root.name();
        let usable = (inline.key.len() <= caps.raw_key_bytes)
            .then(|| usable_key(&inline.key, caps))
            .flatten()
            .filter(|cleaned| *cleaned == inline.key);
        if usable.is_none() {
            return Err(refuse(
                RefusalKind::MissingKey,
                at,
                format!(
                    "an inline view's key is 1 to {} bytes, not blank, without control characters",
                    caps.key_bytes
                ),
            ));
        }
        if inline.title.trim().is_empty() {
            return Err(refuse(
                RefusalKind::BlankTitle,
                at,
                "an inline view needs a title",
            ));
        }
        if inline.score > MAX_INLINE_SCORE {
            return Err(refuse(
                RefusalKind::BadValue,
                at,
                format!(
                    "score: {} is above the highest score, {MAX_INLINE_SCORE}",
                    inline.score
                ),
            ));
        }
        actions(&inline.actions, at, caps)?;
        let mut walk = Walk::new(caps);
        walk.text(
            inline.key.len() + inline.title.len() + actions_text_bytes(&inline.actions),
            at,
        )?;
        walk.root(&inline.content, true, false)?;
        stop_placements(&inline.content)?;
        Ok(inline)
    }
}

fn refuse(kind: RefusalKind, path: &str, reason: impl std::fmt::Display) -> Refusal {
    Refusal {
        kind,
        detail: format!("{path}: {reason}"),
    }
}

/// Each action of `actions` runs a command the payload cap allows and, with
/// a label of its own, shows a fit, not blank line.
pub(crate) fn actions(actions: &Actions<String>, path: &str, caps: &Caps) -> Result<(), Refusal> {
    let slots = [
        &actions.primary,
        &actions.secondary,
        &actions.copy,
        &actions.reveal,
        &actions.delete,
        &actions.open_settings,
    ];
    for action in slots.into_iter().flatten() {
        command(&action.command, path, caps)?;
        if let Some(label) = &action.label
            && (label.trim().is_empty() || Line::new(label.as_str()).is_err())
        {
            return Err(refuse(
                RefusalKind::BadValue,
                path,
                "an action's label is one line of text, not blank, without control characters",
            ));
        }
    }
    Ok(())
}

/// The first placement the kit's stop walk refuses. It runs after the
/// check's own walk, which has bounded the tree's depth and size.
fn stop_placements(node: &Primitive<String>) -> Result<(), Refusal> {
    let walked = Stops::of(node, "");
    match walked.refusals.into_iter().next() {
        None => Ok(()),
        Some(misplaced) => {
            let kind = match misplaced.placement {
                Placement::UnknownInitial(_) => RefusalKind::BadValue,
                Placement::SharedKeyPath(_) => RefusalKind::DuplicateKey,
                _ => RefusalKind::MisplacedKind,
            };
            Err(refuse(kind, &misplaced.path, misplaced.placement))
        }
    }
}

/// A command stays within the payload cap.
fn command(command: &str, path: &str, caps: &Caps) -> Result<(), Refusal> {
    if command.len() > caps.action_payload {
        return Err(refuse(
            RefusalKind::ActionTooLarge,
            path,
            format!("an action command is over {} bytes", caps.action_payload),
        ));
    }
    Ok(())
}

/// Where the walk stands: whether the content is display only.
#[derive(Debug, Clone, Copy)]
struct Within {
    display_only: bool,
    /// The content is a view item of a settings page.
    settings_page: bool,
}

/// A node's place in the tree: its parent's path, its position among its
/// siblings, and its depth.
struct Place<'p> {
    parent: &'p str,
    position: usize,
    depth: usize,
}

struct Walk<'a> {
    caps: &'a Caps,
    nodes: usize,
    images: usize,
    /// The bytes of every string met so far.
    text_bytes: usize,
}

impl<'a> Walk<'a> {
    fn new(caps: &'a Caps) -> Self {
        Walk {
            caps,
            nodes: 0,
            images: 0,
            text_bytes: 0,
        }
    }

    fn root(
        &mut self,
        node: &Primitive<String>,
        display_only: bool,
        settings_page: bool,
    ) -> Result<(), Refusal> {
        let within = Within {
            display_only,
            settings_page,
        };
        let place = Place {
            parent: "",
            position: 0,
            depth: 0,
        };
        self.node(node, &place, within, &mut HashSet::new())
    }

    /// Checks `node` at `place`; `siblings` holds the keys of the siblings
    /// before it.
    fn node(
        &mut self,
        node: &Primitive<String>,
        place: &Place<'_>,
        within: Within,
        siblings: &mut HashSet<String>,
    ) -> Result<(), Refusal> {
        self.nodes += 1;
        let key = path::key_of(node);
        let path = path::child(place.parent, key, place.position);
        if self.nodes > self.caps.nodes {
            return Err(refuse(
                RefusalKind::TooManyNodes,
                &path,
                format!("the tree holds more than {} nodes", self.caps.nodes),
            ));
        }
        if let Some(key) = key {
            self.key(key, siblings, &path)?;
        }
        if place.depth > self.caps.depth {
            return Err(too_deep(&path, place.depth, self.caps));
        }
        let mut report = Report::new();
        node.check(&mut report);
        if let Some(problem) = report.into_problems().into_iter().next() {
            return Err(refuse(
                RefusalKind::BadValue,
                &path,
                format!("{}: {}", problem.field, problem.message),
            ));
        }
        if within.display_only {
            display_only(node, &path)?;
        }
        if within.settings_page {
            settings_page(node, &path)?;
        }
        self.text(own_text_bytes(node), &path)?;

        let below = Place {
            parent: &path,
            position: 0,
            depth: place.depth + 1,
        };
        match node {
            Primitive::Div(div) => {
                list(
                    div.children.len(),
                    self.caps.container_children,
                    &path,
                    "children",
                )?;
                self.children(&div.children, &below, 0, within)
            }
            Primitive::VirtualList(virtual_list) => {
                // The check of the props has bounded the heights, and the
                // sections to ones that start inside the list.
                self.collection_height(virtual_list.content_points(), &path)?;
                list(virtual_list.rows.len(), self.caps.items, &path, "rows")?;
                list(
                    virtual_list.sections.len(),
                    self.caps.sections,
                    &path,
                    "sections",
                )?;
                // A row's position is its index in the whole list, as the
                // renderer names it.
                self.children(
                    virtual_list.rows.built(),
                    &below,
                    virtual_list.offset as usize,
                    within,
                )?;
                self.placeholder(&virtual_list.placeholder, &below)
            }
            Primitive::VirtualGrid(grid) => {
                self.collection_height(grid.content_points(), &path)?;
                list(grid.cells.len(), self.caps.items, &path, "cells")?;
                self.children(grid.cells.built(), &below, grid.offset as usize, within)?;
                self.placeholder(&grid.placeholder, &below)
            }
            Primitive::Actionable(actionable) => {
                actions(&actionable.actions, &path, self.caps)?;
                self.only_child(&actionable.child, &below, within)
            }
            Primitive::Tabgroup(group) => self.only_child(&group.child, &below, within),
            Primitive::Overlay(overlay) => {
                if let Some(dismiss) = &overlay.dismiss {
                    command(dismiss, &path, self.caps)?;
                }
                self.only_child(&overlay.child, &below, within)
            }
            Primitive::Animate(animate) => {
                if animate.animation == Animation::Spin
                    && !matches!(
                        &animate.child,
                        Primitive::Icon(props) if matches!(props.icon, Icon::Hero(_))
                    )
                {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "a spin turns only an icon with a `hero` source",
                    ));
                }
                self.only_child(&animate.child, &below, within)
            }
            Primitive::Image(image) => {
                self.images += 1;
                if self.images > MAX_IMAGES {
                    return Err(refuse(
                        RefusalKind::TooManyImages,
                        &path,
                        format!("a tree shows at most {MAX_IMAGES} images"),
                    ));
                }
                self.image_source(&image.source, &path)
            }
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Markdown(_) => Ok(()),
        }
    }

    /// The node's key is fit to identify it: 1 to `key_bytes` bytes, not
    /// blank, without control characters, and not taken by an earlier
    /// sibling.
    fn key(&self, key: &str, siblings: &mut HashSet<String>, path: &str) -> Result<(), Refusal> {
        let usable = (key.len() <= self.caps.raw_key_bytes)
            .then(|| usable_key(key, self.caps))
            .flatten()
            .filter(|cleaned| cleaned == key);
        if usable.is_none() {
            return Err(refuse(
                RefusalKind::MissingKey,
                path,
                format!(
                    "a key is 1 to {} bytes, not blank, without control characters",
                    self.caps.key_bytes
                ),
            ));
        }
        if !siblings.insert(key.to_owned()) {
            return Err(refuse(
                RefusalKind::DuplicateKey,
                path,
                format!("the key {key:?} is used by an earlier sibling"),
            ));
        }
        Ok(())
    }

    /// Adds `bytes` of text and refuses the tree once it holds more than
    /// the cap: every frame lays out all the text a tree shows.
    fn text(&mut self, bytes: usize, path: &str) -> Result<(), Refusal> {
        self.text_bytes = self.text_bytes.saturating_add(bytes);
        if self.text_bytes > self.caps.tree_text_bytes {
            return Err(refuse(
                RefusalKind::TooMuchText,
                path,
                format!(
                    "the tree holds more than {} bytes of text",
                    self.caps.tree_text_bytes
                ),
            ));
        }
        Ok(())
    }

    /// A list or grid `height` points high stays within the points its
    /// scroll offset reaches.
    fn collection_height(&self, height: f64, path: &str) -> Result<(), Refusal> {
        if height > f64::from(self.caps.collection_points) {
            return Err(refuse(
                RefusalKind::ListTooLong,
                path,
                format!(
                    "up to {height:.0} points high, the limit is {}",
                    self.caps.collection_points
                ),
            ));
        }
        Ok(())
    }

    /// An image names a usable key or a file of the package.
    fn image_source(&self, source: &ImageSource, path: &str) -> Result<(), Refusal> {
        let fit = match source {
            ImageSource::Key(key) => usable_key(key, self.caps).is_some_and(|clean| clean == *key),
            ImageSource::Asset(asset) => !asset.trim().is_empty(),
            ImageSource::Blob(key) => !key.is_empty() && key.len() <= MAX_BLOB_KEY_BYTES,
        };
        if fit {
            Ok(())
        } else {
            Err(refuse(
                RefusalKind::BadValue,
                path,
                "an image names a usable key, a file of the package or a blob's key of 1 to 128 bytes",
            ))
        }
    }

    /// The children of a container, the first at `first`: 0, or the
    /// offset of an excerpt of rows.
    fn children(
        &mut self,
        children: &[Primitive<String>],
        below: &Place<'_>,
        first: usize,
        within: Within,
    ) -> Result<(), Refusal> {
        let mut keys = HashSet::new();
        for (index, child) in children.iter().enumerate() {
            let place = Place {
                position: first + index,
                ..*below
            };
            self.node(child, &place, within, &mut keys)?;
        }
        Ok(())
    }

    fn only_child(
        &mut self,
        child: &Primitive<String>,
        below: &Place<'_>,
        within: Within,
    ) -> Result<(), Refusal> {
        self.node(child, below, within, &mut HashSet::new())
    }

    /// The placeholder of a list or grid is drawn for every row not sent,
    /// at paths no table of the host holds, so it is display only.
    fn placeholder(&mut self, child: &Primitive<String>, below: &Place<'_>) -> Result<(), Refusal> {
        let within = Within {
            display_only: true,
            settings_page: false,
        };
        self.only_child(child, below, within)
    }
}

/// The bytes of every string `node` holds in its own props, the nodes it
/// holds left out. The props are taken apart field by field, so a string
/// field a primitive gains later fails to compile here until it counts.
fn own_text_bytes(node: &Primitive<String>) -> usize {
    use torchsnap_ui_kit::primitives::{
        ActionableProps, Alt, AnimateProps, DivProps, IconProps, ImageProps, MarkdownProps,
        OverlayProps, Section, TabgroupProps, TextProps, TimeProps, VirtualGridProps,
        VirtualListProps,
    };
    let key = |key: &Option<String>| key.as_ref().map_or(0, String::len);
    let sections = |sections: &[Section]| {
        sections
            .iter()
            .map(|section| section.title.len())
            .sum::<usize>()
    };
    match node {
        Primitive::Div(props) => {
            let DivProps {
                key: own,
                layout: _,
                sizing: _,
                overflow: _,
                look: _,
                scrolled_by_search_field: _,
                children: _,
            } = &**props;
            key(own)
        }
        Primitive::Text(props) => {
            let TextProps {
                text,
                size: _,
                weight: _,
                family: _,
                color: _,
                color_in: _,
                max_lines: _,
                wrap: _,
                align: _,
                highlights: _,
            } = props;
            text.len()
        }
        Primitive::Time(props) => {
            let TimeProps {
                unix_seconds: _,
                style: _,
                size: _,
                weight: _,
                family: _,
                color: _,
                color_in: _,
            } = props;
            0
        }
        Primitive::Icon(props) => {
            let IconProps {
                icon,
                size: _,
                color: _,
                color_in: _,
                label,
            } = props;
            icon_text_bytes(icon) + label.as_ref().map_or(0, |label| label.len())
        }
        Primitive::Image(props) => {
            let ImageProps {
                source,
                alt,
                fit: _,
            } = props;
            {
                let source = match source {
                    ImageSource::Asset(value)
                    | ImageSource::Key(value)
                    | ImageSource::Blob(value) => value.len(),
                };
                let alt = match alt {
                    Alt::Text(text) => text.len(),
                    Alt::Decorative => 0,
                };
                source + alt
            }
        }
        Primitive::Markdown(props) => {
            let MarkdownProps { source } = props;
            source.len()
        }
        Primitive::VirtualList(props) => {
            let VirtualListProps {
                key,
                label,
                row_height: _,
                section_height: _,
                total: _,
                offset: _,
                rows: _,
                sections: list_sections,
                placeholder: _,
                scroll_x: _,
                reading: _,
                active: _,
            } = &**props;
            key.len() + label.len() + sections(list_sections)
        }
        Primitive::VirtualGrid(props) => {
            let VirtualGridProps {
                key,
                label,
                min_cell_width: _,
                aspect: _,
                total: _,
                offset: _,
                cells: _,
                placeholder: _,
                active: _,
            } = &**props;
            key.len() + label.len()
        }
        Primitive::Actionable(props) => {
            let ActionableProps {
                key,
                label,
                actions,
                disabled: _,
                query_preview,
                child: _,
            } = &**props;
            key.len()
                + label.len()
                + query_preview.as_ref().map_or(0, |preview| preview.len())
                + actions_text_bytes(actions)
        }
        Primitive::Tabgroup(props) => {
            let TabgroupProps {
                key: own,
                active: _,
                initial,
                child: _,
            } = &**props;
            own.len() + key(initial)
        }
        Primitive::Overlay(props) => {
            let OverlayProps {
                label,
                dismiss,
                child: _,
            } = &**props;
            label.len() + key(dismiss)
        }
        Primitive::Animate(props) => {
            let AnimateProps {
                animation: _,
                child: _,
            } = &**props;
            0
        }
    }
}

/// The bytes of the labels and commands of `actions`.
fn actions_text_bytes(actions: &Actions<String>) -> usize {
    actions
        .iter()
        .map(|(_, action)| action.label.as_ref().map_or(0, String::len) + action.command.len())
        .sum()
}

/// The bytes of an icon's value: a name, a path, a URL or an emoji.
fn icon_text_bytes(icon: &Icon) -> usize {
    match icon {
        Icon::Hero(value)
        | Icon::Emoji(value)
        | Icon::Asset(value)
        | Icon::App(value)
        | Icon::Data(value) => value.len(),
        Icon::Favicon(favicon) => favicon.as_str().len(),
        Icon::Launchable(icon) => icon.as_str().len(),
    }
}

/// Refuses in display-only content what runs a command, takes the
/// keyboard or asks for an excerpt.
fn display_only(node: &Primitive<String>, path: &str) -> Result<(), Refusal> {
    let kind = match node {
        Primitive::Actionable(_) => "an actionable",
        Primitive::Tabgroup(_) => "a tabgroup",
        Primitive::Overlay(_) => "an overlay",
        Primitive::VirtualList(_) => "a virtual list",
        Primitive::VirtualGrid(_) => "a virtual grid",
        Primitive::Div(div) if div.overflow.scrolls() => "a scrolling div",
        _ => return Ok(()),
    };
    Err(refuse(
        RefusalKind::MisplacedKind,
        path,
        format!("{kind} in display-only content (stats, an inline view's content, a placeholder)"),
    ))
}

/// Refuses what a settings page has no room for: it grows with its content
/// and scrolls as a whole, so a collection has no height to be cut to, a
/// scrolling `div` no height to scroll in, and a modal overlay no card to
/// darken.
fn settings_page(node: &Primitive<String>, path: &str) -> Result<(), Refusal> {
    let kind = match node {
        Primitive::Overlay(_) => "an overlay",
        Primitive::VirtualList(_) => "a virtual list",
        Primitive::VirtualGrid(_) => "a virtual grid",
        Primitive::Div(div) if div.overflow.scrolls() => "a scrolling div",
        _ => return Ok(()),
    };
    Err(refuse(
        RefusalKind::MisplacedKind,
        path,
        format!("{kind} in a settings page's view, which has no fixed height to hold it"),
    ))
}

/// A list of `length` elements stays within `cap`.
fn list(length: usize, cap: usize, path: &str, what: &str) -> Result<(), Refusal> {
    if length > cap {
        return Err(refuse(
            RefusalKind::ListTooLong,
            path,
            format!("{length} {what}, the limit is {cap}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "primitive_check_tests.rs"]
mod tests;
