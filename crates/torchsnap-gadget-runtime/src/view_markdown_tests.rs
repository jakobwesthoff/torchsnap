// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::Icons;

use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui_host::ValidateContent as _;
use torchsnap_gadget_ui_host::ValidateView as _;

const ONE: SessionId = SessionId(1);

fn view(node: ui::Node<String>) -> ValidView<EntryIcon> {
    node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
        .expect("a valid view")
        .value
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
                ui::hstack().child(ui::markdown("[deeper](https://example.com/deep)").key("deep")),
            ),
    )
    .validate_resolving(&mut Icons::new(|_| None))
    .expect("valid inline content")
    .value;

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

/// The document of node `/md0` after one `take` of `source`.
fn document_of(intake: &MarkdownIntake, source: &str, warnings: &mut Vec<String>) -> Arc<Document> {
    let mut parsed = intake.take(ONE, &markdown_view(&[source]), warnings);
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
