// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The subset of SVG that an icon from outside the app may use, enforced by
//! rebuilding the document.
//!
//! [`sanitize`] reads the XML, keeps the elements and attributes of a short
//! allowlist, and writes a new SVG text from them. usvg parses that text and
//! nothing else, so whatever it would read beyond the lists (style sheets,
//! `use`, masks, filters, text, images, every spelling of a reference) never
//! reaches it. A design that checked the original document against what
//! usvg would read had to read references exactly as usvg does, and each
//! difference was a way past the check.
//!
//! What the lists allow cannot name a file or another document. Cost is
//! bounded by the caps below, which are chosen from what resvg and tiny-skia
//! do per element, per pixel and per path edge.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use resvg::usvg::roxmltree::{Document, Node};
use simplecss::DeclarationTokenizer;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";

/// The most elements a document may keep, the `svg` element included.
const MAX_ELEMENTS: u64 = 5_000;

/// The most bytes of attribute values a document may keep.
const MAX_ATTRIBUTE_BYTES: u64 = 1024 * 1024;

/// The deepest chain of kept elements, the `svg` element being level 1.
const MAX_DEPTH: u32 = 64;

/// The most stops a gradient may resolve to: its own and those of every
/// gradient on its `href` chain.
const MAX_STOPS: u64 = 64;

/// The longest `href` chain between gradients, in links.
const MAX_HREF_LINKS: usize = 8;

/// The most shapes times two (fill and stroke) times the largest stop count
/// of any gradient. tiny-skia compares every stop for every covered pixel,
/// so the product bounds the work a gradient adds.
const MAX_PAINT_COST: u64 = 65_536;

/// The most elements with an `opacity` other than 1. resvg draws each into
/// a layer of up to (5 x side)^2 x 4 bytes.
const MAX_OPACITY_ELEMENTS: u64 = 256;

/// The most elements with an `opacity` other than 1 on one chain of
/// ancestors. These layers are alive at the same time.
const MAX_OPACITY_CHAIN: u32 = 8;

/// The most tokens in all `d` and `points` values. tiny-skia keeps the
/// edges of a path sorted by insertion, which costs the square of their
/// number in the worst case.
const MAX_GEOMETRY_TOKENS: u64 = 16_384;

/// Why an SVG is not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// gzip data.
    Compressed,
    NotUtf8,
    /// An entity declaration, which roxmltree expands without a limit.
    Entity,
    /// The XML or the SVG does not parse. Carries the parser's message.
    Unparsable(String),
    /// The root is no `svg` element of the SVG namespace.
    NotSvg,
    /// An element outside the allowlist. Carries its name.
    Element(String),
    /// An attribute outside the allowlist, or one with a value the
    /// allowlist does not take. Carries its name.
    Attribute(String),
    /// A `style` declaration outside the allowlist. Carries its name.
    Style(String),
    /// A reference that names no gradient of the document, spells itself
    /// outside the grammar, or makes a gradient chain too long or circular.
    Reference(&'static str),
    DuplicateId,
    TooManyElements,
    TooManyBytes,
    TooDeep,
    TooManyStops,
    PaintCost,
    TooMuchOpacity,
    TooManyGeometryTokens,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compressed => formatter.write_str("it is compressed"),
            Self::NotUtf8 => formatter.write_str("it is no UTF-8 text"),
            Self::Entity => formatter.write_str("it declares an entity"),
            Self::Unparsable(message) => write!(formatter, "it does not parse: {message}"),
            Self::NotSvg => formatter.write_str("its root is no svg element"),
            Self::Element(name) => write!(formatter, "it has an element '{name}'"),
            Self::Attribute(name) => write!(formatter, "it has an attribute '{name}'"),
            Self::Style(name) => write!(formatter, "it has a style property '{name}'"),
            Self::Reference(reason) => write!(formatter, "a reference is refused: {reason}"),
            Self::DuplicateId => formatter.write_str("two gradients share an id"),
            Self::TooManyElements => formatter.write_str("it has too many elements"),
            Self::TooManyBytes => formatter.write_str("its attribute values are too long"),
            Self::TooDeep => formatter.write_str("its elements nest too deep"),
            Self::TooManyStops => formatter.write_str("a gradient has too many stops"),
            Self::PaintCost => formatter.write_str("its shapes and gradients cost too much"),
            Self::TooMuchOpacity => formatter.write_str("it has too many opacity layers"),
            Self::TooManyGeometryTokens => formatter.write_str("its paths are too long"),
        }
    }
}

// =========================================================
// The lists
// =========================================================

/// The elements that are kept. Anything else in the SVG namespace refuses
/// the document, except the ones in [`is_dropped`].
const KEPT_ELEMENTS: [&str; 13] = [
    "svg",
    "g",
    "defs",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "linearGradient",
    "radialGradient",
    "stop",
];

