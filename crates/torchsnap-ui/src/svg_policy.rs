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
const RENDER_SIDE: f64 = 512.0;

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
const USER_BOUND: f64 = 100_000.0;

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
            Self::Number(name) => write!(formatter, "'{name}' has a number out of bounds"),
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
    /// never more than [`USER_BOUND`].
    fn limit(self) -> f64 {
        (DEVICE_BOUND * self.smaller / RENDER_SIDE).min(USER_BOUND)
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
        return Err(Refusal::TooManyBytes);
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
            r#"<svg xmlns="http://www.w3.org/2000/svg" height="16" viewBox="0 0 16 16" width="16"><rect height="16" width="16"></rect></svg>"#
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
        let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg" xmlns:x="urn:x" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1"><linearGradient id="g" xlink:href="#h"><stop x:fill="red" s:fill="red"/></linearGradient><linearGradient id="h"><stop/></linearGradient></svg>"##;
        let clean = run(text).expect("allowed");
        assert!(clean.contains(r##"href="#h""##), "{clean}");
        assert!(!clean.contains("fill"), "{clean}");
    }

    #[test]
    fn both_href_forms_on_one_gradient_are_refused() {
        let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1"><linearGradient id="g" href="#h" xlink:href="#h"/><linearGradient id="h"/></svg>"##;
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

    /// The value of the `display` attribute of the first `rect` of `clean`.
    fn display_of(clean: &str) -> String {
        Document::parse(clean)
            .expect("the output is XML")
            .descendants()
            .find(|node| node.has_tag_name("rect"))
            .and_then(|rect| rect.attribute("display").map(str::to_owned))
            .expect("the rect keeps its display")
    }

    #[test]
    fn a_value_is_escaped_where_it_is_written_and_reads_back_unchanged() {
        let from_attribute = run(&svg(
            r#"<rect display="a&#13;b&#9;c&#10;d &quot;&amp;&lt;e"/>"#,
        ))
        .expect("allowed");
        assert_eq!(display_of(&from_attribute), "a\rb\tc\nd \"&<e");
        // simplecss reads a value up to the first character it takes for
        // markup (a quote, `&`, `;`), so the style test keeps to controls.
        let from_style =
            run(&svg(r#"<rect style="display:a&#13;b&#9;c&#10;d"/>"#)).expect("allowed");
        assert_eq!(display_of(&from_style), "a\rb\tc\nd");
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
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{body}</svg>"#)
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
        // The rebuilt root carries a view box of 11 bytes and a width and a
        // height of 3 each.
        assert!(run(&padded(1024 * 1024 - 17)).is_ok());
        assert_eq!(run(&padded(1024 * 1024 - 16)), Err(Refusal::TooManyBytes));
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
        let path = |tokens: usize| refusal(&format!(r#"<path d="M{}"/>"#, " 0".repeat(tokens - 1)));
        assert_eq!(path(16_384), None);
        assert_eq!(path(16_385), Some(Refusal::TooManyGeometryTokens));
        let split = format!(
            r#"<path d="M{}"/><polygon points="{}"/>"#,
            " 0".repeat(8_191),
            "0 ".repeat(8_193)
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

    // ---------------------------------------------------------
    // Numbers
    // ---------------------------------------------------------

    fn numbers(value: &str, units: bool) -> Vec<(f64, String)> {
        let mut found = Vec::new();
        assert!(for_each_number(value, units, |number, unit| {
            found.push((number, unit.to_owned()));
            true
        }));
        found
    }

    #[test]
    fn numbers_are_read_as_svg_writes_them() {
        let plain = |values: &[f64]| {
            values
                .iter()
                .map(|v| (*v, String::new()))
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers("1 2,3", false), plain(&[1.0, 2.0, 3.0]));
        assert_eq!(numbers("-.5+2.-3", false), plain(&[-0.5, 2.0, -3.0]));
        assert_eq!(numbers("1.5.5", false), plain(&[1.5, 0.5]));
        assert_eq!(
            numbers("1e3 2E-1 1e+2", false),
            plain(&[1000.0, 0.2, 100.0])
        );
        assert_eq!(numbers("M1,2l3 4z", false), plain(&[1.0, 2.0, 3.0, 4.0]));
        assert_eq!(numbers("a.5.5.5 00.5.5", false).len(), 5);
        assert_eq!(
            numbers("1e", false),
            plain(&[1.0]),
            "an exponent needs digits"
        );
        assert_eq!(
            numbers("translate(10) 2em 3% 4px 5", true),
            vec![
                (10.0, String::new()),
                (2.0, "em".to_owned()),
                (3.0, "%".to_owned()),
                (4.0, "px".to_owned()),
                (5.0, String::new()),
            ]
        );
        assert_eq!(numbers("1em", true), vec![(1.0, "em".to_owned())]);
        assert_eq!(numbers("1e3em", true), vec![(1000.0, "em".to_owned())]);
    }

    fn sized(view_box: &str, body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}">{body}</svg>"#)
    }

    fn number_refusal(name: &str) -> Option<Refusal> {
        Some(Refusal::Number(name.to_owned()))
    }

    #[test]
    fn a_value_may_reach_the_device_bound_and_not_more() {
        // 500000 pixels at 512 pixels for 64 units: 62500 units.
        let circle =
            |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
        assert_eq!(circle("62500"), None);
        assert_eq!(circle("62501"), number_refusal("r"));
        assert_eq!(circle("-62501"), number_refusal("r"));
        assert_eq!(circle("1e70"), number_refusal("r"));
        assert_eq!(circle("3e38"), number_refusal("r"));
        // The user bound caps a large view box.
        let huge = |radius: &str| {
            run(&sized(
                "0 0 4096 4096",
                &format!(r#"<circle r="{radius}"/>"#),
            ))
            .err()
        };
        assert_eq!(huge("100000"), None);
        assert_eq!(huge("100001"), number_refusal("r"));
    }

    #[test]
    fn the_arc_that_asks_kurbo_for_billions_of_cubics_is_refused() {
        let arc = sized("0 0 24 24", r#"<path d="M0 0A1 1 0 0 1 1e70 0"/>"#);
        assert_eq!(run(&arc).err(), number_refusal("d"));
    }

    #[test]
    fn units_count_in_user_units() {
        let radius =
            |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
        assert_eq!(radius("5000em"), None, "60000 units");
        assert_eq!(radius("5209em"), number_refusal("r"), "62508 units");
    }

    #[test]
    fn a_length_with_a_unit_that_is_not_known_is_refused() {
        let radius =
            |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
        assert_eq!(radius("1furlong"), number_refusal("r"));
        assert_eq!(
            radius("1 px"),
            None,
            "a space ends the number, px is no number"
        );
        assert_eq!(radius("1in"), None);
        assert_eq!(radius("700in"), number_refusal("r"));
        assert_eq!(radius("1e9%"), number_refusal("r"));
        assert_eq!(radius("100%"), None);
    }

    #[test]
    fn the_numbers_of_a_path_add_up_because_commands_are_relative() {
        let triangle = |side: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<path d="M0 0 l{side} 0 l0 {side} z"/>"#),
            ))
            .err()
        };
        assert_eq!(triangle("31250"), None, "62500 in all");
        assert_eq!(triangle("31251"), number_refusal("d"));
        let points = run(&sized(
            "0 0 64 64",
            r#"<polygon points="0,0 40000,0 40000,40000"/>"#,
        ));
        assert_eq!(points.err(), number_refusal("points"));
    }

    #[test]
    fn the_view_sets_the_bound() {
        // 0.5 units are 256 pixels: 500000 pixels reach 976 of them.
        let radius = |view_box: &str, radius: &str| {
            run(&sized(view_box, &format!(r#"<circle r="{radius}"/>"#))).err()
        };
        assert_eq!(radius("0 0 1 1", "976"), None);
        assert_eq!(radius("0 0 1 1", "977"), number_refusal("r"));
        // The smaller side counts.
        assert_eq!(radius("0 0 900 1", "976"), None);
        assert_eq!(radius("0 0 900 1", "977"), number_refusal("r"));
    }

    fn root_of(attributes: &str) -> Result<RootBox, Refusal> {
        let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}/>"#);
        root_box(Document::parse(&text).expect("XML").root_element())
    }

    fn measured(attributes: &str) -> (f64, f64, f64, f64) {
        let found = root_of(attributes).expect("a box");
        (found.min_x, found.min_y, found.width, found.height)
    }

    #[test]
    fn the_box_comes_from_a_view_box_of_four_plain_numbers() {
        assert_eq!(measured(r#"viewBox="0 0 24 48""#), (0.0, 0.0, 24.0, 48.0));
        assert_eq!(
            measured(r#"viewBox="1,2,3,4" width="9" height="9""#),
            (1.0, 2.0, 3.0, 4.0)
        );
        assert_eq!(
            measured(r#"viewBox=" -1 , 2.5 3e1 +4 ""#),
            (-1.0, 2.5, 30.0, 4.0)
        );
    }

    #[test]
    fn without_a_view_box_the_box_comes_from_a_plain_width_and_height() {
        assert_eq!(
            measured(r#"width="32" height="16px""#),
            (0.0, 0.0, 32.0, 16.0)
        );
        assert_eq!(
            measured(r#"width=" 32px " height="1e1""#),
            (0.0, 0.0, 32.0, 10.0)
        );
    }

    #[test]
    fn a_root_the_box_cannot_be_read_from_is_refused() {
        for (attributes, name) in [
            (r#"viewBox="0 0 24""#, "viewBox"),
            (r#"viewBox="0 0 0 24""#, "viewBox"),
            (r#"viewBox="0 0 -1 1""#, "viewBox"),
            (r#"viewBox="0 0 24 24 24""#, "viewBox"),
            (r#"viewBox="0 0 1e999 1""#, "viewBox"),
            (r#"viewBox="0 0 x 64 64""#, "viewBox"),
            (r#"viewBox="0 0 64px 64""#, "viewBox"),
            (r#"viewBox="0 0 1e-40 1e-40""#, "viewBox"),
            (r#"viewBox="0 0 24 9e-7""#, "viewBox"),
            (r#"width="1e-40" height="1""#, "viewBox"),
            (r#"width="0" height="1""#, "viewBox"),
            (r#"width="1in" height="2in""#, "width"),
            (r#"width="50%" height="50%""#, "width"),
            (r#"width="0.001%" height="0.001%""#, "width"),
            (r#"width="32""#, "height"),
            (r#"width="1e-30""#, "height"),
            (r#"width="px" height="1""#, "width"),
            ("", "width"),
        ] {
            assert_eq!(
                root_of(attributes).err(),
                Some(Refusal::Attribute(name.to_owned())),
                "{attributes}"
            );
        }
    }

    #[test]
    fn the_rebuilt_root_states_the_box_and_nothing_else_about_the_scale() {
        let clean = run(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="2 3 24 48" width="1e-30" height="9" preserveAspectRatio="xMidYMid slice"/>"#,
        )
        .expect("allowed");
        assert_eq!(
            clean,
            r#"<svg xmlns="http://www.w3.org/2000/svg" height="48" viewBox="2 3 24 48" width="24"></svg>"#
        );
        let clean = run(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16px" height="8"/>"#)
            .expect("allowed");
        assert_eq!(
            clean,
            r#"<svg xmlns="http://www.w3.org/2000/svg" height="8" viewBox="0 0 16 8" width="16"></svg>"#
        );
    }

    #[test]
    fn the_largest_scale_is_the_one_the_bound_assumes() {
        // 5e5 pixels over 512 pixels per unit of the smaller side.
        let circle = |view_box: &str, radius: &str| {
            run(&sized(view_box, &format!(r#"<circle r="{radius}"/>"#))).err()
        };
        assert_eq!(circle("0 0 900 1", "976"), None);
        assert_eq!(circle("0 0 900 1", "977"), number_refusal("r"));
        assert_eq!(circle("0 0 1 900", "977"), number_refusal("r"));
    }

    // ---------------------------------------------------------
    // Inheritance
    // ---------------------------------------------------------

    #[test]
    fn a_stroke_width_inherited_from_a_group_is_bounded_where_it_is_used() {
        let nested = |outer: &str, scale: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(
                    r##"<g stroke-width="{outer}"><g transform="scale({scale})"><path d="M0 0L1 1" stroke="#000"/></g></g>"##
                ),
            ))
            .err()
        };
        assert_eq!(nested("62500", "1"), None);
        assert_eq!(nested("62500", "1000"), number_refusal("stroke-width"));
        assert_eq!(nested("62", "1000"), None, "62 < 62.5");
        assert_eq!(nested("63", "1000"), number_refusal("stroke-width"));
    }

    #[test]
    fn a_stroke_width_is_inherited_through_the_chain_until_something_sets_another() {
        let svg = sized(
            "0 0 64 64",
            r##"<g stroke-width="62500"><g transform="scale(1000)"><g stroke-width="1"><path d="M0 0L1 1"/></g></g></g>"##,
        );
        assert_eq!(run(&svg).err(), None, "the inner group sets 1");
        let inherit = sized(
            "0 0 64 64",
            r##"<g stroke-width="62500"><g transform="scale(1000)"><path stroke-width="inherit" d="M0 0L1 1"/></g></g>"##,
        );
        assert_eq!(run(&inherit).err(), number_refusal("stroke-width"));
    }

    #[test]
    fn a_stroke_width_in_a_unit_counts_in_user_units() {
        let width = |value: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<path d="M0 0L1 1" stroke-width="{value}"/>"#),
            ))
            .err()
        };
        assert_eq!(width("5000em"), None);
        assert_eq!(width("5209em"), number_refusal("stroke-width"));
    }

    #[test]
    fn a_percentage_stroke_width_is_a_share_of_the_view() {
        let width = |value: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<path d="M0 0L1 1" stroke-width="{value}"/>"#),
            ))
            .err()
        };
        assert_eq!(width("50%"), None);
        assert_eq!(width("1e9%"), number_refusal("stroke-width"));
        let inherited = run(&sized(
            "0 0 64 64",
            r#"<g stroke-width="1e5%"><g transform="scale(1000)"><path d="M0 0L1 1"/></g></g>"#,
        ));
        assert_eq!(inherited.err(), number_refusal("stroke-width"));
    }

    #[test]
    fn a_stroke_width_from_a_style_is_bounded_as_an_attribute_is() {
        let own = run(&sized(
            "0 0 64 64",
            r#"<g transform="scale(1000)"><path d="M0 0L1 1" style="stroke-width:62500"/></g>"#,
        ));
        assert_eq!(own.err(), number_refusal("stroke-width"));
        let inherited = run(&sized(
            "0 0 64 64",
            r#"<g style="stroke-width:62500"><g transform="scale(1000)"><path d="M0 0L1 1"/></g></g>"#,
        ));
        assert_eq!(inherited.err(), number_refusal("stroke-width"));
    }

    #[test]
    fn a_stroke_width_that_is_no_length_is_one_as_in_usvg() {
        let garbage = run(&sized(
            "0 0 64 64",
            r#"<g stroke-width="62500"><g transform="scale(1000)"><path d="M0 0L1 1" stroke-width="wide"/></g></g>"#,
        ));
        assert_eq!(garbage.err(), None, "usvg strokes 1 wide, not 62500");
    }

    #[test]
    fn the_miterlimit_is_a_ratio_of_at_most_10() {
        let miter = |value: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<g stroke-miterlimit="{value}"/>"#),
            ))
            .err()
        };
        assert_eq!(miter("4"), None);
        assert_eq!(miter("10"), None);
        assert_eq!(miter("10.01"), number_refusal("stroke-miterlimit"));
        assert_eq!(miter("1e4"), number_refusal("stroke-miterlimit"));
        assert_eq!(miter("-11"), number_refusal("stroke-miterlimit"));
    }

    #[test]
    fn a_rotation_about_a_point_shifts_by_twice_its_centre() {
        let rotated = |centre: u32| {
            run(&sized(
                "0 0 64 64",
                &format!(
                    r#"<g transform="rotate(45 {centre} {centre})"><circle r="{}"/></g>"#,
                    // What the shift leaves of the bound of 62500.
                    62_500 - 4 * centre
                ),
            ))
            .err()
        };
        assert_eq!(rotated(15_000), None);
        assert_eq!(
            run(&sized(
                "0 0 64 64",
                r#"<g transform="rotate(45 15000 15000)"><circle r="2501"/></g>"#
            ))
            .err(),
            number_refusal("r")
        );
    }

    #[test]
    fn a_transform_may_translate_scale_rotate_and_matrix() {
        let transform = |value: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<rect transform="{value}"/>"#),
            ))
            .err()
        };
        for value in [
            "translate(1)",
            "translate(1 2)",
            "translate(1,2) scale(2)",
            "scale(2 3)",
            "rotate(45)",
            "rotate(45 8 8)",
            "matrix(1 0 0 1 5 5)",
            "  translate( 1 ,2 ) ,scale(2)  ",
            "",
        ] {
            assert_eq!(transform(value), None, "{value:?}");
        }
        for value in [
            "skewX(30)",
            "skewY(30)",
            "translate()",
            "translate(1 2 3)",
            "scale(1 2 3)",
            "rotate(1 2)",
            "matrix(1 2 3)",
            "translate(1",
            "translate 1",
            "foo(1)",
            "translate(1)x",
            "translate(1furlong)",
        ] {
            assert_eq!(transform(value), number_refusal("transform"), "{value:?}");
        }
        assert_eq!(transform("translate(62501)"), number_refusal("transform"));
        assert_eq!(
            transform("matrix(1 0 0 1 0 1e9)"),
            number_refusal("transform")
        );
    }

    #[test]
    fn scales_and_shifts_add_up_along_a_chain() {
        let nested = |transform: &str, depth: usize| {
            run(&sized(
                "0 0 64 64",
                &format!(
                    r#"{}<circle r="1"/>{}"#,
                    format!(r#"<g transform="{transform}">"#).repeat(depth),
                    "</g>".repeat(depth)
                ),
            ))
            .err()
        };
        // Each translation is in the space the ones above made.
        assert_eq!(nested("translate(30000)", 2), None);
        assert_eq!(nested("translate(30000)", 3), number_refusal("transform"));
        assert_eq!(nested("scale(10)", 3), None, "1000");
        assert_eq!(
            nested("scale(10)", 5),
            number_refusal("transform"),
            "the bound is gone"
        );
        // A shrinking scale does not make room.
        assert_eq!(nested("scale(0.001)", 62), None);
    }

    #[test]
    fn a_value_in_a_scaled_space_has_a_lower_bound() {
        let circle = |radius: &str| {
            run(&sized(
                "0 0 64 64",
                &format!(r#"<g transform="scale(10)"><circle r="{radius}"/></g>"#),
            ))
            .err()
        };
        assert_eq!(circle("6250"), None);
        assert_eq!(circle("6251"), number_refusal("r"));
    }

    #[test]
    fn the_stroke_width_the_gradient_geometry_and_the_view_box_are_bounded_too() {
        for (attribute, element) in [
            ("stroke-width", "rect"),
            ("stroke-miterlimit", "rect"),
            ("x", "rect"),
            ("width", "rect"),
            ("cx", "ellipse"),
            ("rx", "ellipse"),
            ("x2", "line"),
            ("fx", "radialGradient"),
            ("fr", "radialGradient"),
            ("offset", "stop"),
            ("viewBox", "rect"),
        ] {
            let body = format!(r#"<{element} {attribute}="1e9"/>"#);
            assert_eq!(
                run(&sized("0 0 64 64", &body)).err(),
                number_refusal(attribute),
                "{attribute}"
            );
        }
    }
}
