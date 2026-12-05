// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn owner() -> impl TreeOwner<String> {
    Inert
}

#[test]
fn an_inert_tree_parses_its_markdown_itself() {
    let source = Block::sanitized("Some *text*");
    let document = owner()
        .document("root", &source)
        .expect("an inert owner draws the markdown");
    assert_eq!(*document, torchsnap_markdown::parse(&source));
}

#[test]
fn an_inert_tree_has_no_pictures_and_no_state() {
    let owner = owner();
    assert!(matches!(
        owner.image("root", &ImageSource::Key("shot".into())),
        Picture::Failed
    ));
    assert!(matches!(
        owner.icon_image(&Icon::AssetIcon("icon.png".into()), 16.0),
        Picture::Failed
    ));
    assert_eq!(owner.actionable_state("root"), ActionableState::default());
    assert_eq!(owner.selected_index("root"), None);
}
