// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const ONE: SessionId = SessionId(1);

/// Markdown nodes `/md0`, `/md1`, … with `sources`, in tree order.
fn markdown_nodes<'s>(sources: &[&'s str]) -> Vec<(String, &'s str)> {
    sources
        .iter()
        .enumerate()
        .map(|(n, source)| (format!("/md{n}"), *source))
        .collect()
}

/// Every kept link as its node's path, its number and its target, in path
/// order.
fn links_of(parsed: &ParsedMarkdown) -> Vec<(String, usize, String)> {
    let mut links: Vec<(String, usize, String)> = parsed
        .links
        .iter()
        .flat_map(|(path, links)| {
            links
                .iter()
                .enumerate()
                .map(|(n, link)| (path.clone(), n, link.url().to_owned()))
        })
        .collect();
    links.sort();
    links
}

fn urls_of(parsed: &ParsedMarkdown) -> Vec<String> {
    links_of(parsed)
        .into_iter()
        .map(|(_, _, url)| url)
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
    let documents = inline_documents(&[
        (
            "/note".to_owned(),
            "See [docs](https://example.com/docs) now",
        ),
        ("/#1/deep".to_owned(), "[deeper](https://example.com/deep)"),
    ]);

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
        &markdown_nodes(&[
            "See [a](https://a.example) and [b](https://b.example).",
            "[c](https://c.example)",
        ]),
        &mut warnings,
    );
    assert_eq!(
        links_of(&parsed),
        [
            ("/md0".to_owned(), 0, "https://a.example".to_owned()),
            ("/md0".to_owned(), 1, "https://b.example".to_owned()),
            ("/md1".to_owned(), 0, "https://c.example".to_owned()),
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
        &markdown_nodes(&["[apple](https://apple.com@evil.example/) [ok](https://ok.example)"]),
        &mut warnings,
    );
    assert_eq!(
        links_of(&parsed),
        [("/md0".to_owned(), 0, "https://ok.example".to_owned())],
        "the kept link is the document's first"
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
    let parsed = intake.take(ONE, &markdown_nodes(&[&source]), &mut warnings);
    let cap = Caps::HOST.markdown_links();
    assert_eq!(links_of(&parsed).len(), cap);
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

/// The document of node `/md0` after one `take` of `source`.
fn document_of(intake: &MarkdownIntake, source: &str, warnings: &mut Vec<String>) -> Arc<Document> {
    let mut parsed = intake.take(ONE, &markdown_nodes(&[source]), warnings);
    parsed
        .documents
        .remove("/md0")
        .expect("the view holds one markdown node")
}

/// A node that parsed before comes back as the very document it was, so
/// the same `Arc` shows that nothing parsed again.
#[test]
fn an_unchanged_node_is_not_parsed_again() {
    let intake = MarkdownIntake::default();
    let mut warnings = Vec::new();
    let first = document_of(&intake, "# Same", &mut warnings);

    for _ in 0..4 {
        let again = document_of(&intake, "# Same", &mut warnings);
        assert!(Arc::ptr_eq(&first, &again), "the same text parsed again");
    }

    let other = document_of(&intake, "# Other", &mut warnings);
    assert!(!Arc::ptr_eq(&first, &other), "a changed text is parsed");
    intake.forget(ONE);
    let forgotten = document_of(&intake, "# Other", &mut warnings);
    assert!(!Arc::ptr_eq(&other, &forgotten), "a closed session forgets");
}

#[test]
fn a_link_the_gadget_may_not_open_keeps_its_text_without_a_target() {
    let parsed = MarkdownIntake::default().take_permitted(
        ONE,
        &markdown_nodes(&["[a](http://a.example) and [b](https://b.example)"]),
        &|url: &str| url.starts_with("https:"),
        &mut Vec::new(),
    );

    assert_eq!(
        links_of(&parsed),
        [("/md0".to_owned(), 0, "https://b.example".to_owned())]
    );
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
fn links_in_list_items_are_checked_and_code_blocks_are_skipped() {
    let source = "- [a](http://a.example)\n- [b](https://b.example)\n\n```\nfn main() {}\n```\n\n[c](http://c.example)";
    let parsed = MarkdownIntake::default().take_permitted(
        ONE,
        &markdown_nodes(&[source]),
        &|url: &str| url.starts_with("https:"),
        &mut Vec::new(),
    );

    assert_eq!(
        urls_of(&parsed),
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
