// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks a tree of layout primitives, as gadget API 0.12 sends it. The
//! text is decoded strictly (`decode`), then walked once:
//!
//! - what the caps bound refuses the tree: its depth, its count of nodes,
//!   an actionable, list, grid or tab group without a usable key;
//! - what is data is repaired: keys and texts are cleaned and cut, the
//!   children of a container beyond the cap are cut, and each primitive's
//!   own `check` puts its values back inside their bounds;
//! - the rules that need the tree around a node: a tab group inside a tab
//!   group is refused, a tab group without an actionable draws as its
//!   child, a spin that turns no icon draws its child still, a view has
//!   one overlay and one `div` scrolled from the search field, a key used
//!   by an earlier sibling drops its node, and an image past the 256th
//!   keeps an empty box.
//!
//! The cap on markdown links is the renderer's: it draws the links past
//! `Caps::markdown_links` as text.

use std::collections::HashSet;

use torchsnap_gadget_ui::model::{clean_block_text, clean_text, cut_graphemes};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::primitives::Section;
use torchsnap_ui_kit::tokens::Animation;
use torchsnap_ui_kit::{Node, Report};

use crate::decode::decode;
use crate::report::{Caps, Checked, DiagnosticKind, Diagnostics, Refusal, RefusalKind};
use crate::validate::{cut_block, node_path, too_deep, usable_key};

/// Decodes and checks the tree of primitives `tree`, whose root is named
/// `root` in a refusal, such as "view".
pub fn check_primitives(
    tree: &TreeJson,
    root: &str,
    caps: &Caps,
) -> Result<Checked<Node<String>>, Refusal> {
    let node: Node<String> = decode(tree, root, caps)?;
    let mut walk = Walk {
        caps,
        diagnostics: Diagnostics::default(),
        nodes: 0,
        overlay: false,
        scroll_from_field: false,
        images: 0,
    };
    let checked = walk
        .node(node, None, 0, 0, false, &mut HashSet::new())?
        .unwrap_or_else(empty_div);
    Ok(walk.diagnostics.finish(checked))
}

/// What stands where a node was dropped and something must stand.
fn empty_div() -> Node<String> {
    Node::Div(torchsnap_ui_kit::primitives::DivProps::default())
}

/// What stands where an image past [`MAX_IMAGES`] was: a box that fills
/// its place as the image would.
fn empty_box() -> Node<String> {
    use torchsnap_ui_kit::primitives::{DivProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};
    Node::Div(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(1.0),
                height: Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        ..DivProps::default()
    })
}

fn refuse(kind: RefusalKind, detail: String) -> Refusal {
    Refusal { kind, detail }
}

struct Walk<'a> {
    caps: &'a Caps,
    diagnostics: Diagnostics,
    nodes: usize,
    /// Whether the walk kept an overlay already.
    overlay: bool,
    /// Whether the walk kept a `div` scrolled from the search field.
    scroll_from_field: bool,
    /// How many images the walk met.
    images: usize,
}

/// The most images one tree shows; each one past it keeps its place as an
/// empty box. The same cap as API 0.11's image nodes.
const MAX_IMAGES: usize = 256;

