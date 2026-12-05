// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The markdown of a view's tree
//
// The launcher draws markdown from a parsed document and never parses
// itself. The target parses each markdown node of a valid tree once,
// right after validation and outside the lane's lock, and keeps the
// documents of the session's newest tree so an unchanged node is not
// parsed again. Each link that passes the host's link rule becomes an
// entry the launcher can open by `<node path>#link<n>`; a link that does
// not keeps its text and loses its target.
// =========================================================

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use torchsnap_gadget_ui::link::{self, ValidLink};
use torchsnap_gadget_ui_host::model::{Caps, ValidKind, ValidNode, ValidPane, ValidView};
use torchsnap_markdown::{Block, Document, Inline};

use torchsnap_host_api::commands::types::EntryIcon;
use torchsnap_host_api::views::SessionId;

/// The documents of a tree by node path, and its links by their path.
#[derive(Debug, Default)]
pub(crate) struct ParsedMarkdown {
    pub(crate) documents: HashMap<String, Arc<Document>>,
    pub(crate) links: Vec<(String, ValidLink)>,
}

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
    #[cfg(test)]
    parses: std::sync::atomic::AtomicUsize,
}

impl MarkdownIntake {
    /// The documents and links of `view`, the newest valid tree of
    /// `session`, every link kept.
    #[cfg(test)]
    pub(crate) fn take(
        &self,
        session: SessionId,
        view: &ValidView<EntryIcon>,
        warnings: &mut Vec<String>,
    ) -> ParsedMarkdown {
        self.take_permitted(session, view, &|_| true, warnings)
    }

    /// The documents and links of `view`, the newest valid tree of
    /// `session`. A link `permits` refuses, as the gadget may not open its
    /// scheme, keeps its text without a target and is not in the table.
    pub(crate) fn take_permitted(
        &self,
        session: SessionId,
        view: &ValidView<EntryIcon>,
        permits: &dyn Fn(&str) -> bool,
        warnings: &mut Vec<String>,
    ) -> ParsedMarkdown {
        let mut nodes = Vec::new();
        markdown_nodes(view, &mut nodes);

        let mut all = self.parsed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut earlier = all.remove(&session).unwrap_or_default();
        let mut newest = HashMap::new();
        let mut parsed = ParsedMarkdown::default();
        let cap = Caps::HOST.markdown_links();
        let mut cut = false;
        for (path, source) in nodes {
            let hash = *blake3::hash(source.as_bytes()).as_bytes();
            let node = match earlier.remove(path) {
                Some(kept) if kept.hash == hash => kept,
                _ => self.parse(source, hash),
            };
            // A link stays when the gadget may open it and the tree's cap
            // has room; the launcher numbers the links a document keeps.
            let mut room = cap.saturating_sub(parsed.links.len());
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
            parsed.links.extend(
                node.links
                    .iter()
                    .zip(&keep)
                    .filter(|(_, kept)| **kept)
                    .enumerate()
                    .map(|(n, (link, _))| (format!("{path}#link{n}"), link.clone())),
            );
            parsed.documents.insert(path.to_owned(), document);
            newest.insert(path.to_owned(), node);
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
        #[cfg(test)]
        self.parses
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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

/// The parsed markdown of a search's inline view, by node path. A search
/// has no session to open a link through, so every link keeps its text
/// and loses its target.
pub(crate) fn inline_documents(content: &ValidNode<EntryIcon>) -> HashMap<String, Arc<Document>> {
    let mut nodes = Vec::new();
    collect(content, &mut nodes);
    nodes
        .into_iter()
        .map(|(path, source)| {
            let mut document = torchsnap_markdown::parse(source);
            for_each_inline(&mut document.blocks, &mut |inline| inline.link = None);
            (path.to_owned(), Arc::new(document))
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

/// The markdown nodes of a view in tree order, by path.
fn markdown_nodes<'v>(view: &'v ValidView<EntryIcon>, nodes: &mut Vec<(&'v str, &'v str)>) {
    let roots = view
        .header()
        .iter()
        .chain(view.inline().map(|inline| inline.content()))
        .chain(view.between())
        .chain(view.footer());
    for node in roots {
        collect(node, nodes);
    }
    if let Some(split) = view.split() {
        match split.second() {
            ValidPane::Detail(detail) => {
                if let Some(content) = detail.content() {
                    collect(content, nodes);
                }
            }
            ValidPane::Content(node) => collect(node, nodes),
            // A pane of a newer model crate holds nothing this host parses.
            _ => {}
        }
    }
}

fn collect<'v>(node: &'v ValidNode<EntryIcon>, nodes: &mut Vec<(&'v str, &'v str)>) {
    match node.kind() {
        ValidKind::Markdown { source, .. } => nodes.push((node.path(), source)),
        ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
            for child in children {
                collect(child, nodes);
            }
        }
        ValidKind::Scroll { child, .. } => collect(child, nodes),
        _ => {}
    }
}

#[cfg(test)]
#[path = "view_markdown_tests.rs"]
mod tests;
