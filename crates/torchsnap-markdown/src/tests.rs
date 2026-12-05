// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn plain(text: &str) -> Inline {
    Inline {
        text: text.to_string(),
        ..Inline::default()
    }
}

fn link(text: &str, url: &str) -> Inline {
    Inline {
        text: text.to_string(),
        link: Some(url.to_string()),
        ..Inline::default()
    }
}

/// Every link target in the document.
fn links(blocks: &[Block]) -> Vec<String> {
    let mut found = Vec::new();
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => {
                found.extend(inlines.iter().filter_map(|run| run.link.clone()));
            }
            Block::List { items, .. } => {
                for item in items {
                    found.extend(links(item));
                }
            }
            Block::CodeBlock(_) => {}
        }
    }
    found
}

/// All text of the document, for "the text survives" checks.
fn text_of(blocks: &[Block]) -> String {
    let mut text = String::new();
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => {
                text.extend(inlines.iter().map(|run| run.text.as_str()));
            }
            Block::List { items, .. } => {
                for item in items {
                    text.push_str(&text_of(item));
                }
            }
            Block::CodeBlock(code) => text.push_str(code),
        }
        text.push('\n');
    }
    text
}

#[test]
fn a_document_can_cross_threads() {
    fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<Document>();
}

#[test]
fn parses_a_heading_with_its_level() {
    let doc = parse("## Fixed\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Heading {
            level: 2,
            inlines: vec![plain("Fixed")]
        }]
    );
}

#[test]
fn parses_a_setext_heading() {
    let doc = parse("Title\n=====\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Heading {
            level: 1,
            inlines: vec![plain("Title")]
        }]
    );
}

#[test]
fn parses_paragraphs_and_joins_soft_breaks_with_a_space() {
    let doc = parse("first line\nsecond line\n\nnext paragraph\n");
    assert_eq!(
        doc.blocks,
        vec![
            Block::Paragraph(vec![plain("first line second line")]),
            Block::Paragraph(vec![plain("next paragraph")]),
        ]
    );
}

#[test]
fn keeps_a_hard_break_as_a_newline() {
    let doc = parse("one\\\ntwo\n");
    assert_eq!(doc.blocks, vec![Block::Paragraph(vec![plain("one\ntwo")])]);
}

#[test]
fn parses_emphasis_strong_code_and_their_nesting() {
    let doc = parse("a *b* **c** `d` ***e***\n");
    let Some(Block::Paragraph(runs)) = doc.blocks.first() else {
        panic!("expected a paragraph, got {:?}", doc.blocks);
    };
    let styles: Vec<_> = runs
        .iter()
        .map(|run| (run.text.as_str(), run.bold, run.italic, run.code))
        .collect();
    assert_eq!(
        styles,
        vec![
            ("a ", false, false, false),
            ("b", false, true, false),
            (" ", false, false, false),
            ("c", true, false, false),
            (" ", false, false, false),
            ("d", false, false, true),
            (" ", false, false, false),
            ("e", true, true, false),
        ]
    );
}

#[test]
fn keeps_an_http_and_an_https_link() {
    let doc = parse("[a](https://example.com/x?y=1) and [b](http://example.org)\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Paragraph(vec![
            link("a", "https://example.com/x?y=1"),
            plain(" and "),
            link("b", "http://example.org"),
        ])]
    );
}

#[test]
fn a_link_keeps_the_style_around_it() {
    let doc = parse("**[a](https://example.com)**\n");
    let Some(Block::Paragraph(runs)) = doc.blocks.first() else {
        panic!("expected a paragraph, got {:?}", doc.blocks);
    };
    assert_eq!(runs.len(), 1);
    assert!(runs[0].bold);
    assert_eq!(runs[0].link.as_deref(), Some("https://example.com"));
}

#[test]
fn parses_a_nested_bulleted_list() {
    let doc = parse("- one\n  - inner a\n  - inner b\n- two\n");
    assert_eq!(
        doc.blocks,
        vec![Block::List {
            start: None,
            items: vec![
                vec![
                    Block::Paragraph(vec![plain("one")]),
                    Block::List {
                        start: None,
                        items: vec![
                            vec![Block::Paragraph(vec![plain("inner a")])],
                            vec![Block::Paragraph(vec![plain("inner b")])],
                        ],
                    },
                ],
                vec![Block::Paragraph(vec![plain("two")])],
            ],
        }]
    );
}

#[test]
fn an_ordered_list_remembers_its_first_number() {
    let doc = parse("3. three\n4. four\n");
    let Some(Block::List { start, items }) = doc.blocks.first() else {
        panic!("expected a list, got {:?}", doc.blocks);
    };
    assert_eq!(*start, Some(3));
    assert_eq!(items.len(), 2);
}

#[test]
fn parses_fenced_and_indented_code_blocks_literally() {
    let doc = parse("```rust\nlet a = *b*;\n```\n\n    indented\n");
    assert_eq!(
        doc.blocks,
        vec![
            Block::CodeBlock("let a = *b*;".to_string()),
            Block::CodeBlock("indented".to_string()),
        ]
    );
}

