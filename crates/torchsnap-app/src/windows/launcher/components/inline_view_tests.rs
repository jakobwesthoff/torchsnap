// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::TestAppContext;
use torchsnap_ui_kit::components::MIN_CARD_HEIGHT;
use torchsnap_ui_kit::primitives::{DivProps, IconProps, Sizing, TextProps};
use torchsnap_ui_kit::tokens::IconSize;
use torchsnap_ui_kit::{Dimensions, Icon, Primitive, Size};

use super::*;

fn text(content: &str, color: Color) -> Primitive<String> {
    Primitive::from(TextProps {
        text: torchsnap_ui_kit::text::Block::sanitized(content),
        color,
        ..TextProps::default()
    })
}

fn stack(children: Vec<Primitive<String>>) -> Primitive<String> {
    Primitive::from(DivProps {
        children,
        ..DivProps::default()
    })
}

fn view(content: Primitive<String>) -> InlineView {
    InlineView {
        owner: gid("calculator"),
        key: "result".into(),
        serial: 1,
        title: "4".into(),
        score: 1000,
        actions: Vec::new(),
        content,
        icons: Default::default(),
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

#[test]
fn the_label_is_the_title_and_the_first_secondary_text() {
    let answer = view(stack(vec![
        text("4", Color::Text),
        text("2+2", Color::TextSecondary),
        text("later", Color::TextSecondary),
    ]));
    assert_eq!(label(&answer), "4, 2+2");
    let bare = view(stack(vec![text("4", Color::Text)]));
    assert_eq!(label(&bare), "4");
}

#[test]
fn the_frame_is_a_selectable_option_and_a_stale_one_leaves_the_tree() {
    let answer = view(stack(vec![text("2+2", Color::TextSecondary)]));
    assert_eq!(
        accessible(&answer, true, false),
        Accessible::labelled(Role::ListBoxOption, "4, 2+2").selected(true)
    );
    assert_eq!(
        accessible(&answer, false, true),
        Accessible::labelled(Role::ListBoxOption, "4, 2+2")
            .selected(false)
            .hidden()
    );
}

#[test]
fn the_option_key_cannot_be_a_rows_key() {
    let answer = view(stack(Vec::new()));
    assert_eq!(option_key(&answer), "\u{0}inline/calculator/result");
    // A row's key is `<source>/<id>`, and neither part can start with
    // the NUL the inline's key starts with.
    assert!(!"calculator/\u{0}inline/calculator/result".starts_with('\u{0}'));
}

#[test]
fn picture_icons_are_found_in_tree_order_with_their_side() {
    let icon = |icon: Icon, size: IconSize| {
        Primitive::<String>::from(IconProps {
            icon,
            size,
            color: Color::Text,
            color_in: Default::default(),
            label: None,
        })
    };
    let content = stack(vec![
        icon(Icon::Data("data:a".into()), IconSize::Sm),
        // A Heroicon is drawn from the bundle, not loaded.
        icon(Icon::Hero("star".into()), IconSize::Lg),
        stack(vec![icon(Icon::Asset("b.png".into()), IconSize::Lg)]),
    ]);
    let found = crate::components::gadget_view::owner::tree_icons(&content);
    assert_eq!(
        found,
        [
            (
                Icon::Data("data:a".into()),
                torchsnap_ui::primitive::style::icon_side(IconSize::Sm)
            ),
            (
                Icon::Asset("b.png".into()),
                torchsnap_ui::primitive::style::icon_side(IconSize::Lg)
            ),
        ]
    );
}

/// The renderer's owner of `view`'s tree, selected or not.
fn owner(view: &InlineView, selected: bool) -> Rc<dyn torchsnap_ui::primitive::TreeOwner<String>> {
    Rc::new(
        crate::windows::launcher::gadget_view::inline_owner::InlineOwner {
            markdown: view.markdown.clone(),
            images: Default::default(),
            icons: Default::default(),
            content_prefix: content_prefix(view).into(),
            selected,
            time_source: Arc::new(torchsnap_ui::text::time_format::SystemClock),
        },
    )
}

#[gpui::test]
fn the_frame_draws_its_content_and_reports_its_height(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let measured = Rc::new(Cell::new(0.0_f32));
    let answer = view(Primitive::from(DivProps {
        key: Some("answer".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(30.0),
            },
            ..Sizing::default()
        },
        ..DivProps::default()
    }));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, {
        let measured = measured.clone();
        move || {
            let measured = measured.clone();
            let content = torchsnap_ui::primitive::TreeElement::new(
                render_root(&answer),
                Arc::new(tree(&answer)),
                owner(&answer, false),
            )
            .no_stops()
            .into_any_element();
            InlineFrame::new(Accessible::labelled(Role::ListBoxOption, "4"), content)
                .on_measure(move |height, _, _| measured.set(height))
                .into_any_element()
        }
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("answer").is_some());
    let frame = cx.debug_bounds(FRAME_ID).expect("the frame is drawn");
    // Content shorter than the card's least height takes the least height.
    assert_eq!(f32::from(frame.size.height), MIN_CARD_HEIGHT);
    assert_eq!(measured.get(), MIN_CARD_HEIGHT);
}

/// The tree is an actionable without actions around the card, so a click
/// on it runs nothing of its own, and the renderer names the content's
/// root below the card's box for the content.
#[test]
fn the_tree_wraps_the_card_in_an_actionable_without_actions() {
    let answer = view(stack(vec![text("4", Color::Text)]));
    let tree = tree(&answer);
    let Primitive::Actionable(actionable) = &tree else {
        panic!("the tree is an actionable: {tree:?}");
    };
    assert!(actionable.actions.is_empty());
    assert_eq!(actionable.label.as_str(), "4");
    assert_eq!(content_prefix(&answer), "inline:calculator/inline/#0/#1");
}
