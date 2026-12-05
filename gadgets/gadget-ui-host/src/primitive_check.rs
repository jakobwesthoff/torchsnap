// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads a tree of layout primitives, as gadget API 0.12 sends it: the
//! JSON text is decoded strictly (`decode`), then walked once. Whatever is
//! wrong refuses the whole tree with the node's path and the reason, so
//! the author fixes it where it comes from; nothing is repaired.
//!
//! The walk refuses a tree that nests deeper or holds more nodes,
//! children, items, sections or images than the caps allow; a key that is
//! blank, too long, holds control characters or is used by an earlier
//! sibling; a text with control characters or longer than a line or a
//! block may be; a value outside its bounds (each primitive's `check`);
//! and what breaks a rule about the nodes around it: a tab group or an
//! actionable inside one of its own kind, a tab group without an
//! actionable, a spin around anything but an icon, a second overlay, a
//! second `div` scrolled from the search field.

use std::collections::HashSet;

use torchsnap_gadget_ui::model::{clean_block_text, clean_text, cut_graphemes};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::primitives::Alt;
use torchsnap_ui_kit::tokens::Animation;
use torchsnap_ui_kit::{Primitive, Report};

use crate::decode::decode;
use crate::report::{Caps, Refusal, RefusalKind};
use crate::validate::{node_path, too_deep, usable_key};

/// The most images one tree shows, the cap of API 0.11's image nodes.
const MAX_IMAGES: usize = 256;

/// Decodes and checks the tree of primitives `tree`, whose root is named
/// `root` in a refusal, such as "view".
pub fn check_primitives(
    tree: &TreeJson,
    root: &str,
    caps: &Caps,
) -> Result<Primitive<String>, Refusal> {
    let node: Primitive<String> = decode(tree, root, caps)?;
    let mut walk = Walk {
        caps,
        nodes: 0,
        images: 0,
        overlay: false,
        scroll_from_field: false,
    };
    walk.node(&node, None, 0, 0, Within::default(), &mut HashSet::new())?;
    Ok(node)
}

fn refuse(kind: RefusalKind, path: &str, reason: impl std::fmt::Display) -> Refusal {
    Refusal {
        kind,
        detail: format!("{path}: {reason}"),
    }
}

/// Whether the walk is inside a tab group or an actionable, which may not
/// hold one of their own kind.
#[derive(Debug, Clone, Copy, Default)]
struct Within {
    tabgroup: bool,
    actionable: bool,
}

struct Walk<'a> {
    caps: &'a Caps,
    nodes: usize,
    images: usize,
    /// Whether the walk met an overlay already.
    overlay: bool,
    /// Whether the walk met a `div` scrolled from the search field.
    scroll_from_field: bool,
}

