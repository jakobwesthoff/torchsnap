// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The few shapes the dictionary's views build their trees from, so each
//! view reads as the layout it draws.

use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, IconProps, Layout, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{
    Align, Axis, Color, IconSize, Scale, Step, TextAlign, TextSize, Weight,
};
use torchsnap_gadget_sdk::ui::{Block, Edges, Space};

use crate::search::display::BadgeScale;

pub fn accent() -> Color {
    Color::Accent(Step::of(11))
}

pub fn text<A>(content: &str, size: TextSize, weight: Weight, color: Color) -> ui::Primitive<A> {
    ui::Primitive::from(TextProps {
        text: Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

pub fn centred_text<A>(content: &str, size: TextSize, color: Color) -> ui::Primitive<A> {
    ui::Primitive::from(TextProps {
        text: Block::sanitized(content),
        size,
        color,
        align: TextAlign::Center,
        ..TextProps::default()
    })
}

pub fn padding(x: f32, y: f32) -> Edges<Space> {
    Edges {
        top: Space::Points(y),
        right: Space::Points(x),
        bottom: Space::Points(y),
        left: Space::Points(x),
    }
}

pub fn stack<A>(gap: f32, children: Vec<ui::Primitive<A>>) -> DivProps<ui::Primitive<A>> {
    DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    }
}

pub fn flex_row<A>(gap: f32, children: Vec<ui::Primitive<A>>) -> ui::Primitive<A> {
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(gap),
            wrap: true,
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

pub fn inset<A>(x: f32, y: f32, child: ui::Primitive<A>) -> ui::Primitive<A> {
    ui::Primitive::from(DivProps {
        layout: Layout {
            padding: padding(x, y),
            ..Layout::default()
        },
        children: vec![child],
        ..DivProps::default()
    })
}

pub fn icon<A>(name: &str, size: IconSize, color: Color) -> ui::Primitive<A> {
    ui::Primitive::from(IconProps {
        icon: Icon::HeroIcon(name.to_owned()),
        size,
        color,
        color_in: Default::default(),
        label: None,
    })
}

pub fn scale_of(scale: BadgeScale) -> Scale {
    match scale {
        BadgeScale::Neutral => Scale::Neutral,
        BadgeScale::Subject => Scale::Info,
        BadgeScale::Register => Scale::Warning,
    }
}
