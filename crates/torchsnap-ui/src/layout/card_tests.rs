// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Modifiers, MouseButton, TestAppContext};

use super::*;
use crate::test_support::probe;

#[gpui::test]
fn the_caller_sizes_the_card_and_its_children_fill_it(cx: &mut TestAppContext) {
    let presses = Rc::new(Cell::new(0));
    let (_, cx) = probe(cx, {
        let presses = presses.clone();
        move || {
            let presses = presses.clone();
            Card::new("card")
                .debug_selector(|| "card".into())
                .w(px(300.))
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    presses.set(presses.get() + 1)
                })
                .child(div().h(px(30.)))
                .child(div().h(px(12.)))
                .into_any_element()
        }
    });
    let bounds = cx.debug_bounds("card").expect("the card was drawn");
    assert_eq!(f32::from(bounds.size.width), 300.);
    assert_eq!(f32::from(bounds.size.height), 42.);

    cx.simulate_click(bounds.center(), Modifiers::none());
    assert_eq!(presses.get(), 1);
}

#[test]
fn the_bottom_shadow_layer_paints_first() {
    let layers = card_shadow(&Palette::dark());
    assert_eq!(layers.len(), 4);
    assert_eq!(f32::from(layers[0].blur_radius), 48.);
    assert_eq!(f32::from(layers[3].spread_radius), 1.);
}