impl Walk<'_> {
    /// Checks `node` at `position` below `parent`; `siblings` holds the
    /// keys of the siblings before it.
    fn node(
        &mut self,
        node: &Primitive<String>,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        within: Within,
        siblings: &mut HashSet<String>,
    ) -> Result<(), Refusal> {
        self.nodes += 1;
        let at = node_path(parent, None, position);
        if self.nodes > self.caps.nodes {
            return Err(refuse(
                RefusalKind::TooManyNodes,
                &at,
                format!("the tree holds more than {} nodes", self.caps.nodes),
            ));
        }
        let path = match node.key() {
            None => at,
            Some(key) => self.key(key, parent, position, siblings, &at)?,
        };
        if depth > self.caps.depth {
            return Err(too_deep(&path, depth, self.caps));
        }
        self.texts(node, &path)?;
        let mut report = Report::new();
        node.check(&mut report);
        if let Some(problem) = report.into_problems().into_iter().next() {
            return Err(refuse(
                RefusalKind::BadValue,
                &path,
                format!("{}: {}", problem.field, problem.message),
            ));
        }

        let below = depth + 1;
        match node {
            Primitive::Div(div) => {
                if div.scroll_from_field {
                    if self.scroll_from_field {
                        return Err(refuse(
                            RefusalKind::MisplacedKind,
                            &path,
                            "a second div with scroll_from_field: the search field scrolls one",
                        ));
                    }
                    self.scroll_from_field = true;
                }
                list(
                    div.children.len(),
                    self.caps.container_children,
                    &path,
                    "children",
                )?;
                self.children(&div.children, &path, below, within)
            }
            Primitive::VirtualList(virtual_list) => {
                list(virtual_list.rows.len(), self.caps.items, &path, "rows")?;
                list(
                    virtual_list.sections.len(),
                    self.caps.sections,
                    &path,
                    "sections",
                )?;
                self.children(&virtual_list.rows, &path, below, within)?;
                self.only_child(&virtual_list.placeholder, &path, below, within)
            }
            Primitive::VirtualGrid(grid) => {
                list(grid.cells.len(), self.caps.items, &path, "cells")?;
                list(grid.sections.len(), self.caps.sections, &path, "sections")?;
                self.children(&grid.cells, &path, below, within)?;
                self.only_child(&grid.placeholder, &path, below, within)
            }
            Primitive::Actionable(actionable) => {
                if within.actionable {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "an actionable inside an actionable: a click would run both",
                    ));
                }
                let within = Within {
                    actionable: true,
                    ..within
                };
                self.only_child(&actionable.child, &path, below, within)
            }
            Primitive::Tabgroup(group) => {
                if within.tabgroup {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "a tabgroup inside a tabgroup",
                    ));
                }
                if !holds_actionable(&group.child) {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "a tabgroup holds no actionable",
                    ));
                }
                let within = Within {
                    tabgroup: true,
                    ..within
                };
                self.only_child(&group.child, &path, below, within)
            }
            Primitive::Overlay(overlay) => {
                if self.overlay {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "a second overlay: one is open at a time",
                    ));
                }
                self.overlay = true;
                self.only_child(&overlay.child, &path, below, within)
            }
            Primitive::Animate(animate) => {
                if animate.animation == Animation::Spin
                    && !matches!(animate.child, Primitive::Icon(_))
                {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        &path,
                        "a spin turns only an icon",
                    ));
                }
                self.only_child(&animate.child, &path, below, within)
            }
            Primitive::Image(_) => {
                self.images += 1;
                if self.images > MAX_IMAGES {
                    return Err(refuse(
                        RefusalKind::TooManyImages,
                        &path,
                        format!("a tree shows at most {MAX_IMAGES} images"),
                    ));
                }
                Ok(())
            }
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Markdown(_) => Ok(()),
        }
    }

    /// The node's key is fit to identify it: 1 to `key_bytes` bytes, not
    /// blank, without control characters, and not taken by an earlier
    /// sibling. Gives the node's path.
    fn key(
        &self,
        key: &str,
        parent: Option<&str>,
        position: usize,
        siblings: &mut HashSet<String>,
        at: &str,
    ) -> Result<String, Refusal> {
        let usable = (key.len() <= self.caps.raw_key_bytes)
            .then(|| usable_key(key, self.caps))
            .flatten()
            .filter(|cleaned| cleaned == key);
        if usable.is_none() {
            return Err(refuse(
                RefusalKind::MissingKey,
                at,
                format!(
                    "a key is 1 to {} bytes, not blank, without control characters",
                    self.caps.key_bytes
                ),
            ));
        }
        let path = node_path(parent, Some(key), position);
        if !siblings.insert(key.to_owned()) {
            return Err(refuse(
                RefusalKind::DuplicateKey,
                &path,
                format!("the key {key:?} is used by an earlier sibling"),
            ));
        }
        Ok(path)
    }

    fn children(
        &mut self,
        children: &[Primitive<String>],
        parent: &str,
        depth: usize,
        within: Within,
    ) -> Result<(), Refusal> {
        let mut keys = HashSet::new();
        for (position, child) in children.iter().enumerate() {
            self.node(child, Some(parent), position, depth, within, &mut keys)?;
        }
        Ok(())
    }

    fn only_child(
        &mut self,
        child: &Primitive<String>,
        parent: &str,
        depth: usize,
        within: Within,
    ) -> Result<(), Refusal> {
        self.node(child, Some(parent), 0, depth, within, &mut HashSet::new())
    }

    /// The texts of `node` are fit to show: lines and blocks without
    /// control characters (a block keeps line breaks and tabs) and within
    /// their lengths.
    fn texts(&self, node: &Primitive<String>, path: &str) -> Result<(), Refusal> {
        let line = |text: &str, field: &str| self.line(text, path, field);
        match node {
            Primitive::Text(text) => self.block(&text.text, path, "text"),
            Primitive::Markdown(markdown) => self.block(&markdown.source, path, "source"),
            Primitive::Icon(icon) => icon
                .label
                .as_deref()
                .map_or(Ok(()), |label| line(label, "label")),
            Primitive::Image(image) => match &image.alt {
                Alt::Text(text) => line(text, "alt.text"),
                Alt::Decorative => Ok(()),
            },
            Primitive::VirtualList(virtual_list) => {
                line(&virtual_list.label, "label")?;
                virtual_list
                    .sections
                    .iter()
                    .try_for_each(|section| line(&section.title, "sections.title"))
            }
            Primitive::VirtualGrid(grid) => {
                line(&grid.label, "label")?;
                grid.sections
                    .iter()
                    .try_for_each(|section| line(&section.title, "sections.title"))
            }
            Primitive::Actionable(actionable) => line(&actionable.label, "label"),
            Primitive::Overlay(overlay) => line(&overlay.label, "label"),
            Primitive::Div(_)
            | Primitive::Time(_)
            | Primitive::Tabgroup(_)
            | Primitive::Animate(_) => Ok(()),
        }
    }

    fn line(&self, text: &str, path: &str, field: &str) -> Result<(), Refusal> {
        if clean_text(text) != text {
            return Err(refuse(
                RefusalKind::UnfitText,
                path,
                format!("{field} holds control characters"),
            ));
        }
        if cut_graphemes(text, self.caps.line_graphemes).is_some() {
            return Err(refuse(
                RefusalKind::UnfitText,
                path,
                format!(
                    "{field} is longer than a line's {} graphemes",
                    self.caps.line_graphemes
                ),
            ));
        }
        Ok(())
    }

    fn block(&self, text: &str, path: &str, field: &str) -> Result<(), Refusal> {
        if clean_block_text(text) != text {
            return Err(refuse(
                RefusalKind::UnfitText,
                path,
                format!("{field} holds control characters"),
            ));
        }
        if text.chars().count() > self.caps.block_chars {
            return Err(refuse(
                RefusalKind::UnfitText,
                path,
                format!(
                    "{field} is longer than a block's {} characters",
                    self.caps.block_chars
                ),
            ));
        }
        Ok(())
    }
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

/// Whether an actionable stands anywhere below `node`.
fn holds_actionable(node: &Primitive<String>) -> bool {
    match node {
        Primitive::Actionable(_) => true,
        Primitive::Div(div) => div.children.iter().any(holds_actionable),
        Primitive::VirtualList(virtual_list) => virtual_list.rows.iter().any(holds_actionable),
        Primitive::VirtualGrid(grid) => grid.cells.iter().any(holds_actionable),
        Primitive::Tabgroup(group) => holds_actionable(&group.child),
        Primitive::Overlay(overlay) => holds_actionable(&overlay.child),
        Primitive::Animate(animate) => holds_actionable(&animate.child),
        Primitive::Text(_)
        | Primitive::Time(_)
        | Primitive::Icon(_)
        | Primitive::Image(_)
        | Primitive::Markdown(_) => false,
    }
}

#[cfg(test)]
#[path = "primitive_check_tests.rs"]
mod tests;
