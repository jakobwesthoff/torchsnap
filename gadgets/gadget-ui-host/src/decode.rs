// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turns the JSON of a tree into the typed tree, strictly. The text is
//! untrusted, so the order is: the size of the text, a count of its
//! objects and lists that keeps nothing, then the typed decode. A tree
//! that does not read is refused with its path and the reason.
//!
//! What the types cannot hold refuses the tree here: a wrong type, a number
//! past its declared width, a missing field, a value outside a closed set,
//! an unknown kind, malformed JSON. A primitive refuses a field it does not
//! know as well. The row types ignore one, so a host that drops a row
//! field still reads the rows of a gadget that sends it; a row's actions
//! are strict, as an actionable's are, since a misspelt slot or
//! `destructive` would drop an action or its confirmation.

use std::fmt;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor,
};

use crate::report::{Caps, Refusal, RefusalKind};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::text::clean_text;

/// The most objects one counted node writes: a `div` with a grid, padding
/// and every size set and a look whose base and five states each set a
/// step colour and the sides of the border is the largest, at 49 (pinned
/// by `the_fullest_div_fits_the_pre_scan_s_bound_per_node`).
pub(crate) const MAX_OBJECTS_PER_NODE: usize = 49;

/// The most objects one list element writes. A section is one object, and
/// a highlight offset or a keyword none (pinned by
/// `the_objects_of_each_shape_stay_within_the_bound_per_unit`); the bound
/// leaves room for three.
pub(crate) const MAX_OBJECTS_PER_LIST_ELEMENT: usize = 3;

/// The most array elements one counted node and one list element write.
/// A node is one element, its place in its parent's `children`, `rows`,
/// `cells` or `items`, and a list element one, its place in its list; no
/// kind holds an array of its own beyond those. Each bound leaves room
/// for three.
pub(crate) const MAX_ELEMENTS_PER_NODE: usize = 3;
pub(crate) const ELEMENTS_PER_LIST_ELEMENT: usize = 3;

/// The longest part of a path or a reason that is read before it is
/// cleaned, so cleaning never runs over megabytes of a gadget's text.
const MAX_RAW_DETAIL_BYTES: usize = 1024;

/// The longest path and the longest reason a refusal names.
const MAX_PATH_BYTES: usize = 256;
const MAX_REASON_BYTES: usize = 256;

/// What the text of a tree may hold, from the caps.
struct Bounds {
    objects: usize,
    elements: usize,
}

impl Bounds {
    fn of(caps: &Caps) -> Self {
        Self {
            objects: MAX_OBJECTS_PER_NODE * caps.nodes
                + MAX_OBJECTS_PER_LIST_ELEMENT * caps.tree_list_elements,
            elements: MAX_ELEMENTS_PER_NODE * caps.nodes
                + ELEMENTS_PER_LIST_ELEMENT * caps.tree_list_elements,
        }
    }
}

#[derive(Default)]
struct Counts {
    objects: usize,
    elements: usize,
    exceeded: Option<RefusalKind>,
}

/// A visitor that keeps nothing and counts, so a tree that holds more than
/// the caps allow is refused before anything is allocated for it. It
/// stops at the first count over its bound.
struct Scan<'a> {
    counts: &'a mut Counts,
    bounds: &'a Bounds,
}

impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Scan<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        self.counts.objects += 1;
        if self.counts.objects > self.bounds.objects {
            self.counts.exceeded = Some(RefusalKind::TooManyNodes);
            return Err(de::Error::custom("too many objects"));
        }
        while map.next_key::<IgnoredAny>()?.is_some() {
            map.next_value_seed(Scan {
                counts: self.counts,
                bounds: self.bounds,
            })?;
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq
            .next_element_seed(Scan {
                counts: self.counts,
                bounds: self.bounds,
            })?
            .is_some()
        {
            self.counts.elements += 1;
            if self.counts.elements > self.bounds.elements {
                self.counts.exceeded = Some(RefusalKind::TooManyListElements);
                return Err(de::Error::custom("too many list elements"));
            }
        }
        Ok(())
    }
}

fn refusal(kind: RefusalKind, detail: String) -> Refusal {
    Refusal { kind, detail }
}

