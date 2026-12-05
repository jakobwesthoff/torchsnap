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

/// The side the pictures are rendered at, at most (`image.rs` clamps to it).
const MAX_RENDER_SIDE: f64 = 512.0;

/// The farthest a point may lie from the origin on the rendered picture, in
/// pixels. tiny-skia's stroker works in f32 and subdivides until a curve is
/// within a quarter of a pixel; once the coordinates are millions of pixels
/// wide it stops converging. Measured with 2700 random cubics stroked as wide
/// as they are long on a 24 unit view box: 2e6 pixels took 0.7 s, 4.3e6
/// took 5.6 s, 8.6e6 took more than 15 s and 2e7 more than 300 s.
const DEVICE_BOUND: f64 = 500_000.0;

/// The largest number of user units in any value, whatever the view box.
/// kurbo splits an arc into (1.1163 r / 0.1)^(1/6) cubics per turn at least
/// four: at 1e5 that is 11, so a bound keeps the arcs of circles, ellipses,
/// rounded rectangles and `A` commands small.
const MAX_USER_UNITS: f64 = 100_000.0;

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
    /// A number past the bound of its place, or a value of a numeric
    /// attribute that is not numbers. Carries the attribute's name.
    Number(String),
    /// A reference that names no gradient of the document, spells itself
    /// outside the grammar, or makes a gradient chain too long or circular.
    Reference(&'static str),
    DuplicateId,
    TooManyElements,
    TooLarge {
        limit: u64,
    },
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
            Self::Number(name) => write!(formatter, "'{name}' has a number out of bounds"),
            Self::Reference(reason) => write!(formatter, "a reference is refused: {reason}"),
            Self::DuplicateId => formatter.write_str("two gradients share an id"),
            Self::TooManyElements => formatter.write_str("it has too many elements"),
            Self::TooLarge { .. } => formatter.write_str("its attribute values are too long"),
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
            | "preserveAspectRatio"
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
// Numbers
// =========================================================

/// The size of the root's view, which sets how far from the origin the
/// picture may reach.
#[derive(Clone, Copy)]
struct View {
    smaller: f64,
    larger: f64,
}

impl View {
    /// The largest number of user units a value may have in the root's space:
    /// [`DEVICE_BOUND`] pixels at the scale the picture is rendered with, and
    /// never more than [`MAX_USER_UNITS`].
    fn limit(self) -> f64 {
        (DEVICE_BOUND * self.smaller / MAX_RENDER_SIDE).min(MAX_USER_UNITS)
    }
}

/// How far the user space of an element is scaled and shifted against the
/// root's, as upper bounds: a point at `x` of the element lies at most
/// `scale * x + offset` from the origin of the root's space.
#[derive(Clone, Copy)]
struct Space {
    scale: f64,
    offset: f64,
}

impl Space {
    const ROOT: Self = Self {
        scale: 1.0,
        offset: 0.0,
    };

    /// The largest number a value may have in this space.
    fn limit(self, view: View) -> f64 {
        (view.limit() - self.offset) / self.scale
    }
}

/// Calls `visit` with every number in `value` and the letters or `%` that
/// follow it directly (only when `units` is set; path data has none).
/// `false` when `visit` says so. Anything that is not part of a number is
/// skipped: separators, command letters, function names, parentheses.
fn for_each_number(value: &str, units: bool, mut visit: impl FnMut(f64, &str) -> bool) -> bool {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let mut end = index;
        if matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }
        let integer_start = end;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        let integer_digits = end - integer_start;
        let mut fraction_digits = 0;
        if bytes.get(end) == Some(&b'.') {
            let fraction_start = end + 1;
            let mut fraction_end = fraction_start;
            while bytes.get(fraction_end).is_some_and(u8::is_ascii_digit) {
                fraction_end += 1;
            }
            fraction_digits = fraction_end - fraction_start;
            if integer_digits > 0 || fraction_digits > 0 {
                end = fraction_end;
            }
        }
        if integer_digits == 0 && fraction_digits == 0 {
            index = start + 1;
            continue;
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let mut exponent_end = end + 1;
            if matches!(bytes.get(exponent_end), Some(b'+' | b'-')) {
                exponent_end += 1;
            }
            let digits_start = exponent_end;
            while bytes.get(exponent_end).is_some_and(u8::is_ascii_digit) {
                exponent_end += 1;
            }
            if exponent_end > digits_start {
                end = exponent_end;
            }
        }
        // Only ASCII bytes were consumed, so the slices are on boundaries.
        let Ok(number) = value[start..end].parse::<f64>() else {
            return false;
        };
        let mut unit_end = end;
        if units {
            while bytes
                .get(unit_end)
                .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'%')
            {
                unit_end += 1;
            }
        }
        if !visit(number, &value[end..unit_end]) {
            return false;
        }
        index = unit_end;
    }
    true
}

