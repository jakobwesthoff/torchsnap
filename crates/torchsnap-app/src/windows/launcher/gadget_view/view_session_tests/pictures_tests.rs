// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures of a view, and what its frames share.

use super::super::*;
use super::support::*;
use crate::windows::launcher::Launcher;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::{Arc, Mutex};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::{DivProps, ImageSource};
use torchsnap_ui_kit::text::Line;

// =========================================================
// Refused trees, failed calls, ended sessions
// =========================================================

/// `message`, an update, with the session's `images` in place of its own.
fn with_images(message: ViewMessage, images: &[(&str, &[u8])]) -> ViewMessage {
    let ViewMessage::Update {
        session,
        version,
        tree,
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection,
        ..
    } = message
    else {
        unreachable!("built as an update");
    };
    ViewMessage::Update {
        session,
        version,
        tree,
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection,
        images: Arc::new(
            images
                .iter()
                .map(|(key, bytes)| {
                    (
                        ImageSource::Key((*key).to_owned()),
                        crate::ports::launcher::Picture::Held(Arc::from(*bytes)),
                    )
                })
                .collect(),
        ),
    }
}

// =========================================================
// Stored pictures
// =========================================================

#[gpui::test]
fn closing_a_view_lets_go_of_its_stored_pictures(cx: &mut TestAppContext) {
    use torchsnap_base::blob::{Blob, MemoryBlob};
    use torchsnap_ui_kit::primitives::{Alt, ImageProps};

    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let source = ImageSource::Blob("stored".to_owned());
    let blob: Arc<dyn Blob> = Arc::new(MemoryBlob::new(png_of([255, 0, 0, 255])));
    let handle = Arc::downgrade(&blob);
    let mut message = update(
        1,
        1,
        Some(checked(Tree::from(ImageProps {
            source: source.clone(),
            alt: Alt::Decorative,
            fit: Default::default(),
        }))),
        None,
        None,
        0,
    );
    if let ViewMessage::Update { images, .. } = &mut message {
        let picture = crate::ports::launcher::Picture::Stored(blob);
        *images = Arc::new([(source, picture)].into_iter().collect());
    }
    port.deliver(1, message);
    settle(cx);
    assert!(handle.upgrade().is_some(), "the view holds the picture");

    launcher.update(cx, |launcher, cx| launcher.close_view(cx));
    settle(cx);

    assert!(handle.upgrade().is_none(), "the launcher holds the blob");
}

// =========================================================
// Pictures across trees
// =========================================================

/// An 8 by 8 picture of one `colour`, as PNG bytes: square, unlike the
/// 80 by 60 point cells that show it, so a decoded picture that grew its
/// cell would change the box it is decoded for in every frame.
fn png_of(colour: [u8; 4]) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba(colour)))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    png
}

/// An unkeyed 80 by 60 point cell showing the picture `key`, so the cell's
/// path is its position.
fn picture_cell(key: &str) -> Tree {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key(key.to_owned()),
        alt: Alt::Text(Line::sanitized("A picture")),
        fit: Default::default(),
    });
    Tree::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    })
}

/// The first frame of a new tree is drawn by an owner built from the
/// frame before, whose picture at the cell's path was another one. The
/// owner hands out the new source's decode for that box, never the old
/// picture.
#[gpui::test]
fn a_cell_swapped_to_another_decoded_picture_draws_it_in_the_frame_of_the_swap(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui::primitive::{Picture, TreeOwner as _};

    let (red, blue) = (png_of([255, 0, 0, 255]), png_of([0, 0, 255, 255]));
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(
                1,
                1,
                Some(checked(column(vec![picture_cell("a"), picture_cell("b")]))),
                None,
                None,
                0,
            ),
            &[("a", &red), ("b", &blue)],
        ),
    );
    settle(cx);

    let swapped = checked(column(vec![picture_cell("b")]));
    let (drawn, decoded) = launcher.update_in(cx, |launcher, window, cx| {
        let open = launcher.view.as_ref().expect("the view is open");
        let requests = owner::image_requests(&open.keyboard.report, window.scale_factor());
        let shown = launcher
            .content_images
            .read(cx)
            .shown(open.session.gadget(), &open.images);
        let decoded = requests
            .iter()
            .find(|(path, _)| path.as_ref() == "view:1/#0/#1/#0")
            .and_then(|(_, request)| match shown.get(request) {
                Some(crate::components::gadget_view::owner::ShownImage::Ready(picture)) => {
                    Some(Arc::clone(picture))
                }
                _ => None,
            })
            .expect("the second cell's picture is decoded");
        let owner = launcher.view_owner(cx.weak_entity(), 2, swapped, window, cx);
        let drawn = owner.image("view:1/#0/#0/#0", &ImageSource::Key("b".into()));
        (drawn, decoded)
    });
    assert!(
        matches!(&drawn, Picture::Ready(picture) if Arc::ptr_eq(picture, &decoded)),
        "the first cell draws b's decode, not a's: {drawn:?}"
    );
}