/// `at` and `reason` as a gadget's console shows them: each cut where it
/// is read, cleaned, then cut to its own budget so a long path does not
/// push the reason out. A path keeps its end, which names the field.
pub(crate) fn detail_of(root: &str, path: &str, reason: &str) -> String {
    let path = cut_end(
        &clean_text(cut_start(path, MAX_RAW_DETAIL_BYTES)),
        MAX_PATH_BYTES,
    );
    let reason = clean_text(cut_start(reason, MAX_RAW_DETAIL_BYTES));
    let reason = cut_start(&reason, MAX_REASON_BYTES);
    // A position the parser could not name stands as `?`; a path that
    // starts with an index follows the root without a dot.
    if path.is_empty() || path == "?" {
        format!("{root}: {reason}")
    } else if path.starts_with('[') {
        format!("{root}{path}: {reason}")
    } else {
        format!("{root}.{path}: {reason}")
    }
}

/// The first `limit` bytes of `text`, cut at a char boundary.
fn cut_start(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The last `limit` bytes of `text`, behind an ellipsis when cut.
fn cut_end(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &text[start..])
}

/// The tree behind `tree`, as the type `T` of the root `root` declares.
/// `root` names the root in a refusal: `view`, `inline`, `results`,
/// `catalog`, `stats` or `content`.
pub(crate) fn decode<T: DeserializeOwned>(
    tree: &TreeJson,
    root: &str,
    caps: &Caps,
) -> Result<T, Refusal> {
    let text = tree.as_str();
    if text.len() > caps.json_bytes {
        return Err(refusal(
            RefusalKind::TooLarge,
            format!(
                "{root}: the tree is {} bytes of JSON, the limit is {}",
                text.len(),
                caps.json_bytes
            ),
        ));
    }

    let bounds = Bounds::of(caps);
    let mut counts = Counts::default();
    let mut track = serde_path_to_error::Track::new();
    let scanned = Scan {
        counts: &mut counts,
        bounds: &bounds,
    }
    .deserialize(serde_path_to_error::Deserializer::new(
        &mut serde_json::Deserializer::from_str(text),
        &mut track,
    ));
    if let Some(kind) = counts.exceeded {
        let detail = match kind {
            RefusalKind::TooManyNodes => format!(
                "{root}: the tree holds more than {} objects, more than its node limit allows",
                bounds.objects
            ),
            _ => format!(
                "{root}: the tree holds more than {} list elements, more than its list limits allow",
                bounds.elements
            ),
        };
        return Err(refusal(kind, detail));
    }
    // A text the scan could not read was not counted, and the typed decode
    // skips a field it does not know without reading it as the scan does
    // (it takes a number past `f64`, a lone surrogate and any nesting), so
    // such a text is refused here and never decoded.
    if let Err(error) = scanned {
        return Err(decode_error(root, &track.path().to_string(), &error));
    }

    let mut deserializer = serde_json::Deserializer::from_str(text);
    let value: T = serde_path_to_error::deserialize(&mut deserializer).map_err(|error| {
        let (path, inner) = (error.path().to_string(), error.into_inner());
        decode_error(root, &path, &inner)
    })?;
    deserializer
        .end()
        .map_err(|error| decode_error(root, "", &error))?;
    Ok(value)
}

fn decode_error(root: &str, path: &str, error: &serde_json::Error) -> Refusal {
    // A position the path tracker could not name is left off.
    let path = path.strip_suffix(".?").unwrap_or(path);
    let path = if path == "." { "" } else { path };
    refusal(
        RefusalKind::Decode,
        detail_of(root, path, &error.to_string()),
    )
}

/// The objects and array elements of `text`, counted without the bounds.
#[cfg(test)]
pub(crate) fn measure(text: &str) -> (usize, usize) {
    let bounds = Bounds {
        objects: usize::MAX,
        elements: usize::MAX,
    };
    let mut counts = Counts::default();
    Scan {
        counts: &mut counts,
        bounds: &bounds,
    }
    .deserialize(&mut serde_json::Deserializer::from_str(text))
    .expect("a tree of the corpus is JSON");
    (counts.objects, counts.elements)
}