/// The elements that are left out together with what is below them. Their
/// content never draws.
fn is_dropped(name: &str) -> bool {
    matches!(name, "title" | "desc" | "metadata")
}

fn is_gradient(name: &str) -> bool {
    matches!(name, "linearGradient" | "radialGradient")
}

fn is_shape(name: &str) -> bool {
    matches!(
        name,
        "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon"
    )
}

/// The presentation properties, which may come as attributes and as
/// declarations of a `style` attribute.
fn is_presentation(name: &str) -> bool {
    matches!(
        name,
        "fill"
            | "fill-opacity"
            | "fill-rule"
            | "stroke"
            | "stroke-width"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "stroke-miterlimit"
            | "stroke-opacity"
            | "opacity"
            | "display"
            | "visibility"
            | "color"
            | "stop-color"
            | "stop-opacity"
            | "shape-rendering"
    )
}

/// The attributes that are not presentation properties and are kept. The
/// list holds for every element; nothing is checked per element.
fn is_structure_or_geometry(name: &str) -> bool {
    matches!(
        name,
        "viewBox"
            | "width"
            | "height"
            | "preserveAspectRatio"
            | "d"
            | "x"
            | "y"
            | "x1"
            | "y1"
            | "x2"
            | "y2"
            | "cx"
            | "cy"
            | "r"
            | "rx"
            | "ry"
            | "fx"
            | "fy"
            | "fr"
            | "points"
            | "transform"
            | "gradientTransform"
            | "gradientUnits"
            | "spreadMethod"
            | "offset"
    )
}

/// Properties that change nothing in what is kept. Editors write them, and
/// a document that carries one is drawn without it.
fn is_inert(name: &str) -> bool {
    matches!(
        name,
        "class"
            | "role"
            | "focusable"
            | "version"
            | "baseProfile"
            | "lang"
            | "overflow"
            | "clip-rule"
            | "enable-background"
            | "color-interpolation"
            | "color-interpolation-filters"
            | "image-rendering"
            | "text-rendering"
            | "letter-spacing"
            | "word-spacing"
            | "dominant-baseline"
    ) || ["aria-", "data-", "font-", "text-", "-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Properties that change the picture when they have a value and nothing
/// when the value is `none`.
fn is_none_only(name: &str) -> bool {
    matches!(
        name,
        "stroke-dasharray"
            | "stroke-dashoffset"
            | "marker"
            | "marker-start"
            | "marker-mid"
            | "marker-end"
    )
}

// =========================================================
// The model
// =========================================================

/// A kept element: what is written out, and what the references and caps
/// are computed from.
struct Element {
    name: &'static str,
    /// Written in name order, each name once.
    attributes: BTreeMap<String, String>,
    /// The gradient ids that `fill` and `stroke` name.
    paint_ids: Vec<String>,
    /// The gradient id that `href` names.
    href_id: Option<String>,
    children: Vec<Element>,
}

/// What the walk counts across the document.
#[derive(Default)]
struct Counters {
    elements: u64,
    attribute_bytes: u64,
    geometry_tokens: u64,
    opacity_elements: u64,
}

fn is_reference_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

/// A `fill` or `stroke` value: any paint without `url(`, or exactly
/// `url(#id)`. A value that has `url(` in any other shape is refused,
/// whatever the spelling, so no reading of the value is left to usvg.
fn paint_reference(name: &str, value: &str) -> Result<Option<String>, Refusal> {
    let trimmed = value.trim();
    if !trimmed.to_ascii_lowercase().contains("url(") {
        return Ok(None);
    }
    trimmed
        .strip_prefix("url(#")
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|id| is_reference_id(id))
        .map(|id| Some(id.to_owned()))
        .ok_or_else(|| Refusal::Attribute(name.to_owned()))
}

/// The number of tokens in a `d` or `points` value: the commands and the
/// numbers, counted generously (a run that could be read as two numbers
/// counts as two). `None` for a character a path does not use.
fn geometry_tokens(value: &str, commands: bool) -> Option<u64> {
    let mut tokens = 0;
    let mut in_number = false;
    let mut seen_dot = false;
    let mut after_exponent = false;
    for character in value.chars() {
        let was_exponent = after_exponent;
        after_exponent = false;
        match character {
            '0'..='9' => {
                if !in_number {
                    tokens += 1;
                    in_number = true;
                    seen_dot = false;
                }
            }
            '.' => {
                if !in_number || seen_dot {
                    tokens += 1;
                }
                in_number = true;
                seen_dot = true;
            }
            '+' | '-' => {
                if !(in_number && was_exponent) {
                    tokens += 1;
                    in_number = true;
                    seen_dot = false;
                }
            }
            'e' | 'E' if in_number => after_exponent = true,
            ' ' | '\t' | '\n' | '\r' | ',' => in_number = false,
            'M' | 'L' | 'H' | 'V' | 'C' | 'S' | 'Q' | 'T' | 'A' | 'Z' | 'm' | 'l' | 'h' | 'v'
            | 'c' | 's' | 'q' | 't' | 'a' | 'z'
                if commands =>
            {
                tokens += 1;
                in_number = false;
            }
            _ => return None,
        }
    }
    Some(tokens)
}

/// Where a property comes from decides which refusal names it.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Attribute,
    Style,
}

