// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The markdown of a view's tree
//
// The launcher draws markdown from a parsed document and never parses
// itself. The target parses each markdown node of a checked tree once,
// right after the check and outside the lane's lock, and keeps the
// documents of the session's newest tree so an unchanged node is not
// parsed again. Each link that passes the host's link rule is numbered in
// reading order under its node's path, and the launcher opens it by that
// path and number; a link that does not keeps its text and loses its
// target.
// =========================================================

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use torchsnap_gadget_ui::link::{self, ValidLink};
use torchsnap_gadget_ui_host::model::Caps;
use torchsnap_markdown::{Block, Document, Inline};

use torchsnap_gadget_services::host_api::views::{ParsedMarkdown, SessionId};

/// A parsed node: its source's hash, the document with the targets the
/// link rule refused removed, and its links in document order.
struct Parsed {
    hash: [u8; 32],
    document: Arc<Document>,
    links: Vec<ValidLink>,
}

/// Parses the markdown of a gadget's view calls.
#[derive(Default)]
pub(crate) struct MarkdownIntake {
    /// Per session: the parsed nodes of its newest tree, by path.
    parsed: Mutex<HashMap<SessionId, HashMap<String, Parsed>>>,
}

impl MarkdownIntake {
    /// The documents and links of `nodes`, the markdown of the newest
    /// checked tree of `session` as path and source in tree order, every
    /// link kept.
    #[cfg(test)]
    pub(crate) fn take(
        &self,
        session: SessionId,
        nodes: &[(String, &str)],
        warnings: &mut Vec<String>,
    ) -> ParsedMarkdown {
        self.take_permitted(session, nodes, &|_| true, warnings)
    }

    /// The documents and links of `nodes`, the markdown of the newest
    /// checked tree of `session` as path and source in tree order. A link
    /// `permits` refuses, as the gadget may not open its scheme, keeps its
    /// text without a target and is not in the table.
    pub(crate) fn take_permitted(
        &self,
        session: SessionId,
        nodes: &[(String, &str)],
        permits: &dyn Fn(&str) -> bool,
        warnings: &mut Vec<String>,
    ) -> ParsedMarkdown {
        let mut all = self.parsed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut earlier = all.remove(&session).unwrap_or_default();
        let mut newest = HashMap::new();
        let mut parsed = ParsedMarkdown::default();
        let cap = Caps::HOST.markdown_links();
        let mut cut = false;
        let mut kept_links = 0;
        for (path, source) in nodes {
            let hash = *blake3::hash(source.as_bytes()).as_bytes();
            let node = match earlier.remove(path.as_str()) {
                Some(kept) if kept.hash == hash => kept,
                _ => self.parse(source, hash),
            };
            // A link stays when the gadget may open it and the tree's cap
            // has room; the launcher numbers the links a document keeps.
            let mut room = cap.saturating_sub(kept_links);
            let keep: Vec<bool> = node
                .links
                .iter()
                .map(|link| {
                    if !permits(link.url()) {
                        return false;
                    }
                    if room == 0 {
                        cut = true;
                        return false;
                    }
                    room -= 1;
                    true
                })
                .collect();
            let document = if keep.iter().all(|kept| *kept) {
                Arc::clone(&node.document)
            } else {
                Arc::new(keep_links(&node.document, &keep))
            };
            let links: Vec<ValidLink> = node
                .links
                .iter()
                .zip(&keep)
                .filter(|(_, kept)| **kept)
                .map(|(link, _)| link.clone())
                .collect();
            kept_links += links.len();
            if !links.is_empty() {
                parsed.links.insert(path.clone(), links);
            }
            parsed.documents.insert(path.clone(), document);
            newest.insert(path.clone(), node);
        }
        if cut {
            warnings.push(format!(
                "A view's tree has more than {cap} links; the later ones keep their text without a target"
            ));
        }
        all.insert(session, newest);
        parsed
    }

    /// The session ended: its documents go.
    pub(crate) fn forget(&self, session: SessionId) {
        self.parsed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&session);
    }

    fn parse(&self, source: &str, hash: [u8; 32]) -> Parsed {
        let mut document = torchsnap_markdown::parse(source);
        let mut links = Vec::new();
        for_each_inline(&mut document.blocks, &mut |inline| {
            let Some(url) = inline.link.take() else {
                return;
            };
            // The parser's own rule is the same; the host's rule also
            // gives the host a link shows before it opens.
            if let Ok(valid) = link::parse(&url) {
                inline.link = Some(url);
                links.push(valid);
            }
        });
        Parsed {
            hash,
            document: Arc::new(document),
            links,
        }
    }
}

/// The parsed markdown of a search's inline view, by node path, from its
/// markdown as path and source. A search has no session to open a link
/// through, so every link keeps its text and loses its target.
pub(crate) fn inline_documents(nodes: &[(String, &str)]) -> HashMap<String, Arc<Document>> {
    nodes
        .iter()
        .map(|(path, source)| {
            let mut document = torchsnap_markdown::parse(source);
            for_each_inline(&mut document.blocks, &mut |inline| inline.link = None);
            (path.clone(), Arc::new(document))
        })
        .collect()
}

/// `document` with only the links `keep` marks, in document order.
fn keep_links(document: &Document, keep: &[bool]) -> Document {
    let mut kept = document.clone();
    let mut seen = 0;
    for_each_inline(&mut kept.blocks, &mut |inline| {
        if inline.link.is_some() {
            if !keep.get(seen).copied().unwrap_or(false) {
                inline.link = None;
            }
            seen += 1;
        }
    });
    kept
}

/// Visit every inline of `blocks` in document order.
fn for_each_inline(blocks: &mut [Block], visit: &mut impl FnMut(&mut Inline)) {
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => {
                inlines.iter_mut().for_each(&mut *visit);
            }
            Block::List { items, .. } => {
                for item in items {
                    for_each_inline(item, visit);
                }
            }
            Block::CodeBlock(_) => {}
        }
    }
}

#[cfg(test)]
#[path = "view_markdown_tests.rs"]
mod tests;