/// How many user units one of `unit` is, rounded up. The font size is the
/// 12 that usvg starts from, as `font-size` is not kept. A percentage is of
/// the larger side of the view.
fn unit_factor(unit: &str, view: View) -> Option<f64> {
    Some(match unit {
        "" | "px" => 1.0,
        "em" => 12.0,
        "ex" => 6.0,
        "in" => 96.0,
        "cm" => 38.0,
        "mm" => 3.8,
        "pt" => 1.4,
        "pc" => 16.0,
        "%" => view.larger / 100.0,
        _ => return None,
    })
}

/// Checks that every number of `value` is at most `limit` user units, and
/// for path data (`sum`) that all of them together are: relative commands
/// add up. Anything else in a value of a numeric attribute that is not a
/// number refuses it if the unit is unknown.
fn check_numbers(
    name: &str,
    value: &str,
    units: bool,
    sum: bool,
    limit: f64,
    view: View,
) -> Result<(), Refusal> {
    let mut total = 0.0;
    let ok = for_each_number(value, units, |number, unit| {
        let Some(factor) = unit_factor(unit, view) else {
            return false;
        };
        let size = number.abs() * factor;
        total += size;
        size <= limit && (!sum || total <= limit)
    });
    if ok {
        Ok(())
    } else {
        Err(Refusal::Number(name.to_owned()))
    }
}

/// What a `transform` does to the space below it, as upper bounds: how much
/// it scales and how far it shifts, in the parent's units. Only `translate`,
/// `scale`, `rotate` and `matrix` pass, with the number of arguments they
/// take: a skew has no bound on its scale.
fn transform_effect(name: &str, value: &str, limit: f64) -> Result<(f64, f64), Refusal> {
    let refuse = || Refusal::Number(name.to_owned());
    let mut scale: f64 = 1.0;
    let mut shift = 0.0;
    let mut rest = value.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    while !rest.is_empty() {
        let function_end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .ok_or_else(refuse)?;
        let function = &rest[..function_end];
        let after = rest[function_end..].trim_start();
        let arguments = after.strip_prefix('(').ok_or_else(refuse)?;
        let close = arguments.find(')').ok_or_else(refuse)?;
        let argument_text = &arguments[..close];
        if !argument_text.chars().all(|c| {
            c.is_ascii_digit()
                || matches!(c, '+' | '-' | '.' | 'e' | 'E' | ',')
                || c.is_ascii_whitespace()
        }) {
            return Err(refuse());
        }
        let mut numbers = Vec::new();
        let finite = for_each_number(argument_text, false, |number, _| {
            numbers.push(number);
            numbers.len() <= 6 && number.abs() <= limit
        });
        if !finite {
            return Err(refuse());
        }
        match (function, numbers.as_slice()) {
            ("translate", [x]) => shift += x.abs(),
            ("translate", [x, y]) => shift += x.abs() + y.abs(),
            ("scale", [s]) => scale *= s.abs().max(1.0),
            ("scale", [x, y]) => scale *= x.abs().max(y.abs()).max(1.0),
            ("rotate", [_]) => {}
            ("rotate", [_, x, y]) => shift += 2.0 * (x.abs() + y.abs()),
            ("matrix", [a, b, c, d, e, f]) => {
                scale *= (2.0 * a.abs().max(b.abs()).max(c.abs()).max(d.abs())).max(1.0);
                shift += e.abs() + f.abs();
            }
            _ => return Err(refuse()),
        }
        rest = arguments[close + 1..]
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }
    // A shift is applied in the space of the functions that come after it,
    // so it is counted at the scale of the whole list.
    Ok((scale, shift * scale))
}

/// The box the root is rebuilt with. usvg takes the scale of the picture from
/// the size of the root and its view box, and falls back to other values
/// when it cannot read one of them, so the rebuilt root states both, in the
/// plainest form, and nothing else.
#[derive(Clone, Copy)]
struct RootBox {
    min_x: f64,
    min_y: f64,
    width: f64,
    height: f64,
}

impl RootBox {
    fn view(self) -> View {
        View {
            smaller: self.width.min(self.height),
            larger: self.width.max(self.height),
        }
    }

    fn view_box(self) -> String {
        format!(
            "{} {} {} {}",
            self.min_x, self.min_y, self.width, self.height
        )
    }
}

/// A plain number: sign, digits, a point, an exponent, nothing else.
fn plain_number(text: &str) -> Option<f64> {
    if text.is_empty()
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))
    {
        return None;
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite())
}

