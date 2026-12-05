// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The JSON shape of the fields whose author type is not the wire's. Each
//! module is a `#[serde(with)]` target: the author keeps the type its code
//! works with, and the tree carries a shape that can grow a field later.

/// A facts node's lines, `[{"label": .., "value": ..}]` and not pairs, so
/// a line can gain a field.
pub(crate) mod facts {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::node::FactValue;

    #[derive(Serialize, Deserialize)]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub(crate) struct Line {
        label: String,
        value: FactValue,
    }

    pub(crate) fn serialize<S: Serializer>(
        facts: &[(String, FactValue)],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(facts.iter().map(|(label, value)| LineRef { label, value }))
    }

    #[derive(Serialize)]
    struct LineRef<'a> {
        label: &'a str,
        value: &'a FactValue,
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<(String, FactValue)>, D::Error> {
        let lines = Vec::<Line>::deserialize(deserializer)?;
        Ok(lines
            .into_iter()
            .map(|line| (line.label, line.value))
            .collect())
    }
}

/// A collection's `matcher`: the matcher itself is a function pointer, so
/// the tree carries the flag and the host that reads the flag has the
/// matcher.
pub(crate) mod matcher_flag {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::filter::MatcherFilter;

    pub(crate) fn serialize<S: Serializer>(
        matcher: &Option<MatcherFilter>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(matcher.is_some())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<MatcherFilter>, D::Error> {
        Ok(bool::deserialize(deserializer)?.then(MatcherFilter::new))
    }
}

/// A collection's layout, `{"rows": {"size": ..}}` or
/// `{"grid": {"size": .., "aspect": ..}}`.
pub(crate) mod layout {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::geometry::{Aspect, CellSize, CollectionLayout, RowSize};

    #[derive(Serialize, Deserialize)]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    #[serde(rename_all = "kebab-case")]
    pub(crate) enum Shape {
        Rows {
            #[serde(default)]
            size: RowSize,
        },
        Grid {
            size: CellSize,
            aspect: Aspect,
        },
    }

    pub(crate) fn serialize<S: Serializer>(
        layout: &CollectionLayout,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match *layout {
            CollectionLayout::Rows(size) => Shape::Rows { size },
            CollectionLayout::Grid(size, aspect) => Shape::Grid { size, aspect },
        }
        .serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<CollectionLayout, D::Error> {
        Ok(match Shape::deserialize(deserializer)? {
            Shape::Rows { size } => CollectionLayout::Rows(size),
            Shape::Grid { size, aspect } => CollectionLayout::Grid(size, aspect),
        })
    }
}

/// An image's source, `{"asset": path}` or `{"key": key}`. The bytes of a
/// bytes source travel beside the tree under its key, so the tree names
/// the key for both, and a decoded tree never holds bytes.
pub(crate) mod image_source {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::panes::ImageRef;

    #[derive(Serialize, Deserialize)]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    #[serde(rename_all = "kebab-case")]
    pub(crate) enum Shape {
        Asset(String),
        Key(String),
    }

    pub(crate) fn serialize<S: Serializer>(
        source: &ImageRef,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match source {
            ImageRef::Asset(path) => Shape::Asset(path.clone()),
            ImageRef::Bytes { key, .. } | ImageRef::Key(key) => Shape::Key(key.clone()),
        }
        .serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ImageRef, D::Error> {
        Ok(match Shape::deserialize(deserializer)? {
            Shape::Asset(path) => ImageRef::Asset(path),
            Shape::Key(key) => ImageRef::Key(key),
        })
    }
}

/// A line of the facts node, as the schema names it.
#[cfg(feature = "schema")]
pub(crate) use facts::Line as FactLine;
/// An image's source, as the schema names it.
#[cfg(feature = "schema")]
pub(crate) use image_source::Shape as ImageSourceShape;
/// A collection's layout, as the schema names it.
#[cfg(feature = "schema")]
pub(crate) use layout::Shape as LayoutShape;
