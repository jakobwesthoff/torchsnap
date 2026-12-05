// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Markdown to the block model, with the security rules of the release
//! notes.
//!
//! Release notes come from an update feed that is not signed, so the
//! parser keeps only what the view can draw safely: headings,
//! paragraphs, nested lists, code blocks and inline runs (emphasis,
//! strong, code, links). Raw HTML and images are dropped. A link keeps
//! its target only when that is an `http` or `https` URL. Everything
//! else becomes plain text.
//!
//! The crate knows nothing about GPUI or the product's domain, so core
//! and the ui crate may both depend on it (ADR 0033). A [`Document`]
//! holds plain owned data, so an `Arc<Document>` can cross threads.

use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};

/// Block nesting (lists inside lists inside quotes) beyond this depth is
/// dropped. A hostile feed could otherwise nest deep enough to overflow
/// the stack of the walk below.
const MAX_BLOCK_DEPTH: usize = 16;

/// The same bound for nested emphasis and strong runs.
const MAX_INLINE_DEPTH: usize = 32;

/// A parsed note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `level` runs from 1 to 6.
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    /// `start` is the first number of an ordered list and `None` for a
    /// bulleted one. Each item holds blocks, so lists nest.
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    /// The literal text, without the fences.
    CodeBlock(String),
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// An `http` or `https` URL, never anything else.
    pub link: Option<String>,
}

/// Parses `markdown` into blocks. It never fails: input the subset does
/// not cover loses that part and keeps its text where there is any.
pub fn parse(markdown: &str) -> Document {
    let arena = Arena::new();
    // No extension is switched on, so tables, strikethrough, bare URLs
    // and footnotes stay ordinary text.
    let root = parse_document(&arena, markdown, &Options::default());
    let mut blocks = Vec::new();
    collect_blocks(root, 0, &mut blocks);
    Document { blocks }
}

/// Whether `url` may become a link target. The rule is
/// [`torchsnap_link::parse`]: `http` or `https` (compared
/// case-insensitively, as browsers do), at most 2 048 bytes, no
/// whitespace, control character or backslash, no user-info part before
/// the host, and a host that is an ASCII name (an IDN only as punycode), a
/// dotted quad of four decimal parts of 0 to 255 without leading zeros (no
/// other spelling of a number) or a bracketed IPv6 address, with a port of
/// at most 65535 when there is one.
///
/// The host is the part of a link people read before they click, so
/// `https://apple.com@evil.example/` must not pass for `apple.com`.
pub fn is_safe_link(url: &str) -> bool {
    torchsnap_link::parse(url).is_ok()
}

fn collect_blocks<'a>(parent: &'a AstNode<'a>, depth: usize, out: &mut Vec<Block>) {
    if depth > MAX_BLOCK_DEPTH {
        return;
    }
    for node in parent.children() {
        let ast = node.data.borrow();
        match &ast.value {
            NodeValue::Heading(heading) => {
                let inlines = collect_inlines(node);
                if !inlines.is_empty() {
                    out.push(Block::Heading {
                        level: heading.level.clamp(1, 6),
                        inlines,
                    });
                }
            }
            NodeValue::Paragraph => {
                let inlines = collect_inlines(node);
                if !inlines.is_empty() {
                    out.push(Block::Paragraph(inlines));
                }
            }
            NodeValue::List(list) => {
                let start = match list.list_type {
                    ListType::Ordered => Some(list.start as u64),
                    ListType::Bullet => None,
                };
                let items = node
                    .children()
                    .map(|item| {
                        let mut blocks = Vec::new();
                        collect_blocks(item, depth + 1, &mut blocks);
                        blocks
                    })
                    .collect();
                out.push(Block::List { start, items });
            }
            NodeValue::CodeBlock(code) => {
                out.push(Block::CodeBlock(
                    code.literal.trim_end_matches('\n').to_string(),
                ));
            }
            // Raw HTML has no place in release notes, and a rule has
            // nothing to say.
            NodeValue::HtmlBlock(_) | NodeValue::ThematicBreak(_) => {}
            // A quote and any container the subset does not model keep
            // their content as ordinary blocks.
            _ => collect_blocks(node, depth + 1, out),
        }
    }
}

/// The style a run inherits from the nodes around it.
#[derive(Clone, Default)]
struct Context {
    bold: bool,
    italic: bool,
    link: Option<String>,
}

fn collect_inlines<'a>(parent: &'a AstNode<'a>) -> Vec<Inline> {
    let mut runs = Vec::new();
    inlines_of(parent, &Context::default(), 0, &mut runs);
    runs
}

fn inlines_of<'a>(parent: &'a AstNode<'a>, style: &Context, depth: usize, out: &mut Vec<Inline>) {
    if depth > MAX_INLINE_DEPTH {
        return;
    }
    for node in parent.children() {
        let ast = node.data.borrow();
        match &ast.value {
            NodeValue::Text(text) => push_run(out, text, style, false),
            NodeValue::Code(code) => push_run(out, &code.literal, style, true),
            NodeValue::SoftBreak => push_run(out, " ", style, false),
            NodeValue::LineBreak => push_run(out, "\n", style, false),
            NodeValue::Emph(_) => {
                let inner = Context {
                    italic: true,
                    ..style.clone()
                };
                inlines_of(node, &inner, depth + 1, out);
            }
            NodeValue::Strong(_) => {
                let inner = Context {
                    bold: true,
                    ..style.clone()
                };
                inlines_of(node, &inner, depth + 1, out);
            }
            NodeValue::Link(link) => {
                // An unsafe target keeps the link's text, so the note
                // still reads, but nothing can be clicked.
                let inner = Context {
                    link: is_safe_link(&link.url).then(|| link.url.clone()),
                    ..style.clone()
                };
                inlines_of(node, &inner, depth + 1, out);
            }
            // Images and raw inline HTML are dropped together with
            // anything inside them.
            NodeValue::Image(_) | NodeValue::HtmlInline(_) => {}
            _ => inlines_of(node, style, depth + 1, out),
        }
    }
}

/// Appends a run, merging it into the previous one when the style is the
/// same, so the view gets as few highlight ranges as possible.
fn push_run(out: &mut Vec<Inline>, text: &str, style: &Context, code: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.bold == style.bold
        && last.italic == style.italic
        && last.code == code
        && last.link == style.link
    {
        last.text.push_str(text);
        return;
    }
    out.push(Inline {
        text: text.to_string(),
        bold: style.bold,
        italic: style.italic,
        code,
        link: style.link.clone(),
    });
}

#[cfg(test)]
mod tests;
