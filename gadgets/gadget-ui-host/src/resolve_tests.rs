// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a [`Resolve`] sees of checked rows: the icons of the rows kept,
//! once each, and nothing of a refused tree.

use torchsnap_ui_kit::Icon;

use crate::model::{Caps, Icons, KeepIcons, Resolve, validate_results_with};
use crate::test_support::json;

/// Records each icon and answers with its number.
#[derive(Default)]
struct Counting {
    icons: Vec<Icon>,
}

impl Resolve for Counting {
    type Icon = usize;

    fn icon(&mut self, icon: Icon) -> Option<usize> {
        self.icons.push(icon);
        Some(self.icons.len())
    }
}

const TWO_ROWS: &str = r#"{"items":[
    {"item":{"key":"a","title":"A","icon":{"emoji":"🅰"}}},
    {"item":{"key":"b","title":"B","icon":{"emoji":"🅱"}}}
]}"#;

#[test]
fn a_refused_tree_costs_the_resolver_nothing() {
    let mut counting = Counting::default();
    let refused = validate_results_with(&json("{"), &Caps::HOST, &mut counting);
    assert!(refused.is_err());
    assert!(counting.icons.is_empty());
}

#[test]
fn the_icon_of_each_row_kept_is_resolved_once() {
    let mut counting = Counting::default();
    let checked =
        validate_results_with(&json(TWO_ROWS), &Caps::HOST, &mut counting).expect("valid rows");
    assert_eq!(
        counting.icons,
        [Icon::Emoji("🅰".into()), Icon::Emoji("🅱".into())]
    );
    let icons: Vec<Option<&usize>> = checked.value.items().iter().map(|row| row.icon()).collect();
    assert_eq!(icons, [Some(&1), Some(&2)]);
}

#[test]
fn a_dropped_row_s_icon_is_never_resolved() {
    let mut counting = Counting::default();
    let rows = r#"{"items":[
        {"item":{"key":"a","title":"A","icon":{"emoji":"🅰"}}},
        {"item":{"key":" ","title":"Dropped","icon":{"emoji":"🅱"}}}
    ]}"#;
    validate_results_with(&json(rows), &Caps::HOST, &mut counting).expect("valid rows");
    assert_eq!(counting.icons, [Icon::Emoji("🅰".into())]);
}

#[test]
fn keep_icons_leaves_the_icons_as_written() {
    let checked =
        validate_results_with(&json(TWO_ROWS), &Caps::HOST, &mut KeepIcons).expect("valid rows");
    assert_eq!(
        checked.value.items()[0].icon(),
        Some(&Icon::Emoji("🅰".into()))
    );
}

#[test]
fn icons_resolves_with_the_closure_and_may_drop_an_icon() {
    let mut resolve = Icons::new(|icon: Icon| match icon {
        Icon::Emoji(glyph) if glyph == "🅰" => Some(glyph),
        _ => None,
    });
    let checked =
        validate_results_with(&json(TWO_ROWS), &Caps::HOST, &mut resolve).expect("valid rows");
    let icons: Vec<Option<&String>> = checked.value.items().iter().map(|row| row.icon()).collect();
    assert_eq!(icons, [Some(&"🅰".to_owned()), None], "the row stays");
}
