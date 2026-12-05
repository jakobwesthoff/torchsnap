// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a frame's owner hands out for an image, and when a frame redraws
//! for a picture it drew on its way.

use super::*;

fn request(source: &str, box_px: (u32, u32)) -> ImageRequest {
    ImageRequest {
        source: ImageSource::Key(source.to_owned()),
        box_px,
        fit: torchsnap_ui::image::Fit::Contain,
    }
}

fn source(key: &str) -> ImageSource {
    ImageSource::Key(key.to_owned())
}

/// The pictures the launcher holds, every one of them failed, which needs
/// no decode.
fn held(requests: &[ImageRequest]) -> Arc<HashMap<ImageRequest, ShownImage>> {
    Arc::new(
        requests
            .iter()
            .map(|request| (request.clone(), ShownImage::Failed))
            .collect(),
    )
}

#[test]
fn an_image_gets_the_picture_of_the_source_it_asks_for_at_the_box_before() {
    let drawn = vec![("cell".into(), request("a", (160, 120)))];
    let pictures = FramePictures::new(drawn, held(&[request("b", (160, 120))]));
    assert!(matches!(
        pictures.get("cell", &source("b")),
        Picture::Failed
    ));
    assert!(
        matches!(pictures.get("cell", &source("a")), Picture::Loading),
        "a's picture is not held"
    );
}

#[test]
fn an_image_at_a_path_the_frame_before_did_not_draw_is_on_its_way() {
    let pictures = FramePictures::new(Vec::new(), held(&[request("a", (160, 120))]));
    assert!(matches!(
        pictures.get("cell", &source("a")),
        Picture::Loading
    ));
}

#[test]
fn a_held_picture_at_a_new_path_was_drawn_late() {
    let now = HashMap::from([("cell".into(), request("a", (160, 120)))]);
    let late = drawn_late(&HashMap::new(), &now, |_| true);
    assert_eq!(late, [("cell".into(), request("a", (160, 120)))]);
    assert!(
        drawn_late(&HashMap::new(), &now, |_| false).is_empty(),
        "nothing held"
    );
}

#[test]
fn a_picture_drawn_from_the_box_before_was_not_late_though_its_box_changed() {
    let before = HashMap::from([("cell".into(), request("a", (160, 120)))]);
    let now = HashMap::from([("cell".into(), request("b", (160, 160)))]);
    let held = [request("b", (160, 120)), request("b", (160, 160))];
    assert!(drawn_late(&before, &now, |request| held.contains(request)).is_empty());
    // Without b at the box before, the frame drew it on its way.
    let late = drawn_late(&before, &now, |request| request == &held[1]);
    assert_eq!(late, [("cell".into(), request("b", (160, 160)))]);
}

#[test]
fn a_late_picture_redraws_once_until_a_new_tree() {
    let late = || vec![(SharedString::from("cell"), request("a", (160, 120)))];
    let mut redraws = LateRedraws::default();
    assert!(redraws.redraw(late()));
    assert!(!redraws.redraw(late()), "once");
    assert!(!redraws.redraw(Vec::new()));
    redraws.forget();
    assert!(redraws.redraw(late()), "again for a new tree");
}