/// The box of the root: a `viewBox` of exactly four plain numbers, else the
/// `width` and `height` as plain numbers or `px` lengths. Anything else
/// refuses the document.
fn root_box(root: Node) -> Result<RootBox, Refusal> {
    let refuse = |name: &str| Refusal::Attribute(name.to_owned());
    let found = if let Some(view_box) = root.attribute("viewBox") {
        let tokens: Vec<&str> = view_box
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|token| !token.is_empty())
            .collect();
        let numbers: Vec<f64> = tokens
            .iter()
            .filter_map(|token| plain_number(token))
            .collect();
        match numbers.as_slice() {
            [min_x, min_y, width, height] if tokens.len() == 4 => RootBox {
                min_x: *min_x,
                min_y: *min_y,
                width: *width,
                height: *height,
            },
            _ => return Err(refuse("viewBox")),
        }
    } else {
        let side = |name: &str| {
            let value = root.attribute(name)?.trim();
            plain_number(value.strip_suffix("px").unwrap_or(value))
        };
        RootBox {
            min_x: 0.0,
            min_y: 0.0,
            width: side("width").ok_or_else(|| refuse("width"))?,
            height: side("height").ok_or_else(|| refuse("height"))?,
        }
    };
    if found.width.min(found.height) >= MIN_VIEW_SIDE {
        Ok(found)
    } else {
        Err(refuse("viewBox"))
    }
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

/// What an element passes to the elements below it through inheritance and
/// that has to be bounded where it is used: a stroke width given on a group
/// is applied in the space of each shape below, which a transform may have
/// scaled.
#[derive(Clone, Copy)]
struct Inherited {
    /// The stroke width in user units, of the element that set it. The
    /// initial value is 1.
    stroke_width: f64,
}

/// The smallest side a root box may have. The picture is scaled by 512 over
/// the smaller side, which has to stay a number the renderer can multiply
/// with.
const MIN_VIEW_SIDE: f64 = 1e-6;

/// The largest `stroke-miterlimit`; usvg's default is 4. The spike of a
/// miter join is up to the limit times the stroke width.
const MAX_MITER_LIMIT: f64 = 10.0;

/// Builds the model of `node` and what is below it. `None` when the element
/// and its subtree are left out.
fn build(
    node: Node,
    depth: u32,
    opacity_chain: u32,
    space: Space,
    inherited: Inherited,
    root: RootBox,
    counters: &mut Counters,
) -> Result<Option<Element>, Refusal> {
    let view = root.view();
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
        mut attributes,
        href_id,
        ..
    } = reading;
    if depth == 1 {
        attributes.insert("viewBox".to_owned(), root.view_box());
        attributes.insert("width".to_owned(), root.width.to_string());
        attributes.insert("height".to_owned(), root.height.to_string());
    }

    // The element's own values live in the space its `transform` makes; the
    // transform itself is written in the space above.
    let mut inner = space;
    if let Some(value) = attributes.get("transform") {
        let (scale, shift) = transform_effect("transform", value, space.limit(view))?;
        inner = Space {
            scale: space.scale * scale,
            offset: space.offset + space.scale * shift,
        };
    }
    if let Some(value) = attributes.get("gradientTransform") {
        transform_effect("gradientTransform", value, space.limit(view))?;
    }
    let limit = inner.limit(view);
    if !limit.is_finite() || limit <= 0.0 {
        return Err(Refusal::Number("transform".to_owned()));
    }
    let mut stroke_width = inherited.stroke_width;
    if let Some(value) = attributes
        .get("stroke-width")
        .filter(|value| value.trim() != "inherit")
    {
        let mut widest: Option<f64> = None;
        for_each_number(value, true, |number, unit| {
            let size = number.abs() * unit_factor(unit, view).unwrap_or(1.0);
            widest = Some(widest.map_or(size, |known| known.max(size)));
            true
        });
        // usvg reads a value it cannot make a length of as 1, it does not
        // look at the elements above.
        stroke_width = widest.unwrap_or(1.0);
    }
    if is_shape(kept) && stroke_width > limit {
        return Err(Refusal::Number("stroke-width".to_owned()));
    }
    if attributes
        .get("stroke-miterlimit")
        .is_some_and(|value| !for_each_number(value, false, |n, _| n.abs() <= MAX_MITER_LIMIT))
    {
        return Err(Refusal::Number("stroke-miterlimit".to_owned()));
    }
    for (name, value) in &attributes {
        match name.as_str() {
            "d" | "points" => check_numbers(name, value, false, true, limit, view)?,
            "viewBox" => check_numbers(name, value, false, false, limit, view)?,
            "width" | "height" | "x" | "y" | "x1" | "y1" | "x2" | "y2" | "cx" | "cy" | "r"
            | "rx" | "ry" | "fx" | "fy" | "fr" | "offset" | "stroke-width" => {
                check_numbers(name, value, true, false, limit, view)?
            }
            _ => {}
        }
    }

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
        return Err(Refusal::TooLarge {
            limit: MAX_ATTRIBUTE_BYTES,
        });
    }

    let mut children = Vec::new();
    for child in node.children().filter(Node::is_element) {
        let below = Inherited { stroke_width };
        if let Some(child) = build(
            child,
            depth + 1,
            opacity_chain,
            inner,
            below,
            root,
            counters,
        )? {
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
    let root_box = root_box(root)?;
    let model = build(
        root,
        1,
        0,
        Space::ROOT,
        Inherited { stroke_width: 1.0 },
        root_box,
        &mut counters,
    )?
    .ok_or(Refusal::NotSvg)?;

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
#[path = "svg_policy_tests.rs"]
mod tests;