impl Source {
    fn refuse(self, name: &str) -> Refusal {
        match self {
            Self::Attribute => Refusal::Attribute(name.to_owned()),
            Self::Style => Refusal::Style(name.to_owned()),
        }
    }
}

/// The attributes of one element while they are read.
struct Reading<'a> {
    element: &'a str,
    geometry_tokens: u64,
    attributes: BTreeMap<String, String>,
    href_id: Option<String>,
}

impl Reading<'_> {
    /// Takes one property, from an attribute or from a `style` declaration,
    /// applying the value rules. A property of the same name that was taken
    /// before is replaced.
    fn take(&mut self, name: &str, value: &str, source: Source) -> Result<(), Refusal> {
        if is_inert(name) {
            return Ok(());
        }
        if is_none_only(name) {
            return if value.trim() == "none" {
                Ok(())
            } else {
                Err(source.refuse(name))
            };
        }
        let kept = is_presentation(name)
            || (source == Source::Attribute
                && (is_structure_or_geometry(name) || name == "id" || name == "href"));
        if !kept {
            return Err(source.refuse(name));
        }
        match name {
            "fill" | "stroke" => {
                paint_reference(name, value)?;
            }
            // An id that no reference can name is not written.
            "id" if !is_gradient(self.element) || !is_reference_id(value) => return Ok(()),
            "href" => {
                if !is_gradient(self.element) {
                    return Err(source.refuse(name));
                }
                let id = value
                    .strip_prefix('#')
                    .filter(|id| is_reference_id(id))
                    .ok_or(Refusal::Reference("an href outside the grammar"))?;
                self.href_id = Some(id.to_owned());
            }
            "d" => {
                let tokens = geometry_tokens(value, true).ok_or_else(|| source.refuse(name))?;
                self.geometry_tokens += tokens;
            }
            "points" => {
                let tokens = geometry_tokens(value, false).ok_or_else(|| source.refuse(name))?;
                self.geometry_tokens += tokens;
            }
            _ => {}
        }
        if !matches!(name, "fill" | "stroke") && value.to_ascii_lowercase().contains("url(") {
            return Err(source.refuse(name));
        }
        self.attributes.insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    /// Reads the attributes of `node` and, after them, its `style`
    /// declarations, which win over an attribute of the same name.
    fn read(&mut self, node: Node) -> Result<(), Refusal> {
        let mut href_forms = 0;
        let mut style = None;
        for attribute in node.attributes() {
            match attribute.namespace() {
                None => {}
                Some(XLINK_NAMESPACE) if attribute.name() == "href" => {}
                // usvg reads the SVG, XLink and XML namespaces by local
                // name. Nothing from a namespace but XLink's `href` is
                // passed on.
                Some(_) => continue,
            }
            match attribute.name() {
                "style" if attribute.namespace().is_none() => style = Some(attribute.value()),
                "href" => {
                    href_forms += 1;
                    if href_forms > 1 {
                        return Err(Refusal::Attribute("href".to_owned()));
                    }
                    self.take("href", attribute.value(), Source::Attribute)?;
                }
                name => self.take(name, attribute.value(), Source::Attribute)?,
            }
        }
        // simplecss stops at the first declaration it cannot read, so a
        // list is converted as far as it parses.
        for declaration in DeclarationTokenizer::from(style.unwrap_or("")) {
            self.take(declaration.name, declaration.value, Source::Style)?;
        }
        Ok(())
    }
}