#[test]
fn a_code_block_never_becomes_a_link() {
    let doc = parse("```\n[x](https://example.com)\n```\n");
    assert_eq!(
        doc.blocks,
        vec![Block::CodeBlock("[x](https://example.com)".to_string())]
    );
    assert!(links(&doc.blocks).is_empty());
}

#[test]
fn script_links_keep_their_text_and_lose_the_target() {
    for url in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "java&#115;cript:alert(1)",
        "vbscript:msgbox(1)",
    ] {
        let doc = parse(&format!("[click me]({url})\n"));
        assert_eq!(
            doc.blocks,
            vec![Block::Paragraph(vec![plain("click me")])],
            "target {url:?}"
        );
    }
}

#[test]
fn data_file_mailto_and_relative_targets_are_not_links() {
    for url in [
        "data:text/html,<script>alert(1)</script>",
        "file:///etc/passwd",
        "mailto:someone@example.com",
        "//example.com/x",
        "/relative/path",
        "example.com",
        "ftp://example.com",
        "tel:123",
    ] {
        let doc = parse(&format!("[t]({url})\n"));
        assert!(links(&doc.blocks).is_empty(), "target {url:?}");
        assert_eq!(text_of(&doc.blocks), "t\n", "target {url:?}");
    }
}

#[test]
fn autolinks_follow_the_same_rule() {
    let doc = parse("<javascript:alert(1)> <https://example.com>\n");
    assert_eq!(links(&doc.blocks), vec!["https://example.com".to_string()]);
}

#[test]
fn reference_links_follow_the_same_rule() {
    let doc =
        parse("[a][bad] [b][good]\n\n[bad]: javascript:alert(1)\n[good]: https://example.com\n");
    assert_eq!(links(&doc.blocks), vec!["https://example.com".to_string()]);
}

#[test]
fn is_safe_link_rejects_a_user_info_part_and_a_bad_host_or_port() {
    for url in [
        "https://apple.com@evil.example/",
        "https://@evil.example/",
        "https://user:secret@evil.example/",
        "https:///path",
        "https://?q=1",
        "https://exa\\mple.com",
        "https://b\u{fc}cher.example/",
        "https://a..b.example/",
        "https://example.com:/",
        "https://example.com:65536/",
        "https://[zz::1]/",
        "https://[2001:db8::1",
        "https://[::1]x/",
        "https://[::1]80",
    ] {
        assert!(!is_safe_link(url), "{url}");
    }
    assert!(!is_safe_link(&format!(
        "https://example.com/{}",
        "a".repeat(2048)
    )));
}

#[test]
fn is_safe_link_accepts_ports_ipv6_punycode_and_at_signs_after_the_host() {
    for url in [
        "http://example.com:8080/a?b#c",
        "https://[2001:db8::1]:443/",
        "https://xn--bcher-kva.example/",
        "https://example.com/a@b",
        "https://example.com?next=@evil.example",
        "https://example.com.",
    ] {
        assert!(is_safe_link(url), "{url}");
    }
}

