// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Element, accesskit::Node};

use super::*;

#[test]
fn the_escape_hint_is_a_group_that_says_what_the_key_does() {
    let hint = escape_hint("Close");
    assert_eq!(Element::a11y_role(&hint), Some(Role::Group));
    let mut node = Node::new(Role::Group);
    Element::write_a11y_info(&hint, &mut node);
    assert_eq!(node.label(), Some("Escape, Close"));
}

#[test]
fn escape_is_called_the_same_on_every_system() {
    let labels = PhysicalKey::Escape.labels();
    assert_eq!(labels.mac, labels.linux);
    assert_eq!(ESCAPE.cap, "Esc");
}

#[test]
fn the_escape_hint_says_what_escape_does_now() {
    let hint = escape_hint("Back to search");
    let mut node = Node::new(Role::Group);
    Element::write_a11y_info(&hint, &mut node);
    assert_eq!(node.label(), Some("Escape, Back to search"));
}

#[test]
fn the_hint_margin_keeps_the_value_the_mascot_anchors_were_tuned_with() {
    assert_eq!(HINT_CENTER_FROM_RIGHT, 35.2);
    assert_eq!(hint_margin(None), 0.0);
    assert_eq!(hint_margin(Some(48.0)), 48.0 - 35.2);
    // An anchor inside the padding does not push the hint right.
    assert_eq!(hint_margin(Some(10.0)), 0.0);
}

/// The launcher's search row under a parent that centres its text, as on
/// the welcome page's first page, which shows the launcher as a picture.
mod under_a_parent {
    use gpui::{
        App, Context, HeadlessAppContext, Render, Window, WindowAppearance, WindowHandle, px, size,
    };
    use image::RgbaImage;
    use torchsnap_ui::test_support::screenshot::{Scene, capture};
    use torchsnap_ui::theme;

    use super::*;

    /// Which alignment the parent around the search row sets.
    #[derive(Clone, Copy)]
    enum Parent {
        Centred,
        Left,
    }

    struct Frame(Parent);

    impl Render for Frame {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let parent = theme::window_root(cx).w_full();
            let parent = match self.0 {
                Parent::Centred => parent.text_center(),
                Parent::Left => parent.text_left(),
            };
            parent.child(search_row(div().child("gho"), None, "Close"))
        }
    }

    fn picture(parent: Parent, appearance: WindowAppearance) -> RgbaImage {
        capture(Scene::new(
            size(px(440.), px(80.)),
            appearance,
            |_: &mut App| {},
            move |_: &mut Window, cx: &mut App| cx.new(|_| Frame(parent)),
            |_: &mut HeadlessAppContext, _: &WindowHandle<Frame>| {},
        ))
    }

    #[test]
    fn the_search_row_keeps_its_text_left_under_a_centring_parent() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            assert!(
                picture(Parent::Centred, appearance) == picture(Parent::Left, appearance),
                "the {appearance:?} rendering changes under a parent that centres its text"
            );
        }
    }
}