/// Builds the model of `node` and what is below it. `None` when the element
/// and its subtree are left out.
fn build(
    node: Node,
    depth: u32,
    opacity_chain: u32,
    counters: &mut Counters,
) -> Result<Option<Element>, Refusal> {
    if node.tag_name().namespace() != Some(SVG_NAMESPACE) {
        return Ok(None);
    }
    let name = node.tag_name().name();
    if is_dropped(name) {
        return Ok(None);
    }
    // Only the root may be an `svg` element.
    let kept = KEPT_ELEMENTS
        .iter()
        .copied()
        .find(|kept| *kept == name && (name != "svg" || depth == 1))
        .ok_or_else(|| Refusal::Element(name.to_owned()))?;

    counters.elements += 1;
    if counters.elements > MAX_ELEMENTS {
        return Err(Refusal::TooManyElements);
    }
    if depth > MAX_DEPTH {
        return Err(Refusal::TooDeep);
    }

    let mut reading = Reading {
        element: kept,
        geometry_tokens: 0,
        attributes: BTreeMap::new(),
        href_id: None,
    };
    reading.read(node)?;
    let Reading {
        geometry_tokens,
        attributes,
        href_id,
        ..
    } = reading;

    let mut paint_ids = Vec::new();
    for name in ["fill", "stroke"] {
        if let Some(value) = attributes.get(name) {
            paint_ids.extend(paint_reference(name, value)?);
        }
    }

    let mut opacity_chain = opacity_chain;
    if attributes
        .get("opacity")
        .is_some_and(|value| value.trim() != "1")
    {
        counters.opacity_elements += 1;
        opacity_chain += 1;
        if counters.opacity_elements > MAX_OPACITY_ELEMENTS || opacity_chain > MAX_OPACITY_CHAIN {
            return Err(Refusal::TooMuchOpacity);
        }
    }
    counters.geometry_tokens += geometry_tokens;
    if counters.geometry_tokens > MAX_GEOMETRY_TOKENS {
        return Err(Refusal::TooManyGeometryTokens);
    }
    counters.attribute_bytes += attributes
        .values()
        .map(|value| value.len() as u64)
        .sum::<u64>();
    if counters.attribute_bytes > MAX_ATTRIBUTE_BYTES {
        return Err(Refusal::TooManyBytes);
    }

    let mut children = Vec::new();
    for child in node.children().filter(Node::is_element) {
        if let Some(child) = build(child, depth + 1, opacity_chain, counters)? {
            children.push(child);
        }
    }
    Ok(Some(Element {
        name: kept,
        attributes,
        paint_ids,
        href_id,
        children,
    }))
}

// =========================================================
// References and cost, computed from the model
// =========================================================

/// The gradients of the model: for each id, the stops below it and the id
/// its `href` names.
struct Gradients<'a> {
    by_id: HashMap<&'a str, (u64, Option<&'a str>)>,
}

fn count_stops(element: &Element) -> u64 {
    element
        .children
        .iter()
        .map(|child| u64::from(child.name == "stop") + count_stops(child))
        .sum()
}

impl<'a> Gradients<'a> {
    fn collect(element: &'a Element, found: &mut Gradients<'a>) -> Result<(), Refusal> {
        if let Some(id) = element
            .attributes
            .get("id")
            .filter(|_| is_gradient(element.name))
        {
            let entry = (count_stops(element), element.href_id.as_deref());
            if found.by_id.insert(id, entry).is_some() {
                return Err(Refusal::DuplicateId);
            }
        }
        element
            .children
            .iter()
            .try_for_each(|child| Self::collect(child, found))
    }

    /// The stops a gradient resolves to: its own and those of every gradient
    /// along its `href` chain, at most [`MAX_HREF_LINKS`] links long.
    fn resolved_stops(&self, id: &str) -> Result<u64, Refusal> {
        let mut seen = HashSet::new();
        let mut stops = 0;
        let mut next = Some(id);
        let mut links = 0;
        while let Some(current) = next {
            if !seen.insert(current) {
                return Err(Refusal::Reference("an href chain that loops"));
            }
            let (own, href) = self
                .by_id
                .get(current)
                .ok_or(Refusal::Reference("an id that names no gradient"))?;
            stops += own;
            next = *href;
            if next.is_some() {
                links += 1;
                if links > MAX_HREF_LINKS {
                    return Err(Refusal::Reference("an href chain that is too long"));
                }
            }
        }
        Ok(stops)
    }
}

fn check_references(element: &Element, gradients: &Gradients) -> Result<(), Refusal> {
    for id in element.paint_ids.iter().chain(element.href_id.as_ref()) {
        gradients.resolved_stops(id)?;
    }
    element
        .children
        .iter()
        .try_for_each(|child| check_references(child, gradients))
}

fn count_shapes(element: &Element) -> u64 {
    u64::from(is_shape(element.name)) + element.children.iter().map(count_shapes).sum::<u64>()
}

// =========================================================
// Writing
// =========================================================

fn write_value(value: &str, out: &mut String) {
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            other => out.push(other),
        }
    }
}

fn write_element(element: &Element, root: bool, out: &mut String) {
    out.push('<');
    out.push_str(element.name);
    if root {
        out.push_str(" xmlns=\"");
        out.push_str(SVG_NAMESPACE);
        out.push('"');
    }
    for (name, value) in &element.attributes {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        write_value(value, out);
        out.push('"');
    }
    out.push('>');
    for child in &element.children {
        write_element(child, false, out);
    }
    out.push_str("</");
    out.push_str(element.name);
    out.push('>');
}

// =========================================================
// The entry point
// =========================================================

