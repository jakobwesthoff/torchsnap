// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Moves a serde struct to and from the property list of a wire node.
//!
//! A kind of the display tree is declared once as a serde struct whose
//! fields are its properties (`declare`). The encoder writes the struct as
//! a property list with [`to_props`], and the host's validator reads it
//! back with [`from_props`], so the names, the value kinds and the closed
//! sets of a kind exist in one place.
//!
//! The list is written in the order serde calls the fields, which is the
//! order the struct declares them in. A `None` writes no property. The
//! serializer does not go through `serde_json::Value`: that type sorts its
//! keys unless a dependency turns `preserve_order` on, which the two
//! workspaces do differently, and it cannot hold a NaN.

use std::fmt;

use serde::de::value::{Error as DeError, MapDeserializer, SeqDeserializer};
use serde::de::{self, DeserializeOwned, IntoDeserializer, Visitor};
use serde::ser::{self, Impossible, Serialize, SerializeStruct};

use crate::{Prop, Value};

/// Why a property list does not read as the struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropError(pub String);

impl fmt::Display for PropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PropError {}

// =========================================================
// Struct to property list
// =========================================================

/// The properties `value` declares, in field order.
///
/// # Panics
///
/// When a field holds something a property cannot: a nested struct, a map
/// or an integer past `i64`. The declarations of `declare` hold none of
/// these, and the tests of that module write each of them.
pub fn to_props<T: Serialize>(value: &T) -> Vec<Prop> {
    value
        .serialize(PropsSerializer)
        .expect("a declared kind holds only values a property can carry")
}

struct WriteError(String);

impl fmt::Debug for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WriteError {}

impl ser::Error for WriteError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

fn unsupported<T>(what: &str) -> Result<T, WriteError> {
    Err(WriteError(format!("a property cannot hold {what}")))
}

struct PropsSerializer;

impl ser::Serializer for PropsSerializer {
    type Ok = Vec<Prop>;
    type Error = WriteError;
    type SerializeStruct = StructWriter;
    type SerializeSeq = Impossible<Vec<Prop>, WriteError>;
    type SerializeTuple = Impossible<Vec<Prop>, WriteError>;
    type SerializeTupleStruct = Impossible<Vec<Prop>, WriteError>;
    type SerializeTupleVariant = Impossible<Vec<Prop>, WriteError>;
    type SerializeMap = Impossible<Vec<Prop>, WriteError>;
    type SerializeStructVariant = Impossible<Vec<Prop>, WriteError>;

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<StructWriter, WriteError> {
        Ok(StructWriter { props: Vec::new() })
    }

