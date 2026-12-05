// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an SVG from outside the app may cost, checked on its XML before
//! usvg converts it.
//!
//! usvg copies the target of every `<use>` into its own tree, matches CSS
//! rules by backtracking, converts a marker once per vertex and lays out
//! text per fallback font. None of that is bounded by the size of the
//! file, so a document of a few kilobytes can take a thread for good or
//! ask for gigabytes. The checks here refuse such a document before
//! usvg sees it; the caller shows the fallback picture instead.

use std::collections::{HashMap, HashSet};
use std::fmt;

use resvg::usvg::roxmltree::{Document, Node, NodeId};
use simplecss::{SelectorToken, SelectorTokenizer};

/// The most elements a document may have once every `<use>` and every
/// `url(#id)` reference is expanded. usvg stops at a million.
const MAX_EXPANDED_ELEMENTS: u64 = 250_000;

/// The most attribute value and text bytes a document may have once
/// expanded. A path's `d` is parsed again for every copy, so this is the
/// limit that keeps one long path from being multiplied.
const MAX_EXPANDED_BYTES: u64 = 4 * 1024 * 1024;

/// The most text elements (`text`, `tspan`, `textPath`) once expanded.
/// Each missing glyph scans the installed fonts.
const MAX_TEXT_ELEMENTS: u64 = 64;

/// The most characters of text once expanded.
const MAX_TEXT_CHARS: u64 = 2048;

/// The deepest chain of elements, counting the elements a `<use>` or a
/// reference brings in. Every isolated group holds a layer while its
/// children draw.
const MAX_DEPTH: u64 = 64;

/// The most selectors in the `<style>` elements together.
const MAX_STYLE_RULES: usize = 256;

/// Why an SVG is not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// gzip data, which usvg would expand without a limit.
    Compressed,
    NotUtf8,
    /// An entity declaration, which roxmltree expands without a limit.
    Entity,
    /// The XML or the SVG does not parse. Carries the parser's message.
    Unparsable(String),
    /// A `<pattern>` is in use; resvg allocates its tile unclamped.
    Pattern,
    /// A filter is in use; resvg allocates its region unclamped.
    Filter,
    /// A `<marker>`, which usvg converts once per vertex of its path.
    Marker,
    /// A `<style>` the checks cannot vouch for. Carries the reason.
    Style(&'static str),
    TooManyElements,
    TooManyBytes,
    TooMuchText,
    TooDeep,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compressed => formatter.write_str("it is compressed"),
            Self::NotUtf8 => formatter.write_str("it is no UTF-8 text"),
            Self::Entity => formatter.write_str("it declares an entity"),
            Self::Unparsable(message) => write!(formatter, "it does not parse: {message}"),
            Self::Pattern => formatter.write_str("it uses a pattern"),
            Self::Filter => formatter.write_str("it uses a filter"),
            Self::Marker => formatter.write_str("it has a marker"),
            Self::Style(reason) => write!(formatter, "its style is refused: {reason}"),
            Self::TooManyElements => formatter.write_str("it expands to too many elements"),
            Self::TooManyBytes => formatter.write_str("it expands to too many bytes"),
            Self::TooMuchText => formatter.write_str("it has too much text"),
            Self::TooDeep => formatter.write_str("its elements nest too deep"),
        }
    }
}

// =========================================================
// Style sheets
// =========================================================

