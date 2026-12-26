// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::windows::launcher::CARD_TOP_OFFSET;
use crate::windows::launcher::snow::figure::Stand;
use crate::windows::launcher::snow::profile::Card;

const CEILING: f32 = -CARD_TOP_OFFSET;

fn figure() -> Figure {
    Figure {
        stand: Stand {
            left: 244.0,
            top: -182.0,
            size: 192.0,
            ground: 10.0,
        },
        scale: 1.0,
        feet: (300.0, 380.0),
        surfaces: vec![(0..100).map(|x| (290.0 + x as f32, -150.0)).collect()],
    }
}

fn snow(figure: Option<&Figure>) -> CardSnow<'_> {
    CardSnow {
        card: Card {
            width: 680.0,
            corner_radius: 16.0,
        },
        growth: 1.0,
        noise: Noise::new(7),
        figure,
        parted: false,
    }
}

/// The pixel of `picture` at a point of the card.
fn at(picture: &Picture, scale: f32, x: f32, y: f32) -> [u8; 4] {
    let Area { left, top, .. } = picture.area;
    picture
        .pixels
        .get_pixel(((x - left) * scale) as u32, ((y - top) * scale) as u32)
        .0
}

#[test]
fn a_picture_has_the_pixels_of_its_area_at_the_scale() {
    for scale in [1.0, 2.0] {
        let picture = card_picture(&snow(None), scale);
        assert_eq!(picture.pixels.width() as f32, 680.0 * scale);
        assert_eq!(
            picture.pixels.height() as f32,
            (picture.area.height * scale).round()
        );
    }
}

#[test]
fn snow_is_opaque_and_bright_and_the_rest_is_empty() {
    let picture = card_picture(&snow(None), 2.0);
    let [red, green, blue, alpha] = at(&picture, 2.0, 200.0, -6.0);
    assert_eq!(alpha, 255);
    assert!(
        red > 170 && green > 190 && blue > 215,
        "{red} {green} {blue}"
    );
    assert_eq!(at(&picture, 2.0, 200.0, picture.area.top + 0.5)[3], 0);
}

#[test]
fn no_snow_is_cut_off_by_its_picture() {
    let figure = figure();
    for picture in [
        card_picture(&snow(Some(&figure)), 2.0),
        front_picture(&snow(Some(&figure)), &figure, CEILING, 2.0),
    ] {
        let last = picture.pixels.height() - 1;
        for column in 0..picture.pixels.width() {
            assert!(picture.pixels.get_pixel(column, 0).0[3] < 12);
            assert!(picture.pixels.get_pixel(column, last).0[3] < 40);
        }
    }
}

#[test]
fn the_front_shows_no_seam_to_the_snow_behind_it() {
    let figure = figure();
    let snow = snow(Some(&figure));
    let (behind, front) = (
        card_picture(&snow, 2.0),
        front_picture(&snow, &figure, CEILING, 2.0),
    );
    // Beside the feet, where the front's own rim has ended.
    for x in [250.0, 270.0, 285.0, 395.0, 410.0, 430.0] {
        let y = snow.at(x).lower - 3.0;
        let (front, behind) = (at(&front, 2.0, x, y), at(&behind, 2.0, x, y));
        // The pictures start at different fractions of a pixel.
        let differs = front.iter().zip(&behind).any(|(a, b)| a.abs_diff(*b) > 2);
        assert!(!differs, "{front:?} beside {behind:?} at {x}");
    }
}

#[test]
fn the_front_has_a_cap_and_covers_the_feet() {
    let figure = figure();
    let front = front_picture(&snow(Some(&figure)), &figure, CEILING, 2.0);
    assert_eq!(at(&front, 2.0, 340.0, -153.0)[3], 255);
    assert_eq!(at(&front, 2.0, 340.0, 6.0)[3], 255);
    assert_eq!(at(&front, 2.0, 340.0, -80.0)[3], 0);
}