/// Rebuilds `document` from the allowlist (see the module text), or says
/// why it cannot be drawn.
pub(crate) fn sanitize(document: &Document) -> Result<String, Refusal> {
    let root = document.root_element();
    if root.tag_name().namespace() != Some(SVG_NAMESPACE) || root.tag_name().name() != "svg" {
        return Err(Refusal::NotSvg);
    }
    let mut counters = Counters::default();
    let model = build(root, 1, 0, &mut counters)?.ok_or(Refusal::NotSvg)?;

    let mut gradients = Gradients {
        by_id: HashMap::new(),
    };
    Gradients::collect(&model, &mut gradients)?;
    check_references(&model, &gradients)?;
    let mut largest = 0;
    for id in gradients.by_id.keys() {
        let stops = gradients.resolved_stops(id)?;
        if stops > MAX_STOPS {
            return Err(Refusal::TooManyStops);
        }
        largest = largest.max(stops);
    }
    if count_shapes(&model) * 2 * largest > MAX_PAINT_COST {
        return Err(Refusal::PaintCost);
    }

    let mut text = String::new();
    write_element(&model, true, &mut text);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">{body}</svg>"#)
    }

    /// The document `text` rebuilt, or the reason it is refused.
    fn run(text: &str) -> Result<String, Refusal> {
        let document = Document::parse(text).expect("the fixture is XML");
        sanitize(&document)
    }

    fn refusal(body: &str) -> Option<Refusal> {
        run(&svg(body)).err()
    }

    const RECT: &str = r##"<rect width="16" height="16"/>"##;

    fn gradient(id: &str, stops: usize, href: Option<&str>) -> String {
        let href = href.map_or(String::new(), |target| format!(r##" href="#{target}""##));
        format!(
            r##"<linearGradient id="{id}"{href}>{}</linearGradient>"##,
            r##"<stop offset="0"/>"##.repeat(stops)
        )
    }

    // ---------------------------------------------------------
    // Elements
    // ---------------------------------------------------------

    #[test]
    fn every_element_outside_the_list_is_refused_by_name() {
        for name in [
            "use",
            "symbol",
            "mask",
            "clipPath",
            "pattern",
            "filter",
            "marker",
            "image",
            "text",
            "tspan",
            "textPath",
            "foreignObject",
            "switch",
            "style",
            "a",
            "animate",
            "set",
            "script",
            "view",
            "unknown",
        ] {
            assert_eq!(
                refusal(&format!("<{name}/>{RECT}")),
                Some(Refusal::Element(name.to_owned())),
                "{name}"
            );
        }
    }

    #[test]
    fn an_svg_element_below_the_root_is_refused() {
        assert_eq!(refusal("<svg/>"), Some(Refusal::Element("svg".to_owned())));
    }

    #[test]
    fn a_root_that_is_no_svg_element_is_refused() {
        for text in [
            r#"<svg width="16"/>"#,
            r#"<html xmlns="http://www.w3.org/2000/svg"/>"#,
            r#"<svg xmlns="urn:other"/>"#,
        ] {
            assert_eq!(run(text), Err(Refusal::NotSvg), "{text}");
        }
    }

    #[test]
    fn title_desc_metadata_and_foreign_elements_are_left_out_with_their_content() {
        let body = format!(
            r##"<title>a</title><desc>b</desc><metadata><rdf:RDF xmlns:rdf="urn:rdf"/><use/></metadata><x:view xmlns:x="urn:x"><mask/></x:view><g xmlns=""><use/></g>{RECT}"##
        );
        let clean = run(&svg(&body)).expect("allowed");
        assert_eq!(
            clean,
            r#"<svg xmlns="http://www.w3.org/2000/svg" height="16" width="16"><rect height="16" width="16"></rect></svg>"#
        );
    }

    // ---------------------------------------------------------
    // Attributes
    // ---------------------------------------------------------

    #[test]
    fn every_attribute_that_changes_the_picture_and_is_not_listed_is_refused() {
        for name in [
            "mask",
            "clip-path",
            "filter",
            "mix-blend-mode",
            "isolation",
            "paint-order",
            "vector-effect",
            "systemLanguage",
            "requiredFeatures",
            "transform-origin",
        ] {
            assert_eq!(
                refusal(&format!(r#"<rect {name}="x"/>"#)),
                Some(Refusal::Attribute(name.to_owned())),
                "{name}"
            );
        }
    }

    #[test]
    fn dash_and_marker_properties_pass_only_as_none() {
        for name in [
            "stroke-dasharray",
            "stroke-dashoffset",
            "marker",
            "marker-start",
            "marker-mid",
            "marker-end",
        ] {
            assert_eq!(
                refusal(&format!(r#"<rect {name}="none"/>"#)),
                None,
                "{name}"
            );
            assert_eq!(
                refusal(&format!(r#"<rect {name}="2 2"/>"#)),
                Some(Refusal::Attribute(name.to_owned())),
                "{name}"
            );
        }
    }

    #[test]
    fn inert_attributes_are_dropped() {
        let clean = run(&svg(
            r##"<rect class="a" role="img" focusable="false" aria-label="x" data-name="y" clip-rule="evenodd" enable-background="new" overflow="visible" font-family="x" text-anchor="y" xml:space="preserve" width="1"/>"##,
        ))
        .expect("allowed");
        assert!(clean.contains(r#"<rect width="1"></rect>"#), "{clean}");
    }

    #[test]
    fn attributes_in_a_namespace_are_dropped_except_xlink_href() {
        let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg" xmlns:x="urn:x" xmlns:xlink="http://www.w3.org/1999/xlink"><linearGradient id="g" xlink:href="#h"><stop x:fill="red" s:fill="red"/></linearGradient><linearGradient id="h"><stop/></linearGradient></svg>"##;
        let clean = run(text).expect("allowed");
        assert!(clean.contains(r##"href="#h""##), "{clean}");
        assert!(!clean.contains("fill"), "{clean}");
    }

    #[test]
    fn both_href_forms_on_one_gradient_are_refused() {
        let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><linearGradient id="g" href="#h" xlink:href="#h"/><linearGradient id="h"/></svg>"##;
        assert_eq!(run(text), Err(Refusal::Attribute("href".to_owned())));
    }

    #[test]
    fn an_href_on_anything_but_a_gradient_is_refused() {
        assert_eq!(
            refusal(r##"<path href="#g"/>"##),
            Some(Refusal::Attribute("href".to_owned()))
        );
    }

    #[test]
    fn an_id_is_written_for_gradients_only() {
        let clean = run(&svg(&format!(
            r##"<g id="a"/>{}<rect id="b" fill="url(#g)"/>"##,
            gradient("g", 1, None)
        )))
        .expect("allowed");
        assert!(!clean.contains(r#"id="a""#) && !clean.contains(r#"id="b""#));
        assert!(clean.contains(r#"id="g""#));
    }

    #[test]
    fn a_value_is_escaped_where_it_is_written() {
        let clean = run(&svg(r#"<rect transform="a&amp;b&lt;c&quot;d&#10;e"/>"#)).expect("allowed");
        assert!(
            clean.contains(r#"transform="a&amp;b&lt;c&quot;d&#10;e""#),
            "{clean}"
        );
        Document::parse(&clean).expect("the output is XML");
    }

    // ---------------------------------------------------------
    // Style attribute
    // ---------------------------------------------------------

    #[test]
    fn a_style_attribute_becomes_attributes() {
        let clean = run(&svg(
            r##"<rect style="fill:#fff; stroke:red;stroke-dasharray:none;-inkscape-stroke:none;font-size:3px" fill="#000" width="1"/>"##,
        ))
        .expect("allowed");
        assert!(
            clean.contains(r##"<rect fill="#fff" stroke="red" width="1"></rect>"##),
            "{clean}"
        );
        assert!(!clean.contains("style"), "{clean}");
    }

    #[test]
    fn a_style_property_outside_the_list_is_refused() {
        for name in ["mask", "clip-path", "filter", "d", "transform", "href"] {
            assert_eq!(
                refusal(&format!(r#"<rect style="{name}:x"/>"#)),
                Some(Refusal::Style(name.to_owned())),
                "{name}"
            );
        }
    }

    #[test]
    fn a_declaration_after_one_that_cannot_be_read_is_not_converted() {
        let clean = run(&svg(
            r##"<rect style="fill:red; 1x; stroke:url(#a)" width="1"/>"##,
        ))
        .expect("allowed");
        assert!(clean.contains(r#"fill="red""#), "{clean}");
        assert!(
            !clean.contains("stroke") && !clean.contains("url"),
            "{clean}"
        );
    }

    #[test]
    fn a_style_url_follows_the_rules_of_an_attribute() {
        let with = |paint: &str| {
            refusal(&format!(
                r##"{}<rect style="fill:{paint}"/>"##,
                gradient("g", 1, None)
            ))
        };
        assert_eq!(with("url(#g)"), None);
        assert_eq!(
            with("url('#g')"),
            Some(Refusal::Attribute("fill".to_owned()))
        );
    }

    // ---------------------------------------------------------
    // References
    // ---------------------------------------------------------

    #[test]
    fn a_paint_names_a_gradient_in_the_strict_grammar_only() {
        let with = |paint: &str, name: &str| {
            refusal(&format!(
                r##"{}<rect {name}="{}"/>"##,
                gradient("g", 1, None),
                paint.replace('"', "&quot;")
            ))
        };
        for name in ["fill", "stroke"] {
            assert_eq!(with("url(#g)", name), None, "{name}");
            assert_eq!(with(" url(#g) ", name), None, "{name}");
            assert_eq!(with("red", name), None, "{name}");
            for bad in [
                "url('#g')",
                "url(\"#g\")",
                "url( #g )",
                "url(#g) red",
                "URL(#g)",
                "url(#g)x",
                "url(#g",
                "red url(#g)",
                "url(g)",
                "url(#)",
                "url(#g)url(#g)",
            ] {
                assert_eq!(
                    with(bad, name),
                    Some(Refusal::Attribute(name.to_owned())),
                    "{name} {bad}"
                );
            }
        }
    }

    #[test]
    fn a_paint_naming_no_gradient_is_refused() {
        assert_eq!(
            refusal(r##"<rect id="r" fill="url(#r)"/>"##),
            Some(Refusal::Reference("an id that names no gradient"))
        );
        assert_eq!(
            refusal(r##"<rect fill="url(#missing)"/>"##),
            Some(Refusal::Reference("an id that names no gradient"))
        );
    }

    #[test]
    fn a_url_in_any_other_attribute_is_refused() {
        assert_eq!(
            refusal(r##"<rect stop-color="url(#g)"/>"##),
            Some(Refusal::Attribute("stop-color".to_owned()))
        );
    }

    #[test]
    fn a_gradient_in_a_left_out_subtree_does_not_exist() {
        for wrapper in [
            ("<metadata>", "</metadata>"),
            ("<title>", "</title>"),
            (r#"<x:g xmlns:x="urn:x">"#, "</x:g>"),
            (r#"<g xmlns="">"#, "</g>"),
        ] {
            let body = format!(
                r##"{}{}{}<rect fill="url(#g)"/>"##,
                wrapper.0,
                gradient("g", 1, None),
                wrapper.1
            );
            assert_eq!(
                refusal(&body),
                Some(Refusal::Reference("an id that names no gradient")),
                "{}",
                wrapper.0
            );
        }
    }

    #[test]
    fn a_gradient_id_may_not_repeat() {
        let body = format!("{}{}", gradient("g", 1, None), gradient("g", 1, None));
        assert_eq!(refusal(&body), Some(Refusal::DuplicateId));
    }

    #[test]
    fn an_href_is_exactly_a_hash_and_an_id() {
        for href in [" #h", "#h ", "# h", "h", "#", "url(#h)"] {
            let body = format!(
                r##"<linearGradient id="g" href="{href}"/>{}"##,
                gradient("h", 1, None)
            );
            assert_eq!(
                refusal(&body),
                Some(Refusal::Reference("an href outside the grammar")),
                "{href:?}"
            );
        }
    }

    /// `links` links between `links + 1` gradients, all of one stop.
    fn chain(links: usize) -> String {
        let mut body = String::new();
        for index in 0..=links {
            let next = (index < links).then(|| format!("g{}", index + 1));
            body.push_str(&gradient(&format!("g{index}"), 1, next.as_deref()));
        }
        body.push_str(r##"<rect fill="url(#g0)"/>"##);
        body
    }

    #[test]
    fn a_gradient_chain_has_at_most_8_links() {
        assert_eq!(refusal(&chain(8)), None, "9 gradients, 8 links");
        assert_eq!(
            refusal(&chain(9)),
            Some(Refusal::Reference("an href chain that is too long")),
            "10 gradients, 9 links"
        );
    }

    #[test]
    fn a_gradient_chain_may_not_loop() {
        let body = format!(
            "{}{}{}",
            gradient("a", 1, Some("b")),
            gradient("b", 1, Some("a")),
            r##"<rect fill="url(#a)"/>"##
        );
        assert_eq!(
            refusal(&body),
            Some(Refusal::Reference("an href chain that loops"))
        );
    }

    // ---------------------------------------------------------
    // Caps, at their edges
    // ---------------------------------------------------------

    fn bare(body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{body}</svg>"#)
    }

    #[test]
    fn the_svg_element_and_4999_others_are_the_most() {
        assert!(run(&bare(&"<g/>".repeat(4_999))).is_ok());
        assert_eq!(
            run(&bare(&"<g/>".repeat(5_000))),
            Err(Refusal::TooManyElements)
        );
    }

    #[test]
    fn a_left_out_subtree_costs_no_element() {
        assert!(
            run(&bare(&format!(
                "<metadata>{}</metadata>",
                "<g/>".repeat(6_000)
            )))
            .is_ok()
        );
    }

    #[test]
    fn the_attribute_values_may_hold_a_mebibyte() {
        let padded = |bytes: usize| bare(&format!(r#"<g transform="{}"/>"#, " ".repeat(bytes)));
        assert!(run(&padded(1024 * 1024)).is_ok());
        assert_eq!(run(&padded(1024 * 1024 + 1)), Err(Refusal::TooManyBytes));
    }

    #[test]
    fn the_svg_element_and_63_groups_are_the_deepest() {
        let nested = |groups: usize| {
            bare(&format!(
                "{}{}",
                "<g>".repeat(groups),
                "</g>".repeat(groups)
            ))
        };
        assert!(run(&nested(63)).is_ok(), "64 levels");
        assert_eq!(run(&nested(64)), Err(Refusal::TooDeep), "65 levels");
    }

    #[test]
    fn at_most_64_stops_resolve_for_a_gradient() {
        assert_eq!(refusal(&gradient("g", 64, None)), None);
        assert_eq!(
            refusal(&gradient("g", 65, None)),
            Some(Refusal::TooManyStops)
        );
        let chained = format!(
            "{}{}",
            gradient("a", 32, Some("b")),
            gradient("b", 33, None)
        );
        assert_eq!(refusal(&chained), Some(Refusal::TooManyStops));
        let chained = format!(
            "{}{}",
            gradient("a", 32, Some("b")),
            gradient("b", 32, None)
        );
        assert_eq!(refusal(&chained), None);
    }

    #[test]
    fn shapes_times_two_times_the_stops_may_come_to_65536() {
        let shapes = |count: usize| {
            format!(
                "{}{}",
                gradient("g", 64, None),
                r##"<rect fill="url(#g)"/>"##.repeat(count)
            )
        };
        assert_eq!(refusal(&shapes(512)), None);
        assert_eq!(refusal(&shapes(513)), Some(Refusal::PaintCost));
        // Shapes in defs count, and a gradient nobody uses counts.
        let hidden = format!(
            "{}<defs>{}</defs>",
            gradient("g", 64, None),
            "<rect/>".repeat(513)
        );
        assert_eq!(refusal(&hidden), Some(Refusal::PaintCost));
    }

    #[test]
    fn at_most_256_elements_have_an_opacity() {
        let faded = |count: usize, value: &str| {
            refusal(&format!(r#"<g opacity="{value}"/>"#).repeat(count))
        };
        assert_eq!(faded(256, "0.5"), None);
        assert_eq!(faded(257, "0.5"), Some(Refusal::TooMuchOpacity));
        assert_eq!(faded(300, "1"), None, "an opacity of 1 costs nothing");
        assert_eq!(
            faded(257, "1.0"),
            Some(Refusal::TooMuchOpacity),
            "counted as written"
        );
    }

    #[test]
    fn at_most_8_opacities_nest() {
        let nested = |depth: usize| {
            refusal(&format!(
                "{}{}",
                r#"<g opacity="0.9">"#.repeat(depth),
                "</g>".repeat(depth)
            ))
        };
        assert_eq!(nested(8), None);
        assert_eq!(nested(9), Some(Refusal::TooMuchOpacity));
    }

    #[test]
    fn path_tokens_are_counted_generously() {
        assert_eq!(geometry_tokens("M0 0L1 1", true), Some(6));
        assert_eq!(geometry_tokens("M0,0 L1,1z", true), Some(7));
        assert_eq!(geometry_tokens("1-2", false), Some(2));
        assert_eq!(geometry_tokens("1.5.5", false), Some(2));
        assert_eq!(geometry_tokens("1e-5 2E+3", false), Some(2));
        assert_eq!(geometry_tokens("a.5.5.5 00.5.5", true), Some(6));
        assert_eq!(geometry_tokens("M0 0X", true), None);
        assert_eq!(geometry_tokens("L1 1", false), None);
        assert_eq!(geometry_tokens("e1", true), None);
    }

    #[test]
    fn at_most_16384_geometry_tokens_in_all() {
        let path = |tokens: usize| refusal(&format!(r#"<path d="M{}"/>"#, " 1".repeat(tokens - 1)));
        assert_eq!(path(16_384), None);
        assert_eq!(path(16_385), Some(Refusal::TooManyGeometryTokens));
        let split = format!(
            r#"<path d="M{}"/><polygon points="{}"/>"#,
            " 1".repeat(8_191),
            "1 ".repeat(8_193)
        );
        assert_eq!(refusal(&split), Some(Refusal::TooManyGeometryTokens));
        assert_eq!(
            refusal(r#"<path d="M0 0 X"/>"#),
            Some(Refusal::Attribute("d".to_owned()))
        );
        assert_eq!(
            refusal(r#"<polygon points="1 1 L"/>"#),
            Some(Refusal::Attribute("points".to_owned()))
        );
    }

    #[test]
    fn a_bounded_document_deeper_than_the_stack_allows_is_still_refused_not_overflowed() {
        let nested = bare(&format!("{}{}", "<g>".repeat(1000), "</g>".repeat(1000)));
        assert_eq!(run(&nested), Err(Refusal::TooDeep));
    }
}