/// Refuses CSS that usvg would match by backtracking or that this scan
/// cannot read: any combinator (a descendant check recurses once per
/// ancestor and per combinator, with no memo), more than
/// [`MAX_STYLE_RULES`] selectors, an at-rule and a block inside a block.
/// Plain type, class, id and attribute selectors, as design tools
/// write them, pass.
///
/// `rules` counts the selectors of all style elements of the document.
fn check_style(css: &str, rules: &mut usize) -> Result<(), Refusal> {
    let css = without_comments(css);
    let mut block_depth = 0;
    let mut prelude_start = 0;
    for (index, character) in css.char_indices() {
        match character {
            '{' => {
                if block_depth > 0 {
                    return Err(Refusal::Style("a block inside a block"));
                }
                block_depth = 1;
                check_selectors(&css[prelude_start..index], rules)?;
            }
            '}' => {
                if block_depth == 0 {
                    return Err(Refusal::Style("a closing brace without a block"));
                }
                block_depth = 0;
                prelude_start = index + 1;
            }
            // A statement without a block, such as `@import`, ends here.
            ';' if block_depth == 0 => prelude_start = index + 1,
            _ => {}
        }
    }
    if block_depth != 0 || !css[prelude_start..].trim().is_empty() {
        return Err(Refusal::Style("an unfinished block"));
    }
    Ok(())
}

fn check_selectors(prelude: &str, rules: &mut usize) -> Result<(), Refusal> {
    if prelude.trim_start().starts_with('@') {
        return Err(Refusal::Style("an at-rule"));
    }
    for selector in prelude.split(',') {
        *rules += 1;
        if *rules > MAX_STYLE_RULES {
            return Err(Refusal::Style("too many rules"));
        }
        for token in SelectorTokenizer::from(selector.trim()) {
            match token {
                Ok(
                    SelectorToken::DescendantCombinator
                    | SelectorToken::ChildCombinator
                    | SelectorToken::AdjacentCombinator,
                ) => return Err(Refusal::Style("a combinator")),
                Ok(_) => {}
                Err(_) => return Err(Refusal::Style("a selector that does not parse")),
            }
        }
    }
    Ok(())
}

fn without_comments(css: &str) -> String {
    let mut kept = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        kept.push_str(&rest[..start]);
        kept.push(' ');
        rest = match rest[start + 2..].find("*/") {
            Some(end) => &rest[start + 2 + end + 2..],
            None => "",
        };
    }
    kept.push_str(rest);
    kept
}

// =========================================================
// Expanded weight
// =========================================================

/// What an element costs once everything it pulls in is expanded. Every
/// field saturates, so a hostile multiplication ends at the budget and
/// not in an overflow.
#[derive(Debug, Clone, Copy, Default)]
struct Weight {
    elements: u64,
    bytes: u64,
    text_elements: u64,
    text_chars: u64,
    depth: u64,
}

impl Weight {
    /// Adds `other` as a child or as a target: the counts sum up and the
    /// depth is that of the deepest.
    fn include(&mut self, other: Weight) {
        self.elements = self.elements.saturating_add(other.elements);
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.text_elements = self.text_elements.saturating_add(other.text_elements);
        self.text_chars = self.text_chars.saturating_add(other.text_chars);
        self.depth = self.depth.max(other.depth);
    }

    fn times(self, factor: u64) -> Self {
        Self {
            elements: self.elements.saturating_mul(factor),
            bytes: self.bytes.saturating_mul(factor),
            text_elements: self.text_elements.saturating_mul(factor),
            text_chars: self.text_chars.saturating_mul(factor),
            depth: self.depth,
        }
    }
}

fn is_text_element(node: Node) -> bool {
    matches!(node.tag_name().name(), "text" | "tspan" | "textPath")
}

/// The ids named by `url(#id)` in `value`, with or without quotes.
fn url_targets(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|after| {
        let inside = after.split(')').next()?.trim();
        let inside = inside.trim_matches(|c| c == '\'' || c == '"');
        inside.strip_prefix('#')
    })
}

/// The elements `node` pulls in besides its children: the `#id` of an
/// `href` and every `url(#id)` of an attribute.
fn references<'a>(node: Node<'a, '_>, ids: &HashMap<&'a str, NodeId>) -> Vec<NodeId> {
    let mut targets = Vec::new();
    for attribute in node.attributes() {
        let value = attribute.value();
        if attribute.name() == "href" {
            targets.extend(value.strip_prefix('#').and_then(|id| ids.get(id)));
        }
        targets.extend(url_targets(value).filter_map(|id| ids.get(id)));
    }
    targets
}

