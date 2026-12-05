// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{IntoElement, TestAppContext};
use torchsnap_ui_kit::primitives::{ImageSource, MarkdownProps};
use torchsnap_ui_kit::{Icon, Primitive};

use super::*;
use crate::primitive::{Picture, TreeElement};
use crate::test_support::probe;

fn owner() -> Inert {
    Inert {
        documents: DocumentCache::default(),
    }
}

#[test]
fn an_inert_tree_parses_its_markdown_itself() {
    let source = Block::sanitized("Some *text*");
    let document = TreeOwner::<String>::document(&owner(), "root", &source)
        .expect("an inert owner draws the markdown");
    assert_eq!(*document, torchsnap_markdown::parse(&source));
}

#[test]
fn an_inert_tree_has_no_pictures_and_no_state() {
    let owner = owner();
    assert!(matches!(
        TreeOwner::<String>::image(&owner, "root", &ImageSource::Key("shot".into())),
        Picture::Failed
    ));
    assert!(matches!(
        TreeOwner::<String>::icon_image(&owner, &Icon::AssetIcon("icon.png".into()), 16.0),
        Picture::Failed
    ));
    assert_eq!(
        TreeOwner::<String>::actionable_state(&owner, "root"),
        ActionableState::default()
    );
    assert_eq!(TreeOwner::<String>::selected_index(&owner, "root"), None);
}

#[test]
fn the_cache_parses_a_source_once_per_path_and_again_when_it_changes() {
    let cache = DocumentCache::default();
    let source = Block::sanitized("Some *text*");
    let first = cache.document("root/text", &source);
    assert!(
        Arc::ptr_eq(&first, &cache.document("root/text", &source)),
        "the same source at the same path is not parsed again"
    );
    let other_path = cache.document("root/other", &source);
    assert!(
        !Arc::ptr_eq(&first, &other_path),
        "each path has its own document"
    );
    let changed = cache.document("root/text", &Block::sanitized("Other *text*"));
    assert_eq!(
        *changed,
        torchsnap_markdown::parse(&Block::sanitized("Other *text*")),
        "a new source at the path is parsed"
    );
}

#[gpui::test]
fn an_unchanged_inert_tree_parses_its_markdown_once_over_all_its_frames(cx: &mut TestAppContext) {
    let tree = Arc::new(Primitive::<String>::from(MarkdownProps {
        source: Block::sanitized("Some *text*"),
    }));
    // The keyed state of a tree can be read only while a frame is drawn,
    // so the tree's frame hook reads it in every frame.
    let seen: Rc<RefCell<Vec<Vec<Arc<Document>>>>> = Rc::default();
    let reader = Rc::clone(&seen);
    let (_, cx) = probe(cx, move || {
        let reader = Rc::clone(&reader);
        TreeElement::inert("inert", Arc::clone(&tree))
            .on_frame(move |window, cx| {
                let kept = window
                    .use_keyed_state(documents_id("inert"), cx, |_, _| DocumentCache::default())
                    .read(cx)
                    .documents();
                reader.borrow_mut().push(kept);
            })
            .into_any_element()
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let frames = seen.borrow();
    assert!(frames.len() >= 2, "the tree was drawn in two frames");
    for kept in frames.iter() {
        assert_eq!(kept.len(), 1, "each frame has the one document parsed");
        assert!(
            Arc::ptr_eq(&kept[0], &frames[0][0]),
            "no frame parses the markdown again"
        );
    }
}