/// A picture the launcher already holds, decoded or failed, shows in the
/// frame after the one that first drew its box, without waiting for an
/// unrelated redraw. A source the session holds no bytes of has failed at
/// once, so its placeholder shows still and in full.
#[gpui::test]
fn a_picture_already_known_shows_in_the_frame_after_its_first(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(
                1,
                1,
                Some(checked(column(vec![picture_cell("never-sent")]))),
                None,
                None,
                0,
            ),
            &[],
        ),
    );
    cx.run_until_parked();

    let tint = cx.update(|_, cx| {
        torchsnap_ui::theme::palette(cx)
            .placeholder
            .opacity(torchsnap_ui::loading::SKELETON_OPACITY)
    });
    let failed_shows = cx.update(|window, _| {
        torchsnap_ui::test_support::quads::painted_quads(window)
            .iter()
            .any(|quad| quad.background.as_solid() == Some(tint))
    });
    assert!(failed_shows, "the failed picture's placeholder shows");
}

// =========================================================
// What a frame of the view shares
// =========================================================

/// A clock that notes, whenever a frame asks it the time, how many hold
/// the tree it was given.
#[derive(Default)]
struct SharingClock {
    tree: Mutex<Option<Arc<Primitive<String>>>>,
    holders: Mutex<Vec<usize>>,
}

impl torchsnap_ui::text::time_format::TimeSource for SharingClock {
    fn now(&self) -> torchsnap_ui::text::time_format::Now {
        if let Some(tree) = &*self.tree.lock().expect("not poisoned") {
            self.holders
                .lock()
                .expect("not poisoned")
                .push(Arc::strong_count(tree));
        }
        torchsnap_ui::text::time_format::Now {
            unix_seconds: 1_764_201_600,
            utc_offset_seconds: 0,
        }
    }
}

/// A date, which a frame writes out with the owner's clock as it draws it.
fn a_date() -> Tree {
    Tree::from(torchsnap_ui_kit::primitives::TimeProps {
        unix_seconds: 1_764_201_600,
        style: torchsnap_ui_kit::tokens::TimeStyle::Date,
        ..Default::default()
    })
}

#[gpui::test]
fn a_frame_of_the_view_draws_the_hosts_tree_without_copying_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    let clock = Arc::new(SharingClock::default());
    launcher.update(cx, |launcher, _| launcher.time_source = clock.clone());
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![a_date()]))), None, None, 0),
    );
    settle(cx);

    let tree = launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        let (_, tree) = open.tree.as_ref().expect("a tree");
        Arc::clone(&tree.tree)
    });
    let between_frames = Arc::strong_count(&tree);
    *clock.tree.lock().expect("not poisoned") = Some(tree);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let holders = clock.holders.lock().expect("not poisoned").clone();
    assert!(!holders.is_empty(), "a frame drew the date");
    assert!(
        holders.iter().all(|&holders| holders == between_frames + 1),
        "the frame's element holds the launcher's tree, {between_frames} holders \
         between frames: {holders:?}"
    );
}

