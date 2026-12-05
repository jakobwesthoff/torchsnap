// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the move between a serde struct and a property list.

use serde::{Deserialize, Serialize};

use super::{from_prop_list, from_props, to_props};
use crate::{Prop, Value};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mood {
    Calm,
    VeryLoud,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Sample {
    zeta: String,
    #[serde(rename = "alpha-count")]
    alpha_count: i64,
    ratio: Option<f64>,
    flag: bool,
    mood: Mood,
    names: Vec<String>,
    #[serde(default)]
    numbers: Vec<i64>,
    note: Option<String>,
}

fn sample() -> Sample {
    Sample {
        zeta: "z".into(),
        alpha_count: -3,
        ratio: Some(0.5),
        flag: true,
        mood: Mood::VeryLoud,
        names: vec!["a".into(), "b".into()],
        numbers: vec![1, 2],
        note: None,
    }
}

#[test]
fn properties_come_out_in_field_order_and_not_sorted() {
    let names: Vec<String> = to_props(&sample()).into_iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        [
            "zeta",
            "alpha-count",
            "ratio",
            "flag",
            "mood",
            "names",
            "numbers"
        ]
    );
}

#[test]
fn each_field_writes_the_value_kind_of_its_type() {
    let props = to_props(&sample());
    let by_name = |name: &str| {
        props
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.value.clone())
    };
    assert_eq!(by_name("zeta"), Some(Value::Text("z".into())));
    assert_eq!(by_name("alpha-count"), Some(Value::Int(-3)));
    assert_eq!(by_name("ratio"), Some(Value::Float(0.5)));
    assert_eq!(by_name("flag"), Some(Value::Flag(true)));
    assert_eq!(by_name("mood"), Some(Value::Text("very-loud".into())));
    assert_eq!(
        by_name("names"),
        Some(Value::Texts(vec!["a".into(), "b".into()]))
    );
    assert_eq!(by_name("numbers"), Some(Value::Ints(vec![1, 2])));
}

#[test]
fn a_none_writes_no_property() {
    assert!(to_props(&sample()).iter().all(|p| p.name != "note"));
}

#[test]
fn an_empty_list_is_a_list_of_texts() {
    let sample = Sample {
        names: Vec::new(),
        ..sample()
    };
    let props = to_props(&sample);
    let names = props.iter().find(|p| p.name == "names").expect("written");
    assert_eq!(names.value, Value::Texts(Vec::new()));
}

#[test]
fn a_nan_and_an_infinity_survive_the_property_list() {
    let nan = to_props(&Sample {
        ratio: Some(f64::NAN),
        ..sample()
    });
    let ratio = nan.iter().find(|p| p.name == "ratio").expect("written");
    assert!(matches!(ratio.value, Value::Float(f) if f.is_nan()));
    let infinite = to_props(&Sample {
        ratio: Some(f64::NEG_INFINITY),
        ..sample()
    });
    let ratio = infinite
        .iter()
        .find(|p| p.name == "ratio")
        .expect("written");
    assert_eq!(ratio.value, Value::Float(f64::NEG_INFINITY));
}

#[test]
fn what_is_written_reads_back() {
    let read: Sample = from_prop_list(&to_props(&sample())).expect("a written list reads");
    assert_eq!(read, sample());
}

#[test]
fn a_property_the_struct_does_not_name_is_left_alone() {
    let mut props = to_props(&sample());
    props.push(Prop::new("extra", Value::Text("x".into())));
    let read: Sample = from_prop_list(&props).expect("an unknown property is ignored");
    assert_eq!(read, sample());
}

#[test]
fn an_absent_option_and_a_defaulted_list_read_as_empty() {
    let props = [
        Prop::new("zeta", Value::Text("z".into())),
        Prop::new("alpha-count", Value::Int(1)),
        Prop::new("flag", Value::Flag(false)),
        Prop::new("mood", Value::Text("calm".into())),
        Prop::new("names", Value::Texts(Vec::new())),
    ];
    let read: Sample = from_prop_list(&props).expect("optional fields may be absent");
    assert_eq!(
        (read.ratio, read.note, read.numbers),
        (None, None, Vec::new())
    );
}

#[test]
fn a_missing_required_field_is_an_error() {
    let props = [Prop::new("zeta", Value::Text("z".into()))];
    assert!(from_prop_list::<Sample>(&props).is_err());
}

#[test]
fn a_value_of_the_wrong_kind_is_an_error() {
    let mut props = to_props(&sample());
    for prop in &mut props {
        if prop.name == "alpha-count" {
            prop.value = Value::Text("three".into());
        }
    }
    assert!(from_prop_list::<Sample>(&props).is_err());
}

#[test]
fn a_closed_set_value_outside_the_set_is_an_error() {
    let mut props = to_props(&sample());
    for prop in &mut props {
        if prop.name == "mood" {
            prop.value = Value::Text("neon".into());
        }
    }
    assert!(from_prop_list::<Sample>(&props).is_err());
}

#[test]
fn from_props_takes_borrowed_pairs() {
    let value = Value::Text("z".into());
    #[derive(Debug, Deserialize)]
    struct One {
        zeta: String,
    }
    let one: One = from_props([("zeta", &value)]).expect("one pair reads");
    assert_eq!(one.zeta, "z");
}

#[test]
fn a_u64_past_i64_and_a_nested_struct_are_refused_by_the_writer() {
    #[derive(Serialize)]
    struct Big {
        value: u64,
    }
    #[derive(Serialize)]
    struct Inner {
        inner: Big,
    }
    let big = std::panic::catch_unwind(|| to_props(&Big { value: u64::MAX }));
    assert!(big.is_err());
    let nested = std::panic::catch_unwind(|| {
        to_props(&Inner {
            inner: Big { value: 1 },
        })
    });
    assert!(nested.is_err());
}

#[test]
fn the_declared_fields_are_the_serde_names_in_declaration_order() {
    assert_eq!(
        super::declared_fields::<Sample>(),
        [
            "zeta",
            "alpha-count",
            "ratio",
            "flag",
            "mood",
            "names",
            "numbers",
            "note"
        ]
    );
}

#[test]
fn a_type_that_is_not_a_struct_declares_no_fields() {
    assert!(super::declared_fields::<String>().is_empty());
}
