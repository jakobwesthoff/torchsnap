// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Holds the property structs of `torchsnap_gadget_ui::model::declare` and
//! the vocabulary's table together: the same property names for each kind,
//! and the defaults of the closed sets the table lists. The table goes when
//! the transport changes, and these tests with it.

use crate::vocabulary::{self, PropDef};
use torchsnap_gadget_ui::geometry::{Aspect, CellSize, RowSize};
use torchsnap_gadget_ui::model::declare::{
    BadgeProps, CodeProps, CollectionProps, DetailProps, EmptyProps, FactsProps, GroupProps,
    IconProps, ImageProps, InlineProps, ItemProps, MarkdownProps, ProgressProps, SplitProps,
    StackProps, StatusProps, TextProps, TimeProps,
};
use torchsnap_gadget_ui::model::{Align, Axis, Gap, IconSize, ImageFit, Share, TextStyle};
use torchsnap_gadget_ui::model::{TimeStyle, Tone, declared_fields};

/// The table's property names of `kind` that a struct declares: not the
/// common ones, not an action slot's (the encoder writes those slot by
/// slot) and not a reference to other nodes (the table's structure).
fn table_names(kind: &str) -> Vec<&'static str> {
    let def = vocabulary::find(kind).expect("the table lists the kind");
    let mut names: Vec<&'static str> = def
        .props
        .iter()
        .filter(|prop: &&PropDef| {
            !prop.name.starts_with("action.")
                && prop.ty != vocabulary::PropType::Nodes
                && !vocabulary::COMMON_PROPS.iter().any(|c| c.name == prop.name)
        })
        .map(|prop| prop.name)
        .collect();
    names.sort_unstable();
    names
}

fn declared<T: serde::de::DeserializeOwned>() -> Vec<&'static str> {
    let mut names = declared_fields::<T>();
    names.sort_unstable();
    names
}

#[test]
fn every_kind_declares_the_properties_the_table_lists() {
    let cases: [(&str, Vec<&'static str>); 16] = [
        ("ts.stack", declared::<StackProps>()),
        ("ts.group", declared::<GroupProps>()),
        ("ts.text", declared::<TextProps>()),
        ("ts.icon", declared::<IconProps>()),
        ("ts.badge", declared::<BadgeProps>()),
        ("ts.facts", declared::<FactsProps>()),
        ("ts.progress", declared::<ProgressProps>()),
        ("ts.time", declared::<TimeProps>()),
        ("ts.empty", declared::<EmptyProps>()),
        ("ts.status", declared::<StatusProps>()),
        ("ts.split", declared::<SplitProps>()),
        ("ts.detail", declared::<DetailProps>()),
        ("ts.code", declared::<CodeProps>()),
        ("ts.markdown", declared::<MarkdownProps>()),
        ("ts.image", declared::<ImageProps>()),
        ("ts.collection", declared::<CollectionProps>()),
    ];
    for (kind, declared) in cases {
        assert_eq!(declared, table_names(kind), "{kind}");
    }
}

#[test]
fn an_item_and_an_inline_declare_their_own_properties_and_leave_the_slots_to_the_encoder() {
    assert_eq!(declared::<ItemProps>(), table_names("ts.item"));
    assert_eq!(declared::<InlineProps>(), table_names("ts.inline"));
}

#[test]
fn a_kind_without_properties_has_none_in_the_table() {
    for kind in ["ts.divider", "ts.spacer", "ts.scroll", "ts.results"] {
        assert_eq!(table_names(kind), Vec::<&str>::new(), "{kind}");
    }
}

#[test]
fn the_default_of_each_closed_set_is_the_default_the_table_lists() {
    let sets: [(&[&str], &str); 12] = [
        (vocabulary::AXES, Axis::default().wire_name()),
        (vocabulary::GAPS, Gap::default().wire_name()),
        (vocabulary::ALIGNS, Align::default().wire_name()),
        (vocabulary::TEXT_STYLES, TextStyle::default().wire_name()),
        (vocabulary::TONES, Tone::default().wire_name()),
        (vocabulary::TIME_STYLES, TimeStyle::default().wire_name()),
        (vocabulary::ICON_SIZES, IconSize::default().wire_name()),
        (vocabulary::SHARES, Share::default().wire_name()),
        (vocabulary::IMAGE_FITS, ImageFit::default().wire_name()),
        (vocabulary::ROW_SIZES, RowSize::default().wire_name()),
        (vocabulary::CELL_SIZES, CellSize::default().wire_name()),
        (vocabulary::ASPECTS, Aspect::default().wire_name()),
    ];
    for (values, default) in sets {
        for def in vocabulary::KINDS.iter().flat_map(|kind| kind.props) {
            if def.values == values {
                assert_eq!(def.default, Some(default), "{}", def.name);
            }
        }
    }
}