#[gpui::test]
fn a_views_picture_icons_are_walked_once_per_tree(cx: &mut TestAppContext) {
    let icon = |file: &str| {
        Tree::from(torchsnap_ui_kit::primitives::IconProps {
            icon: torchsnap_ui_kit::Icon::Asset(file.into()),
            size: torchsnap_ui_kit::tokens::IconSize::Lg,
            color: torchsnap_ui_kit::tokens::Color::Text,
            color_in: Default::default(),
            label: None,
        })
    };
    let icons = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            Arc::clone(&launcher.view.as_ref().expect("the view is open").tree_icons)
        })
    };
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![icon("a.png")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    let first = icons(&launcher, cx);
    assert_eq!(
        first
            .iter()
            .map(|(icon, side)| (format!("{icon:?}"), *side))
            .collect::<Vec<_>>(),
        [(r#"Asset("a.png")"#.to_owned(), 28.0)]
    );

    cx.update(|window, _| window.refresh());
    settle(cx);
    assert!(
        Arc::ptr_eq(&first, &icons(&launcher, cx)),
        "the frames share one walk"
    );

    port.deliver(
        1,
        update(
            1,
            2,
            Some(checked(column(vec![icon("b.png")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    let second = icons(&launcher, cx);
    assert_eq!(second.len(), 1);
    assert_ne!(second[0].0, first[0].0, "a new tree is walked again");
}

// =========================================================
// Pictures of a session
// =========================================================

#[gpui::test]
fn every_update_brings_the_images_the_view_draws_now(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(1, 1, Some(tree(&["milk"])), None, None, 0),
            &[("photo", &[1])],
        ),
    );
    cx.run_until_parked();
    // Bytes can arrive with an update that brings no new tree.
    port.deliver(
        1,
        with_images(
            update(1, 1, None, None, None, 0),
            &[("photo", &[1]), ("later", &[2])],
        ),
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        let mut keys: Vec<String> = open
            .images
            .keys()
            .map(|source| format!("{source:?}"))
            .collect();
        keys.sort();
        assert_eq!(keys, [r#"Key("later")"#, r#"Key("photo")"#]);
    });
}

#[gpui::test]
fn a_picture_the_session_sent_is_decoded_and_drawn_in_the_view(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key("photo".into()),
        alt: Alt::Text(Line::sanitized("A cat")),
        fit: Default::default(),
    });
    // A box of its own, so the picture has a size to be decoded for.
    let frame = Tree::from(DivProps {
        key: Some("photo".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(8, 8))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(1, 1, Some(checked(column(vec![frame]))), None, None, 0),
            &[("photo", &png)],
        ),
    );
    // The first frame lays out the picture's box, the next asks for its
    // decode, and the decode's end draws it.
    settle(cx);

    let scale = cx.update(|window, _| window.scale_factor());
    let decoded = launcher.read_with(cx, |launcher, cx| {
        let open = launcher.view.as_ref().expect("the view is open");
        let requests = owner::image_requests(&open.keyboard.report, scale);
        let shown = launcher
            .content_images
            .read(cx)
            .shown(open.session.gadget(), &open.images);
        owner::FramePictures::new(requests, shown)
            .get("view:1/#0/photo/#0", &ImageSource::Key("photo".into()))
    });
    assert!(
        matches!(decoded, torchsnap_ui::primitive::Picture::Ready(_)),
        "the picture is decoded for the box it is drawn in: {decoded:?}"
    );
}

#[gpui::test]
fn a_picture_the_session_holds_no_bytes_for_keeps_the_still_placeholder(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key("never-sent".into()),
        alt: Alt::Text(Line::sanitized("A cat")),
        fit: Default::default(),
    });
    let frame = Tree::from(DivProps {
        key: Some("photo".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![frame]))), None, None, 0),
    );
    settle(cx);

    // No wait passed: a picture that does not come shows its placeholder
    // at once, and it does not pulse.
    let tint = cx.update(|_, cx| {
        torchsnap_ui::theme::palette(cx)
            .placeholder
            .opacity(torchsnap_ui::loading::SKELETON_OPACITY)
    });
    let frame = cx.debug_bounds("photo").expect("laid out");
    let painted: Vec<_> = cx.update(|window, _| {
        let scale = window.scale_factor();
        torchsnap_ui::test_support::quads::painted_quads(window)
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(tint))
            .map(|quad| quad.bounds.size.width.0 / scale)
            .collect()
    });
    assert_eq!(painted, [f32::from(frame.size.width)]);
}
