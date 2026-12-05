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
//! and the ui crate may both depend on it (ADR 0073). A [`Document`]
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

/// The longest link accepted, in bytes.
const MAX_LINK_BYTES: usize = 2048;
const MAX_HOST_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;

/// Whether `url` may become a link target. The rule is the one of
/// `ui::link::parse` in the model crate, which an app test runs the same
/// links through: `http` or `https` (compared case-insensitively, as
/// browsers do), at most 2 048 bytes, no whitespace, control character
/// or backslash, no user-info part before the host, and a host that is
/// an ASCII name (an IDN only as punycode), a dotted quad of four decimal
/// parts of 0 to 255 without leading zeros (no other spelling of a number)
/// or a bracketed IPv6 address, with a port of at most 65535 when there is one.
///
/// The host is the part of a link people read before they click, so
/// `https://apple.com@evil.example/` must not pass for `apple.com`.
pub fn is_safe_link(url: &str) -> bool {
    if url.len() > MAX_LINK_BYTES {
        return false;
    }
    let after_scheme = ["https://", "http://"].iter().find_map(|scheme| {
        let head = url.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &url[scheme.len()..])
    });
    let Some(rest) = after_scheme else {
        return false;
    };
    if url.contains('\\') || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }

    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return false;
    }
    let port = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((inside, after)) = bracketed.split_once(']') else {
            return false;
        };
        let address = inside.contains(':')
            && inside
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b':');
        if !address {
            return false;
        }
        match after {
            "" => None,
            _ => match after.strip_prefix(':') {
                Some(port) => Some(port),
                None => return false,
            },
        }
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if !is_host_name(host) {
            return false;
        }
        port
    };
    port.is_none_or(|port| {
        !port.is_empty()
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u32>().is_ok_and(|port| port <= 65_535)
    })
}

/// An ASCII host name of dot-separated labels of letters, digits and
/// hyphens, with one trailing dot allowed. A name whose last label is a
/// number is accepted only as a canonical dotted quad: a URL parser reads
/// `127.1`, `0x7f.1` and `2130706433` as addresses other than the text
/// shows.
fn is_host_name(host: &str) -> bool {
    if host.is_empty() || host.len() > MAX_HOST_BYTES || !host.is_ascii() {
        return false;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    let labels_fit = name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= MAX_LABEL_BYTES
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !is_ascii_only_punycode(label)
    });
    let last = name.rsplit('.').next().unwrap_or(name);
    labels_fit && (!is_numeric_label(last) || is_dotted_quad(name))
}

/// A label that starts with `xn--` and is empty after it or ends in a
/// hyphen decodes to ASCII only, and an older UTS46 reads it as the text
/// before the hyphen: `xn--apple-.com` as `apple.com`.
fn is_ascii_only_punycode(label: &str) -> bool {
    label
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xn--"))
        && (label.len() == 4 || label.ends_with('-'))
}

/// A label a URL parser takes for a number: decimal digits, or `0x` and
/// any number of hex digits.
fn is_numeric_label(label: &str) -> bool {
    let decimal = !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit());
    let hex = label
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("0x"))
        && label[2..].bytes().all(|byte| byte.is_ascii_hexdigit());
    decimal || hex
}

/// Four decimal parts of 0 to 255 without a leading zero.
fn is_dotted_quad(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            part.len() <= 3
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (*part == "0" || !part.starts_with('0'))
                && part.parse::<u16>().is_ok_and(|octet| octet <= 255)
        })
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
            NodeValue::HtmlBlock(_) | NodeValue::ThematicBreak => {}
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
            NodeValue::Emph => {
                let inner = Context {
                    italic: true,
                    ..style.clone()
                };
                inlines_of(node, &inner, depth + 1, out);
            }
            NodeValue::Strong => {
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
