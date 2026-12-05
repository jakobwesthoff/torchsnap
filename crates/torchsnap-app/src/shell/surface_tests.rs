// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::test_support::surface::Recorder;

#[gpui::test]
fn the_installed_surface_is_the_one_read(cx: &mut TestAppContext) {
    let recorder = cx.update(Recorder::install);
    cx.update(|cx| Surface::of(cx).activate(cx));
    assert_eq!(recorder.activations(), 1);
}

#[gpui::test]
#[should_panic(expected = "Surface")]
fn reading_the_surface_before_it_is_installed_fails(cx: &mut TestAppContext) {
    cx.update(|cx| Surface::of(cx));
}

#[gpui::test]
fn the_gpui_surface_sets_the_menus_it_is_given(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Surface::gpui());
        Surface::of(cx).set_menus(cx, vec![Menu::new("Probe")]);
    });
    let menus = cx
        .update(|cx| cx.get_menus())
        .expect("the test platform keeps the menus");
    assert_eq!(menus.len(), 1);
    assert_eq!(menus[0].name.as_ref(), "Probe");
}