impl Walk<'_> {
    /// Checks `node` at `position` below `parent` and gives back what
    /// stands in its place: the node repaired, its child for a wrapper that
    /// is ignored, or nothing for a node that is dropped.
    fn node(
        &mut self,
        mut node: Node<String>,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        in_tabgroup: bool,
        siblings: &mut HashSet<String>,
    ) -> Result<Option<Node<String>>, Refusal> {
        self.nodes += 1;
        if self.nodes > self.caps.nodes {
            return Err(refuse(
                RefusalKind::TooManyNodes,
                format!("the tree holds more than {} nodes", self.caps.nodes),
            ));
        }
        let key = self.key(&mut node, parent, position)?;
        let path = node_path(parent, key.as_deref(), position);
        if let Some(key) = &key
            && !siblings.insert(key.clone())
        {
            self.diagnostics.push(
                DiagnosticKind::DuplicateKey,
                &path,
                format!("the key {key:?} is used by an earlier sibling, the node is dropped"),
            );
            return Ok(None);
        }
        if depth > self.caps.depth {
            return Err(too_deep(&path, depth, self.caps));
        }
        self.texts(&mut node, &path);

        let mut report = Report::new();
        node.check(&mut report);
        for problem in report.into_problems() {
            self.diagnostics.push(
                DiagnosticKind::BadPropertyValue,
                &path,
                format!("{}: {}", problem.field, problem.message),
            );
        }

        let below = depth + 1;
        let node = match node {
            Node::Div(mut div) => {
                if div.scroll_from_field {
                    if self.scroll_from_field {
                        self.diagnostics.push(
                            DiagnosticKind::MisplacedKind,
                            &path,
                            "a second div scrolled from the search field; ignored",
                        );
                        div.scroll_from_field = false;
                    }
                    self.scroll_from_field = true;
                }
                if div.children.len() > self.caps.container_children {
                    self.diagnostics.push(
                        DiagnosticKind::ChildrenCut,
                        &path,
                        format!("children cut at {}", self.caps.container_children),
                    );
                    div.children.truncate(self.caps.container_children);
                }
                div.children = self.children(div.children, &path, below, in_tabgroup)?;
                Node::Div(div)
            }
            Node::VirtualList(mut list) => {
                self.cut_items(&mut list.rows, &mut list.sections, &path);
                list.rows = self.children(list.rows, &path, below, in_tabgroup)?;
                list.placeholder = self.required(list.placeholder, &path, below, in_tabgroup)?;
                Node::VirtualList(list)
            }
            Node::VirtualGrid(mut grid) => {
                self.cut_items(&mut grid.cells, &mut grid.sections, &path);
                grid.cells = self.children(grid.cells, &path, below, in_tabgroup)?;
                grid.placeholder = self.required(grid.placeholder, &path, below, in_tabgroup)?;
                Node::VirtualGrid(grid)
            }
            Node::Actionable(mut actionable) => {
                actionable.child = self.required(actionable.child, &path, below, in_tabgroup)?;
                Node::Actionable(actionable)
            }
            Node::Tabgroup(group) => {
                if in_tabgroup {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        format!("{path}: a tabgroup inside a tabgroup"),
                    ));
                }
                let mut group = *group;
                group.child = self.required(group.child, &path, below, true)?;
                if !holds_actionable(&group.child) {
                    self.diagnostics.push(
                        DiagnosticKind::EmptyGroup,
                        &path,
                        "a tabgroup holds no actionable; it draws as its child",
                    );
                    return Ok(Some(group.child));
                }
                Node::Tabgroup(Box::new(group))
            }
            Node::Overlay(mut overlay) => {
                if self.overlay {
                    self.diagnostics.push(
                        DiagnosticKind::MisplacedKind,
                        &path,
                        "a second overlay; dropped, one is open at a time",
                    );
                    return Ok(None);
                }
                self.overlay = true;
                overlay.child = self.required(overlay.child, &path, below, in_tabgroup)?;
                Node::Overlay(overlay)
            }
            Node::Animate(mut animate) => {
                animate.child = self.required(animate.child, &path, below, in_tabgroup)?;
                if animate.animation == Animation::Spin && !matches!(animate.child, Node::Icon(_)) {
                    self.diagnostics.push(
                        DiagnosticKind::MisplacedKind,
                        &path,
                        "a spin turns only an icon; its child draws still",
                    );
                    return Ok(Some(animate.child));
                }
                Node::Animate(animate)
            }
            Node::Image(_) => {
                self.images += 1;
                if self.images > MAX_IMAGES {
                    if self.images == MAX_IMAGES + 1 {
                        self.diagnostics.push(
                            DiagnosticKind::BadPropertyValue,
                            &path,
                            format!("a tree shows {MAX_IMAGES} images, the rest keep an empty box"),
                        );
                    }
                    return Ok(Some(empty_box()));
                }
                node
            }
            leaf => leaf,
        };
        Ok(Some(node))
    }

    fn children(
        &mut self,
        children: Vec<Node<String>>,
        parent: &str,
        depth: usize,
        in_tabgroup: bool,
    ) -> Result<Vec<Node<String>>, Refusal> {
        let mut kept = Vec::with_capacity(children.len());
        let mut keys = HashSet::new();
        for (position, child) in children.into_iter().enumerate() {
            if let Some(child) =
                self.node(child, Some(parent), position, depth, in_tabgroup, &mut keys)?
            {
                kept.push(child);
            }
        }
        Ok(kept)
    }

    /// The one child a primitive cannot do without. A dropped one, a
    /// second overlay, leaves an empty `div` in its place.
    fn required(
        &mut self,
        child: Node<String>,
        parent: &str,
        depth: usize,
        in_tabgroup: bool,
    ) -> Result<Node<String>, Refusal> {
        Ok(self
            .node(
                child,
                Some(parent),
                0,
                depth,
                in_tabgroup,
                &mut HashSet::new(),
            )?
            .unwrap_or_else(empty_div))
    }

    /// The window and the sections of a collection, cut at the caps.
    fn cut_items(
        &mut self,
        items: &mut Vec<Node<String>>,
        sections: &mut Vec<Section>,
        path: &str,
    ) {
        if items.len() > self.caps.items {
            self.diagnostics.push(
                DiagnosticKind::ChildrenCut,
                path,
                format!("items cut at {}", self.caps.items),
            );
            items.truncate(self.caps.items);
        }
        if sections.len() > self.caps.sections {
            self.diagnostics.push(
                DiagnosticKind::SectionsMerged,
                path,
                format!("sections cut at {}", self.caps.sections),
            );
            sections.truncate(self.caps.sections);
        }
    }

    /// The node's key, cleaned. A primitive that keeps state by its key
    /// cannot do without one, so an unusable key refuses the tree; any
    /// other key that is unusable is dropped.
    fn key(
        &mut self,
        node: &mut Node<String>,
        parent: Option<&str>,
        position: usize,
    ) -> Result<Option<String>, Refusal> {
        let (key, required): (&mut String, bool) = match node {
            Node::Div(div) => match &mut div.key {
                Some(key) => (key, false),
                None => return Ok(None),
            },
            Node::VirtualList(list) => (&mut list.key, true),
            Node::VirtualGrid(grid) => (&mut grid.key, true),
            Node::Actionable(actionable) => (&mut actionable.key, true),
            Node::Tabgroup(group) => (&mut group.key, true),
            _ => return Ok(None),
        };
        let raw_too_long = key.len() > self.caps.raw_key_bytes;
        match (!raw_too_long)
            .then(|| usable_key(key, self.caps))
            .flatten()
        {
            Some(cleaned) => {
                *key = cleaned.clone();
                Ok(Some(cleaned))
            }
            None if required => Err(refuse(
                RefusalKind::MissingKey,
                format!(
                    "{}: no usable key: 1 to {} bytes, not blank",
                    node_path(parent, None, position),
                    self.caps.key_bytes
                ),
            )),
            None => {
                let at = node_path(parent, None, position);
                self.diagnostics.push(
                    DiagnosticKind::KeyRejected,
                    &at,
                    format!(
                        "the key is not 1 to {} bytes or is blank; dropped",
                        self.caps.key_bytes
                    ),
                );
                if let Node::Div(div) = node {
                    div.key = None;
                }
                Ok(None)
            }
        }
    }

    /// Cleans the texts of `node`: a line where one line is meant, block
    /// text where a text may break.
    fn texts(&mut self, node: &mut Node<String>, path: &str) {
        match node {
            Node::Text(text) => text.text = self.block(&text.text, path),
            Node::Markdown(markdown) => markdown.source = self.block(&markdown.source, path),
            Node::Icon(icon) => {
                if let Some(label) = &mut icon.label {
                    *label = self.line(label, path);
                }
            }
            Node::Image(image) => {
                if let torchsnap_ui_kit::primitives::Alt::Text(text) = &mut image.alt {
                    *text = self.line(text, path);
                }
            }
            Node::VirtualList(list) => {
                list.label = self.line(&list.label, path);
                for section in &mut list.sections {
                    section.title = self.line(&section.title, path);
                }
            }
            Node::VirtualGrid(grid) => {
                grid.label = self.line(&grid.label, path);
                for section in &mut grid.sections {
                    section.title = self.line(&section.title, path);
                }
            }
            Node::Actionable(actionable) => actionable.label = self.line(&actionable.label, path),
            Node::Overlay(overlay) => overlay.label = self.line(&overlay.label, path),
            Node::Div(_) | Node::Time(_) | Node::Tabgroup(_) | Node::Animate(_) => {}
        }
    }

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

    fn block(&mut self, raw: &str, path: &str) -> String {
        let cleaned = clean_block_text(raw);
        match cut_block(&cleaned, self.caps.block_chars) {
            Some(cut) => {
                self.diagnostics.push(
                    DiagnosticKind::TextCut,
                    path,
                    format!("block text is cut at {} characters", self.caps.block_chars),
                );
                cut
            }
            None => cleaned,
        }
    }
}

/// Whether an actionable stands anywhere below `node`.
fn holds_actionable(node: &Node<String>) -> bool {
    match node {
        Node::Actionable(_) => true,
        Node::Div(div) => div.children.iter().any(holds_actionable),
        Node::VirtualList(list) => list.rows.iter().any(holds_actionable),
        Node::VirtualGrid(grid) => grid.cells.iter().any(holds_actionable),
        Node::Tabgroup(group) => holds_actionable(&group.child),
        Node::Overlay(overlay) => holds_actionable(&overlay.child),
        Node::Animate(animate) => holds_actionable(&animate.child),
        Node::Text(_) | Node::Time(_) | Node::Icon(_) | Node::Image(_) | Node::Markdown(_) => false,
    }
}

#[cfg(test)]
#[path = "primitive_check_tests.rs"]
mod tests;
