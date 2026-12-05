// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a [`Resolve`] sees of a checked tree: only what the tree keeps,
//! once, and never for a refused tree.

use torchsnap_gadget_ui::model::TreeJson;

use torchsnap_gadget_ui::ui;
use torchsnap_ui_kit::Icon;

use crate::model::{
    Caps, Icons, KeepIcons, Resolve, validate_content_with, validate_inline_with,
    validate_results_with, validate_view_with,
};
use crate::test_support::{content_json, json, view_json};

/// Records each icon and each highlight call, and answers with a number
/// as the icon and the offsets doubled.
#[derive(Default)]
struct Counting {
    icons: Vec<Icon>,
    highlighted: Vec<String>,
}

impl Resolve for Counting {
    type Icon = usize;

    fn icon(&mut self, icon: Icon) -> Option<usize> {
        self.icons.push(icon);
        Some(self.icons.len())
    }

    fn highlights(&mut self, text: &str, offsets: Vec<u32>) -> Vec<u32> {
        self.highlighted.push(text.to_owned());
        offsets.into_iter().map(|offset| offset * 2).collect()
    }
}

fn hero(name: &str) -> Icon {
    Icon::HeroIcon(name.to_owned())
}

fn row_with_accessories(count: usize) -> TreeJson {
    let mut item = ui::item("a", "Alpha")
        .icon(hero("row"))
        .primary("Open", "open");
    for index in 0..count {
        item = item.accessory(ui::Accessory::icon(hero(&format!("accessory-{index}"))));
    }
    view_json(ui::list("Letters").item(item))
}

#[test]
fn a_refused_tree_costs_the_resolver_nothing() {
    let mut resolve = Counting::default();
    let tree = json(r#"{"kind":{"ts.badge":{"label":5}}}"#);
    assert!(validate_view_with(&tree, &Caps::HOST, &mut resolve).is_err());
    assert!(validate_content_with(&tree, &Caps::HOST, &mut resolve).is_err());
    assert!(validate_inline_with(&tree, &Caps::HOST, &mut resolve).is_err());
    assert!(validate_results_with(&tree, &Caps::HOST, &mut resolve).is_err());
    assert!(resolve.icons.is_empty());
    assert!(resolve.highlighted.is_empty());
}

#[test]
fn the_icons_a_view_keeps_are_resolved_once_each() {
    let mut resolve = Counting::default();
    let checked = validate_view_with(&row_with_accessories(1), &Caps::HOST, &mut resolve)
        .expect("a valid view");
    assert_eq!(resolve.icons, vec![hero("row"), hero("accessory-0")]);
    let items = checked.value.collection().expect("a collection").items();
    let item = items[0].item().expect("an item");
    assert_eq!(item.icon(), Some(&1));
}

#[test]
fn an_icon_the_walk_drops_is_never_resolved() {
    let mut resolve = Counting::default();
    validate_view_with(&row_with_accessories(5), &Caps::HOST, &mut resolve).expect("a valid view");
    // A row shows three accessories; the fourth and fifth are dropped.
    assert_eq!(
        resolve.icons,
        vec![
            hero("row"),
            hero("accessory-0"),
            hero("accessory-1"),
            hero("accessory-2"),
        ]
    );
}

#[test]
fn highlights_are_handed_to_the_resolver_with_their_text() {
    let mut resolve = Counting::default();
    let tree = view_json(
        ui::list("Letters").item(
            ui::item("a", "Alpha")
                .title_highlights(vec![0, 2])
                .primary("Open", "open"),
        ),
    );
    let checked = validate_view_with(&tree, &Caps::HOST, &mut resolve).expect("a valid view");
    assert_eq!(resolve.highlighted, vec!["Alpha".to_owned()]);
    let items = checked.value.collection().expect("a collection").items();
    assert_eq!(
        items[0].item().expect("an item").title_highlights(),
        &[0, 4]
    );
}

#[test]
fn a_content_tree_resolves_its_icons() {
    let mut resolve = Counting::default();
    let content = content_json(ui::vstack().child(ui::icon(hero("star"))));
    validate_content_with(&content, &Caps::HOST, &mut resolve).expect("valid content");
    assert_eq!(resolve.icons, vec![hero("star")]);
}

#[test]
fn keep_icons_leaves_the_icons_as_written() {
    let content = content_json(ui::icon(hero("star")));
    let checked =
        validate_content_with(&content, &Caps::HOST, &mut KeepIcons).expect("valid content");
    let plain = crate::model::validate_content(&content, &Caps::HOST).expect("valid content");
    assert_eq!(format!("{:?}", checked.value), format!("{:?}", plain.value));
}

#[test]
fn icons_resolves_with_the_closure_and_may_drop_an_icon() {
    let content = content_json(ui::icon(hero("star")));
    let mut seen = 0;
    let mut resolve = Icons::new(|_| {
        seen += 1;
        None::<u8>
    });
    validate_content_with(&content, &Caps::HOST, &mut resolve).expect("valid content");
    assert_eq!(seen, 1);
}
