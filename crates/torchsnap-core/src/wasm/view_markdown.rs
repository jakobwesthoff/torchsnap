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
use torchsnap_gadget_ui::model::{Caps, ValidKind, ValidNode, ValidPane, ValidView};
use torchsnap_markdown::{Block, Document, Inline};

use crate::commands::types::EntryIcon;
use crate::views::SessionId;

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
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use torchsnap_gadget_ui::model;

    use torchsnap_gadget_ui::ui;

    const ONE: SessionId = SessionId(1);

    fn view(node: ui::Node<String>) -> ValidView<EntryIcon> {
        node.validate_view_with(|message| Ok(message.clone()))
            .expect("a valid view")
            .value
            .map_icons(&mut |_| None)
    }

    fn markdown_view(sources: &[&str]) -> ValidView<EntryIcon> {
        let mut stack = ui::vstack::<String>();
        for (n, source) in sources.iter().enumerate() {
            stack = stack.child(ui::markdown(*source).key(format!("md{n}")));
        }
        view(stack.into())
    }

    fn links_of(parsed: &ParsedMarkdown) -> Vec<(String, String)> {
        parsed
            .links
            .iter()
            .map(|(path, link)| (path.clone(), link.url().to_owned()))
            .collect()
    }

    // ---- a search's inline view ------------------------------

    /// Every run of `document`'s paragraphs, as text and link target.
    fn runs(document: &Document) -> Vec<(String, Option<String>)> {
        document
            .blocks
            .iter()
            .flat_map(|block| match block {
                Block::Paragraph(inlines) => inlines.clone(),
                _ => Vec::new(),
            })
            .map(|inline| (inline.text, inline.link))
            .collect()
    }

    #[test]
    fn an_inline_keeps_the_text_of_each_link_without_its_target() {
        let content = model::Content::from(
            ui::vstack::<torchsnap_gadget_ui::Never>()
                .child(ui::markdown("See [docs](https://example.com/docs) now").key("note"))
                .child(
                    ui::hstack()
                        .child(ui::markdown("[deeper](https://example.com/deep)").key("deep")),
                ),
        )
        .validate()
        .expect("valid inline content")
        .value
        .map_icons(&mut |_| None);

        let documents = inline_documents(&content);

        let mut paths: Vec<&str> = documents.keys().map(String::as_str).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["/#1/deep", "/note"]);
        assert_eq!(
            runs(&documents["/note"]),
            [
                ("See ".to_owned(), None),
                ("docs".to_owned(), None),
                (" now".to_owned(), None),
            ]
        );
        assert_eq!(runs(&documents["/#1/deep"]), [("deeper".to_owned(), None)]);
    }

    #[test]
    fn each_link_is_numbered_in_its_document() {
        let intake = MarkdownIntake::default();
        let mut warnings = Vec::new();
        let parsed = intake.take(
            ONE,
            &markdown_view(&[
                "See [a](https://a.example) and [b](https://b.example).",
                "[c](https://c.example)",
            ]),
            &mut warnings,
        );
        assert_eq!(
            links_of(&parsed),
            [
                ("/md0#link0".to_owned(), "https://a.example".to_owned()),
                ("/md0#link1".to_owned(), "https://b.example".to_owned()),
                ("/md1#link0".to_owned(), "https://c.example".to_owned()),
            ]
        );
        assert_eq!(parsed.documents.len(), 2);
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_link_the_rule_refuses_keeps_its_text_without_a_target() {
        let intake = MarkdownIntake::default();
        let mut warnings = Vec::new();
        let parsed = intake.take(
            ONE,
            &markdown_view(&["[apple](https://apple.com@evil.example/) [ok](https://ok.example)"]),
            &mut warnings,
        );
        assert_eq!(
            links_of(&parsed),
            [("/md0#link0".to_owned(), "https://ok.example".to_owned())]
        );
        let document = &parsed.documents["/md0"];
        let Block::Paragraph(inlines) = &document.blocks[0] else {
            panic!("a paragraph");
        };
        let apple = inlines
            .iter()
            .find(|inline| inline.text.contains("apple"))
            .expect("the text stays");
        assert_eq!(apple.link, None);
    }

    #[test]
    fn links_past_200_keep_their_text_without_a_target() {
        let intake = MarkdownIntake::default();
        let source: String = (0..300)
            .map(|n| format!("[l{n}](https://l{n}.example) "))
            .collect();
        let mut warnings = Vec::new();
        let parsed = intake.take(ONE, &markdown_view(&[&source]), &mut warnings);
        let cap = Caps::HOST.markdown_links();
        assert_eq!(parsed.links.len(), cap);
        let document = &parsed.documents["/md0"];
        let Block::Paragraph(inlines) = &document.blocks[0] else {
            panic!("a paragraph");
        };
        let targets = inlines
            .iter()
            .filter(|inline| inline.link.is_some())
            .count();
        assert_eq!(targets, cap);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn an_unchanged_node_is_not_parsed_again() {
        let intake = MarkdownIntake::default();
        let mut warnings = Vec::new();
        for _ in 0..5 {
            intake.take(ONE, &markdown_view(&["# Same"]), &mut warnings);
        }
        assert_eq!(intake.parses.load(Ordering::SeqCst), 1);
        intake.take(ONE, &markdown_view(&["# Other"]), &mut warnings);
        assert_eq!(intake.parses.load(Ordering::SeqCst), 2);
        intake.forget(ONE);
        intake.take(ONE, &markdown_view(&["# Other"]), &mut warnings);
        assert_eq!(
            intake.parses.load(Ordering::SeqCst),
            3,
            "a closed session forgets"
        );
    }

    #[test]
    fn markdown_in_a_detail_and_a_scroll_is_parsed() {
        let list = ui::list::<String>("L").item(ui::item("a", "A"));
        let detail = ui::detail("a", ui::scroll("s", ui::markdown("[d](https://d.example)")));
        let parsed = MarkdownIntake::default().take(
            ONE,
            &view(ui::with_detail(list, Some(detail)).into()),
            &mut Vec::new(),
        );
        assert_eq!(parsed.links.len(), 1);
        assert!(parsed.links[0].0.ends_with("#link0"));
    }

    #[test]
    fn a_link_the_gadget_may_not_open_keeps_its_text_without_a_target() {
        let parsed = MarkdownIntake::default().take_permitted(
            ONE,
            &markdown_view(&["[a](http://a.example) and [b](https://b.example)"]),
            &|url: &str| url.starts_with("https:"),
            &mut Vec::new(),
        );

        let keys: Vec<(&str, &str)> = parsed
            .links
            .iter()
            .map(|(key, link)| (key.as_str(), link.url()))
            .collect();
        assert_eq!(keys.len(), 1, "{keys:?}");
        assert!(keys[0].0.ends_with("#link0"), "{keys:?}");
        assert_eq!(keys[0].1, "https://b.example");
        let mut targets = Vec::new();
        let mut document = (**parsed.documents.values().next().expect("a document")).clone();
        for_each_inline(&mut document.blocks, &mut |inline| {
            if let Some(url) = &inline.link {
                targets.push(url.clone());
            }
        });
        assert_eq!(
            targets,
            ["https://b.example"],
            "the http link lost its target"
        );
    }

    #[test]
    fn markdown_in_a_group_is_parsed() {
        let group = ui::group::<String>("Notes").child(ui::markdown("[g](https://g.example)"));
        let parsed = MarkdownIntake::default().take(
            ONE,
            &view(ui::vstack().child(group).into()),
            &mut Vec::new(),
        );
        assert_eq!(parsed.links.len(), 1);
    }

    #[test]
    fn markdown_in_the_content_pane_of_a_split_is_parsed() {
        let list = ui::list::<String>("L").item(ui::item("a", "A"));
        let split = ui::split(
            ui::Share::TwoFifths,
            list,
            ui::markdown("[pane](https://pane.example)"),
        );
        let parsed = MarkdownIntake::default().take(ONE, &view(split.into()), &mut Vec::new());
        assert_eq!(
            parsed
                .links
                .iter()
                .map(|(_, link)| link.url())
                .collect::<Vec<_>>(),
            ["https://pane.example"]
        );
        assert_eq!(parsed.documents.len(), 1);
    }

    #[test]
    fn links_in_list_items_are_checked_and_code_blocks_are_skipped() {
        let source = "- [a](http://a.example)\n- [b](https://b.example)\n\n```\nfn main() {}\n```\n\n[c](http://c.example)";
        let parsed = MarkdownIntake::default().take_permitted(
            ONE,
            &markdown_view(&[source]),
            &|url: &str| url.starts_with("https:"),
            &mut Vec::new(),
        );

        assert_eq!(
            parsed
                .links
                .iter()
                .map(|(_, link)| link.url())
                .collect::<Vec<_>>(),
            ["https://b.example"],
            "only the permitted link of the list keeps a target"
        );
        let mut document = (**parsed.documents.values().next().expect("a document")).clone();
        let mut targets = Vec::new();
        for_each_inline(&mut document.blocks, &mut |inline| {
            targets.push((inline.text.clone(), inline.link.clone()));
        });
        assert_eq!(
            targets,
            [
                ("a".to_owned(), None),
                ("b".to_owned(), Some("https://b.example".to_owned())),
                ("c".to_owned(), None),
            ],
            "the list items and the paragraph are visited, the code block has no inlines"
        );
    }
}
