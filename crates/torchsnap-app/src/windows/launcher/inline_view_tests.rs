// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui::{self, Gap, Tone};
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::Icons;

use super::*;
use torchsnap_gadget_ui_host::ValidateContent as _;

fn text(content: &str, tone: Tone) -> model::Content {
    ui::text(content).tone(tone).into()
}

fn stack(children: Vec<model::Content>) -> model::Content {
    ui::vstack().gap(Gap::Medium).children(children).into()
}

/// `content` as the host's validator passes it, with each icon
/// resolved by `resolve`.
fn valid(
    content: model::Content,
    resolve: &mut impl FnMut(Icon) -> Option<EntryIcon>,
) -> InlineContent {
    content
        .validate_resolving(&mut Icons::new(resolve))
        .expect("the content is valid")
        .value
}

fn view(content: model::Content) -> InlineView {
    InlineView {
        owner: "calculator".into(),
        key: "result".into(),
        serial: 1,
        title: "4".into(),
        score: 1000,
        actions: Vec::new(),
        content: valid(content, &mut |_| None),
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

#[test]
fn the_label_is_the_title_and_the_first_muted_text() {
    let answer = view(stack(vec![
        text("4", Tone::Accent),
        text("2+2", Tone::Muted),
        text("later", Tone::Muted),
    ]));
    assert_eq!(label(&answer), "4, 2+2");
    let bare = view(stack(vec![text("4", Tone::Normal)]));
    assert_eq!(label(&bare), "4");
}

#[test]
fn the_frame_is_a_selectable_option_and_a_stale_one_leaves_the_tree() {
    let answer = view(stack(vec![text("2+2", Tone::Muted)]));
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
fn icons_are_found_depth_first_with_their_size() {
    let icon = |name: &str| ui::icon(Icon::HeroIcon(name.into()));
    let content = stack(vec![
        icon("a").small().into(),
        stack(vec![icon("b").into(), icon("gone").small().into()]),
    ]);
    // The resolver drops `gone` as the host drops an icon that fails
    // its gate: the node stays and has no icon.
    let content = valid(content, &mut |icon| match icon {
        Icon::HeroIcon(name) if name != "gone" => Some(EntryIcon::HeroIcon(name)),
        _ => None,
    });
    let found: Vec<(String, f32)> = icons(&content)
        .into_iter()
        .map(|(icon, size)| (format!("{icon:?}"), icon_points(size)))
        .collect();
    assert_eq!(
        found,
        [
            (format!("{:?}", EntryIcon::HeroIcon("a".into())), 16.0),
            (format!("{:?}", EntryIcon::HeroIcon("b".into())), 20.0),
        ]
    );
}