/// The text nodes directly below `node`.
fn own_text<'a>(node: Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    node.children()
        .filter(Node::is_text)
        .filter_map(|child| child.text())
}

/// The weight of the element's own start tag and text, without what it
/// pulls in.
fn own_weight(node: Node) -> Weight {
    let mut weight = Weight {
        elements: 1,
        bytes: node
            .attributes()
            .map(|attribute| attribute.value().len() as u64)
            .sum(),
        text_elements: u64::from(is_text_element(node)),
        ..Weight::default()
    };
    for text in own_text(node) {
        weight.bytes = weight.bytes.saturating_add(text.len() as u64);
        if is_text_element(node) {
            weight.text_chars = weight
                .text_chars
                .saturating_add(text.chars().count() as u64);
        }
    }
    weight
}

/// One element being weighed: what it pulls in, how far through that
/// list the walk is, and the sum so far.
struct Frame {
    node: NodeId,
    pulled_in: Vec<NodeId>,
    next: usize,
    sum: Weight,
}

/// Weighs the elements of one document. A reference cycle counts as
/// nothing where it closes, as usvg skips it. The walk keeps an explicit
/// stack, so a deep document cannot overflow the thread's, and an
/// element weighed once is not weighed again, also across calls.
struct Weigher<'a, 'input> {
    document: &'a Document<'input>,
    ids: HashMap<&'a str, NodeId>,
    weighed: HashMap<NodeId, Weight>,
}

impl<'a, 'input> Weigher<'a, 'input> {
    fn frame(&self, id: NodeId) -> Frame {
        let node = self.document.get_node(id).expect("an id of this document");
        let mut pulled_in: Vec<NodeId> = node
            .children()
            .filter(Node::is_element)
            .map(|child| child.id())
            .collect();
        pulled_in.extend(references(node, &self.ids));
        Frame {
            node: id,
            pulled_in,
            next: 0,
            sum: own_weight(node),
        }
    }

    /// The expanded weight of the element `root`.
    fn weigh(&mut self, root: NodeId) -> Weight {
        if let Some(known) = self.weighed.get(&root) {
            return *known;
        }
        let mut in_progress: HashSet<NodeId> = HashSet::from([root]);
        let mut stack = vec![self.frame(root)];
        loop {
            let top = stack.last_mut().expect("the root stays until the end");
            if let Some(&target) = top.pulled_in.get(top.next) {
                top.next += 1;
                if let Some(known) = self.weighed.get(&target) {
                    top.sum.include(*known);
                } else if in_progress.insert(target) {
                    let frame = self.frame(target);
                    stack.push(frame);
                }
                continue;
            }
            let mut finished = stack.pop().expect("the top was just read");
            finished.sum.depth += 1;
            in_progress.remove(&finished.node);
            self.weighed.insert(finished.node, finished.sum);
            match stack.last_mut() {
                Some(parent) => parent.sum.include(finished.sum),
                None => return finished.sum,
            }
        }
    }
}

// =========================================================
// The check
// =========================================================