    fn serialize_bool(self, _: bool) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_i8(self, _: i8) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_i16(self, _: i16) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_i32(self, _: i32) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_i64(self, _: i64) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_u8(self, _: u8) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_u16(self, _: u16) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_u32(self, _: u32) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_u64(self, _: u64) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_f32(self, _: f32) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_f64(self, _: f64) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_char(self, _: char) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_str(self, _: &str) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_none(self) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_unit(self) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok, WriteError> {
        unsupported("a bare value")
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, WriteError> {
        unsupported("a bare list")
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, WriteError> {
        unsupported("a tuple")
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, WriteError> {
        unsupported("a tuple")
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, WriteError> {
        unsupported("a tuple")
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, WriteError> {
        unsupported("a map")
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, WriteError> {
        unsupported("an enum with fields")
    }
}

struct StructWriter {
    props: Vec<Prop>,
}

impl SerializeStruct for StructWriter {
    type Ok = Vec<Prop>;
    type Error = WriteError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), WriteError> {
        if let Some(value) = value.serialize(ValueSerializer)? {
            self.props.push(Prop::new(name, value));
        }
        Ok(())
    }

    fn end(self) -> Result<Vec<Prop>, WriteError> {
        Ok(self.props)
    }
}

/// One field's value. `None` is a field that writes no property.
struct ValueSerializer;

impl ser::Serializer for ValueSerializer {
    type Ok = Option<Value>;
    type Error = WriteError;
    type SerializeSeq = ListWriter;
    type SerializeTuple = Impossible<Option<Value>, WriteError>;
    type SerializeTupleStruct = Impossible<Option<Value>, WriteError>;
    type SerializeTupleVariant = Impossible<Option<Value>, WriteError>;
    type SerializeMap = Impossible<Option<Value>, WriteError>;
    type SerializeStruct = Impossible<Option<Value>, WriteError>;
    type SerializeStructVariant = Impossible<Option<Value>, WriteError>;

    fn serialize_bool(self, value: bool) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Flag(value)))
    }
    fn serialize_i8(self, value: i8) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_i16(self, value: i16) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_i32(self, value: i32) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_i64(self, value: i64) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value)))
    }
    fn serialize_u8(self, value: u8) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_u16(self, value: u16) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_u32(self, value: u32) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Int(value.into())))
    }
    fn serialize_u64(self, value: u64) -> Result<Self::Ok, WriteError> {
        match i64::try_from(value) {
            Ok(value) => Ok(Some(Value::Int(value))),
            Err(_) => unsupported("an integer past i64"),
        }
    }
    fn serialize_f32(self, value: f32) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Float(value.into())))
    }
    fn serialize_f64(self, value: f64) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Float(value)))
    }
    fn serialize_char(self, value: char) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Text(value.to_string())))
    }
    fn serialize_str(self, value: &str) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Text(value.to_owned())))
    }
    fn serialize_bytes(self, value: &[u8]) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Data(value.to_vec())))
    }
    fn serialize_none(self) -> Result<Self::Ok, WriteError> {
        Ok(None)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Self::Ok, WriteError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Self::Ok, WriteError> {
        Ok(None)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, WriteError> {
        Ok(None)
    }
    /// A closed-set value is the text of its (renamed) variant.
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, WriteError> {
        Ok(Some(Value::Text(variant.to_owned())))
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<Self::Ok, WriteError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok, WriteError> {
        unsupported("an enum with fields")
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<ListWriter, WriteError> {
        Ok(ListWriter::default())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, WriteError> {
        unsupported("a tuple")
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, WriteError> {
        unsupported("a tuple")
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, WriteError> {
        unsupported("an enum with fields")
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, WriteError> {
        unsupported("a map")
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, WriteError> {
        unsupported("a nested struct")
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, WriteError> {
        unsupported("an enum with fields")
    }
}

/// A list of texts, integers or floats, by its first element. An empty
/// list is a list of texts: a declaration that writes an empty list of
/// another kind skips it (`skip_serializing_if`), as the wire never had one.
#[derive(Default)]
struct ListWriter {
    texts: Vec<String>,
    ints: Vec<i64>,
    floats: Vec<f64>,
    kind: Option<ListKind>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Texts,
    Ints,
    Floats,
}

impl ser::SerializeSeq for ListWriter {
    type Ok = Option<Value>;
    type Error = WriteError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        let (kind, element) = match value.serialize(ValueSerializer)? {
            Some(Value::Text(text)) => (ListKind::Texts, Value::Text(text)),
            Some(Value::Int(int)) => (ListKind::Ints, Value::Int(int)),
            Some(Value::Float(float)) => (ListKind::Floats, Value::Float(float)),
            _ => return unsupported("a list of anything but texts, integers and floats"),
        };
        if *self.kind.get_or_insert(kind) != kind {
            return unsupported("a list of mixed values");
        }
        match element {
            Value::Text(text) => self.texts.push(text),
            Value::Int(int) => self.ints.push(int),
            Value::Float(float) => self.floats.push(float),
            _ => unreachable!("the match above keeps three kinds"),
        }
        Ok(())
    }

    fn end(self) -> Result<Option<Value>, WriteError> {
        Ok(Some(match self.kind {
            None | Some(ListKind::Texts) => Value::Texts(self.texts),
            Some(ListKind::Ints) => Value::Ints(self.ints),
            Some(ListKind::Floats) => Value::Floats(self.floats),
        }))
    }
}

// =========================================================
// Property list to struct
// =========================================================

/// The struct the properties `(name, value)` declare. A property the
/// struct does not name is left alone. A property of another value kind
/// than its field asks for, or a missing field without a default, is an
/// error.
pub fn from_props<'a, T: DeserializeOwned>(
    props: impl IntoIterator<Item = (&'a str, &'a Value)>,
) -> Result<T, PropError> {
    let entries = props
        .into_iter()
        .map(|(name, value)| (name, PropValue(value)));
    T::deserialize(MapDeserializer::<_, DeError>::new(entries))
        .map_err(|error| PropError(error.to_string()))
}

/// [`from_props`] over a property list as the wire holds it.
pub fn from_prop_list<T: DeserializeOwned>(props: &[Prop]) -> Result<T, PropError> {
    from_props(props.iter().map(|prop| (prop.name.as_str(), &prop.value)))
}

/// The field names a struct declares, as its derive lists them to the
/// deserializer (the serde names, renames applied). The declaration tests
/// compare them with the vocabulary's table, which they replace in the
/// next step.
pub fn declared_fields<T: DeserializeOwned>() -> Vec<&'static str> {
    struct Probe<'a>(&'a mut Vec<&'static str>);

    impl<'de> de::Deserializer<'de> for Probe<'_> {
        type Error = DeError;

        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, DeError> {
            Err(de::Error::custom("the probe reads struct fields only"))
        }

        fn deserialize_struct<V: Visitor<'de>>(
            self,
            _: &'static str,
            fields: &'static [&'static str],
            _: V,
        ) -> Result<V::Value, DeError> {
            self.0.extend_from_slice(fields);
            Err(de::Error::custom("the probe stops at the field list"))
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct newtype_struct seq tuple
            tuple_struct map enum identifier ignored_any
        }
    }

    let mut fields = Vec::new();
    // The probe always ends in the error above, so only the list matters.
    let _ = T::deserialize(Probe(&mut fields));
    fields
}

struct PropValue<'a>(&'a Value);

impl<'de> IntoDeserializer<'de, DeError> for PropValue<'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> de::Deserializer<'de> for PropValue<'de> {
    type Error = DeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.0 {
            Value::Text(text) => visitor.visit_str(text),
            Value::Int(int) => visitor.visit_i64(*int),
            Value::Float(float) => visitor.visit_f64(*float),
            Value::Flag(flag) => visitor.visit_bool(*flag),
            Value::Texts(texts) => visitor.visit_seq(SeqDeserializer::<_, DeError>::new(
                texts.iter().map(String::as_str),
            )),
            Value::Ints(ints) => {
                visitor.visit_seq(SeqDeserializer::<_, DeError>::new(ints.iter().copied()))
            }
            Value::Floats(floats) => {
                visitor.visit_seq(SeqDeserializer::<_, DeError>::new(floats.iter().copied()))
            }
            Value::Nodes(nodes) => {
                visitor.visit_seq(SeqDeserializer::<_, DeError>::new(nodes.iter().copied()))
            }
            Value::Data(data) => visitor.visit_bytes(data),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_some(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        match self.0 {
            Value::Text(text) => visitor.visit_enum(text.as_str().into_deserializer()),
            _ => Err(de::Error::custom("a closed-set property is text")),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct newtype_struct seq tuple tuple_struct
        map struct identifier ignored_any
    }
}

#[cfg(test)]
#[path = "props_tests.rs"]
mod tests;