#[test]
fn is_safe_link_refuses_numeric_hosts_a_url_parser_reads_as_another_address() {
    let accepted: Vec<&str> = [
        "16843009",
        "16843009.",
        "0x7f.1",
        "0x7f.0x0.0x0.0x1",
        "0X7F",
        "0x",
        "127.1",
        "0177.0.0.1",
        "01.2.3.4",
        "1.2.3",
        "1.2.3.4.5",
        "1.2.3.4.5.",
        "1.2.3.256",
        "1.2.3.1000",
        "1.2.3.04",
        "0.0.0.00",
        "example.123",
        "example.0x1f",
        "xn--",
        "XN--",
        "xn--apple-.com",
        "XN--2130706433-",
        "example.xn--",
        "a.xn--b-",
    ]
    .into_iter()
    .filter(|host| is_safe_link(&format!("https://{host}/")))
    .collect();
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn is_safe_link_accepts_canonical_quads_and_names_that_only_contain_digits() {
    let refused: Vec<&str> = [
        "1.1.1.1",
        "0.0.0.0",
        "255.255.255.255",
        "1.2.3.4.",
        "3com.com",
        "123.example.com",
        "a.0xg",
        "0x.example",
        "xn--mnchen-3ya.de",
    ]
    .into_iter()
    .filter(|host| !is_safe_link(&format!("https://{host}:8080/")))
    .collect();
    assert!(refused.is_empty(), "{refused:?}");
}

#[test]
fn is_safe_link_rejects_targets_with_whitespace_or_control_characters() {
    assert!(is_safe_link("https://example.com/a"));
    assert!(is_safe_link("HTTPS://EXAMPLE.COM"));
    assert!(!is_safe_link("https://"));
    assert!(!is_safe_link("http://"));
    assert!(!is_safe_link(" https://example.com"));
    assert!(!is_safe_link("https://exa mple.com"));
    assert!(!is_safe_link("https://example.com/\u{0}"));
    assert!(!is_safe_link("https://example.com/\n"));
    assert!(!is_safe_link("httpx://example.com"));
    assert!(!is_safe_link(""));
    assert!(!is_safe_link("htt"));
}

#[test]
fn raw_html_blocks_and_inline_html_are_dropped() {
    let doc = parse(
        "<script>alert(1)</script>\n\n<div onclick=\"x()\">block</div>\n\nbefore <b>bold</b><img src=x onerror=y> after\n",
    );
    let text = text_of(&doc.blocks);
    assert!(!text.contains("script"), "{text:?}");
    assert!(!text.contains("onclick"), "{text:?}");
    assert!(!text.contains("<b>"), "{text:?}");
    assert!(!text.contains("onerror"), "{text:?}");
    assert!(text.contains("before"), "{text:?}");
    assert!(text.contains("after"), "{text:?}");
}

#[test]
fn images_are_dropped_with_their_alt_text_and_target() {
    let doc = parse("before ![alt text](https://example.com/a.png) after\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Paragraph(vec![plain("before  after")])]
    );
    assert!(links(&doc.blocks).is_empty());
}

#[test]
fn a_linked_image_leaves_no_link() {
    let doc = parse("[![alt](https://example.com/a.png)](https://example.com)\n");
    assert!(links(&doc.blocks).is_empty());
    assert!(!text_of(&doc.blocks).contains("alt"));
}

#[test]
fn a_block_quote_keeps_its_content_as_blocks() {
    let doc = parse("> quoted\n> - item\n");
    assert_eq!(
        doc.blocks,
        vec![
            Block::Paragraph(vec![plain("quoted")]),
            Block::List {
                start: None,
                items: vec![vec![Block::Paragraph(vec![plain("item")])]],
            },
        ]
    );
}

#[test]
fn a_thematic_break_is_dropped() {
    let doc = parse("a\n\n---\n\nb\n");
    assert_eq!(
        doc.blocks,
        vec![
            Block::Paragraph(vec![plain("a")]),
            Block::Paragraph(vec![plain("b")]),
        ]
    );
}

#[test]
fn extensions_stay_off() {
    let doc = parse("~~gone~~ www.example.com\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert!(links(&doc.blocks).is_empty());
    assert!(text_of(&doc.blocks).contains("~~gone~~"));
}

#[test]
fn empty_and_whitespace_input_gives_no_blocks() {
    assert!(parse("").blocks.is_empty());
    assert!(parse("  \n\n").blocks.is_empty());
}

#[test]
fn deeply_nested_input_does_not_overflow_the_stack() {
    let nested_lists = format!("{}x\n", "- ".repeat(2000));
    let emphasis = format!("{}x{}\n", "*a **b ".repeat(500), "** a*".repeat(500));
    for input in [nested_lists, emphasis] {
        assert!(!parse(&input).blocks.is_empty());
    }
    // Past the block limit a quote's content is dropped, which is the
    // point: the walk stops instead of recursing 5000 levels.
    assert!(
        parse(&format!("{} deep\n", ">".repeat(5000)))
            .blocks
            .is_empty()
    );
}

#[test]
fn list_nesting_beyond_the_limit_is_cut_off() {
    fn depth(blocks: &[Block]) -> usize {
        blocks
            .iter()
            .map(|block| match block {
                Block::List { items, .. } => {
                    1 + items.iter().map(|item| depth(item)).max().unwrap_or(0)
                }
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }
    let doc = parse(&format!("{}deep\n", "- ".repeat(MAX_BLOCK_DEPTH + 8)));
    assert!(depth(&doc.blocks) > 0);
    assert!(depth(&doc.blocks) <= MAX_BLOCK_DEPTH + 1);
}

#[test]
fn non_ascii_text_survives() {
    let doc = parse("Grüße 日本語 🎉\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Paragraph(vec![plain("Grüße 日本語 🎉")])]
    );
}

/// The release feed reads `CHANGELOG.md` sections as notes (release
/// plan 8.3), so each dated section must parse and keep its text and
/// its links safe.
#[test]
fn every_dated_changelog_section_parses() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../CHANGELOG.md");
    let changelog = std::fs::read_to_string(&path).expect("the repository has a CHANGELOG.md");
    let mut sections = 0;
    for section in changelog.split("\n## ").skip(1) {
        let (title, body) = section.split_once('\n').unwrap_or((section, ""));
        // `[Unreleased]` has no date and is not a release note.
        if !title.contains(" - ") {
            continue;
        }
        sections += 1;
        let doc = parse(body);
        assert!(
            !doc.blocks.is_empty(),
            "section {title:?} parsed to nothing"
        );
        assert!(
            doc.blocks
                .iter()
                .any(|b| matches!(b, Block::Heading { .. })),
            "section {title:?} lost its headings"
        );
        assert!(
            doc.blocks.iter().any(|b| matches!(b, Block::List { .. })),
            "section {title:?} lost its lists"
        );
        for url in links(&doc.blocks) {
            assert!(is_safe_link(&url), "section {title:?}: {url}");
        }
    }
    assert!(sections > 0, "no dated section found in {path:?}");
}