/// Refuses a document that would cost more than its picture is worth
/// (see the module text). Runs before usvg converts it.
pub(crate) fn check(document: &Document) -> Result<(), Refusal> {
    let mut ids: HashMap<&str, NodeId> = HashMap::new();
    let mut element_count: u64 = 0;
    let mut style_rules = 0;
    let mut style_targets: Vec<&str> = Vec::new();
    for node in document.descendants().filter(Node::is_element) {
        element_count += 1;
        if let Some(id) = node.attribute("id") {
            ids.entry(id).or_insert(node.id());
        }
        match node.tag_name().name() {
            "marker" => return Err(Refusal::Marker),
            // usvg takes every element named `style`, in any namespace.
            "style" => {
                let css: String = own_text(node).collect();
                check_style(&css, &mut style_rules)?;
                style_targets.extend(own_text(node).flat_map(url_targets));
            }
            _ => {}
        }
    }

    let mut weigher = Weigher {
        document,
        ids,
        weighed: HashMap::new(),
    };
    let mut weight = weigher.weigh(document.root_element().id());
    // Style rules apply to elements this walk does not know, so what a
    // rule references is charged once per element of the document.
    for target in style_targets {
        if let Some(&id) = weigher.ids.get(target) {
            weight.include(weigher.weigh(id).times(element_count));
        }
    }

    if weight.depth > MAX_DEPTH {
        return Err(Refusal::TooDeep);
    }
    if weight.elements > MAX_EXPANDED_ELEMENTS {
        return Err(Refusal::TooManyElements);
    }
    if weight.bytes > MAX_EXPANDED_BYTES {
        return Err(Refusal::TooManyBytes);
    }
    if weight.text_elements > MAX_TEXT_ELEMENTS || weight.text_chars > MAX_TEXT_CHARS {
        return Err(Refusal::TooMuchText);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">{body}</svg>"#)
    }

    /// The reason `svg` is refused, `None` when it passes.
    fn refusal_of(svg: &str) -> Option<Refusal> {
        let document = Document::parse(svg).expect("the fixture is XML");
        check(&document).err()
    }

    fn rules_of(css: &str) -> Result<usize, Refusal> {
        let mut rules = 0;
        check_style(css, &mut rules).map(|()| rules)
    }

    #[test]
    fn plain_rules_pass_and_are_counted() {
        assert_eq!(rules_of(".a{fill:red} #b, rect{stroke:blue}"), Ok(3));
        assert_eq!(rules_of("rect[fill=red]:first-child{fill:blue}"), Ok(1));
    }

    #[test]
    fn each_combinator_is_refused() {
        for css in ["g g{a:b}", "g>g{a:b}", "g + g{a:b}", "a, g  g{a:b}"] {
            assert_eq!(rules_of(css), Err(Refusal::Style("a combinator")), "{css}");
        }
    }

    #[test]
    fn a_comment_is_not_a_selector() {
        assert_eq!(rules_of("/* g g */ .a{fill:red} /* x"), Ok(1));
    }

    #[test]
    fn the_rule_limit_counts_selectors_of_all_styles() {
        let mut rules = 0;
        let css = (0..200)
            .map(|i| format!(".a{i}{{a:b}}"))
            .collect::<String>();
        assert_eq!(check_style(&css, &mut rules), Ok(()));
        assert_eq!(
            check_style(&css, &mut rules),
            Err(Refusal::Style("too many rules"))
        );
    }

    #[test]
    fn what_the_scan_cannot_read_is_refused() {
        for (css, reason) in [
            ("@media print{.a{b:c}}", "an at-rule"),
            (".a{b{c:d}}", "a block inside a block"),
            ("}", "a closing brace without a block"),
            (".a{b:c", "an unfinished block"),
            (".a", "an unfinished block"),
        ] {
            assert_eq!(rules_of(css), Err(Refusal::Style(reason)), "{css}");
        }
        assert_eq!(rules_of("@import 'a.css'; .a{b:c}"), Ok(1));
    }

    #[test]
    fn urls_name_their_ids_with_or_without_quotes() {
        let ids: Vec<_> =
            url_targets("fill:url(#a); stroke: url( '#b' ) url(\"#c\") url(x.png) url(#d")
                .collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn a_small_icon_passes() {
        let icon = svg(
            r##"<defs><linearGradient id="g"><stop offset="0"/></linearGradient></defs><path d="M0 0L8 8" fill="url(#g)"/>"##,
        );
        assert_eq!(refusal_of(&icon), None);
    }

    #[test]
    fn the_depth_limit_counts_the_longest_chain_including_the_root() {
        let nested = |groups: usize| {
            svg(&format!(
                "{}<rect/>{}",
                "<g>".repeat(groups),
                "</g>".repeat(groups)
            ))
        };
        // The svg element, the groups and the rect.
        assert_eq!(refusal_of(&nested(62)), None);
        assert_eq!(refusal_of(&nested(63)), Some(Refusal::TooDeep));
    }

    #[test]
    fn the_depth_includes_what_a_use_brings_in() {
        let deep = format!("{}<rect/>{}", "<g>".repeat(40), "</g>".repeat(40));
        let used = svg(&format!(
            r##"<defs><g id="a">{deep}</g></defs><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><g><use href="#a"/></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g></g>"##
        ));
        assert_eq!(refusal_of(&used), Some(Refusal::TooDeep));
    }

    #[test]
    fn a_cycle_counts_nothing_where_it_closes() {
        let cycle = svg(
            r##"<g id="a"><rect/><use href="#a"/></g><g id="b" clip-path="url(#c)"/><g id="c" mask="url(#b)"/>"##,
        );
        assert_eq!(refusal_of(&cycle), None);
    }

    #[test]
    fn a_reference_in_an_attribute_counts_like_a_use() {
        // A mask of 10 elements referenced by 30000 elements.
        let mask = format!(r##"<mask id="m">{}</mask>"##, "<rect/>".repeat(10));
        let users = r##"<rect mask="url(#m)"/>"##.repeat(30_000);
        assert_eq!(
            refusal_of(&svg(&format!("{mask}{users}"))),
            Some(Refusal::TooManyElements)
        );
    }

    #[test]
    fn a_reference_in_a_style_is_charged_once_per_element() {
        let heavy = format!(r##"<mask id="m">{}</mask>"##, "<rect/>".repeat(1000));
        let light = r##"<linearGradient id="g"><stop/></linearGradient>"##;
        let rects = "<rect/>".repeat(500);
        assert_eq!(
            refusal_of(&svg(&format!(
                "<style>.a{{mask:url(#m)}}</style>{heavy}{rects}"
            ))),
            Some(Refusal::TooManyElements)
        );
        assert_eq!(
            refusal_of(&svg(&format!(
                "<style>.a{{fill:url(#g)}}</style>{light}{rects}"
            ))),
            None
        );
    }

    #[test]
    fn the_byte_limit_counts_expanded_attribute_values_and_text() {
        let data = "M0 0 ".repeat(40_000);
        let once = svg(&format!(r##"<path id="p" d="{data}"/>"##));
        assert_eq!(refusal_of(&once), None);
        let thirty = svg(&format!(
            r##"<defs><path id="p" d="{data}"/></defs>{}"##,
            r##"<use href="#p"/>"##.repeat(30)
        ));
        assert_eq!(refusal_of(&thirty), Some(Refusal::TooManyBytes));
    }

    #[test]
    fn text_is_counted_by_elements_and_characters() {
        assert_eq!(refusal_of(&svg(&"<text>a</text>".repeat(64))), None);
        assert_eq!(
            refusal_of(&svg(&"<text>a</text>".repeat(65))),
            Some(Refusal::TooMuchText)
        );
        assert_eq!(
            refusal_of(&svg(&format!("<text>{}</text>", "a".repeat(2048)))),
            None
        );
        assert_eq!(
            refusal_of(&svg(&format!("<text>{}</text>", "a".repeat(2049)))),
            Some(Refusal::TooMuchText)
        );
    }

    #[test]
    fn a_style_in_any_namespace_and_a_marker_are_refused() {
        let foreign = svg(r#"<x:style xmlns:x="urn:x">g g{a:b}</x:style>"#);
        assert_eq!(refusal_of(&foreign), Some(Refusal::Style("a combinator")));
        assert_eq!(refusal_of(&svg("<marker/>")), Some(Refusal::Marker));
    }
}
