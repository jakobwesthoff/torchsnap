// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use image::Rgba;

use super::*;

const SIDE: u32 = 96;
const STAND: Stand = Stand {
    left: 100.0,
    top: -80.0,
    size: 96.0,
    ground: 10.0,
};

/// A picture that is opaque where `inside` says so.
fn picture(inside: impl Fn(u32, u32) -> bool) -> RgbaImage {
    RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        Rgba([90, 60, 30, if inside(x, y) { 255 } else { 0 }])
    })
}

#[test]
fn a_flat_top_holds_one_cap_where_the_figure_is() {
    let block = picture(|x, y| (20..70).contains(&x) && (30..90).contains(&y));
    let figure = Figure::read(&block, STAND);
    let [surface] = figure.surfaces.as_slice() else {
        panic!("one surface, not {}", figure.surfaces.len());
    };
    assert!(surface.iter().all(|&(_, y)| y == -50.0));
    assert!((120.0..124.0).contains(&surface[0].0));
    assert_eq!(figure.feet, (120.0, 169.0));
}

#[test]
fn a_step_in_the_outline_parts_the_snow() {
    let steps = picture(|x, y| (10..85).contains(&x) && y >= if x < 48 { 20 } else { 50 });
    let figure = Figure::read(&steps, STAND);
    let heights: Vec<f32> = figure
        .surfaces
        .iter()
        .map(|run| run[run.len() / 2].1)
        .collect();
    assert_eq!(heights, [-60.0, -30.0]);
}

#[test]
fn a_steep_side_and_a_thin_tip_hold_no_snow() {
    let spike = picture(|x, y| x.abs_diff(48) * 4 <= y);
    assert!(Figure::read(&spike, STAND).surfaces.is_empty());
}

#[test]
fn what_lies_at_the_feet_holds_no_cap() {
    let flat = picture(|_, y| (82..90).contains(&y));
    assert!(Figure::read(&flat, STAND).surfaces.is_empty());
}

#[test]
fn half_transparent_pixels_are_not_the_figure() {
    let glow = RgbaImage::from_pixel(SIDE, SIDE, Rgba([255, 255, 255, 120]));
    let figure = Figure::read(&glow, STAND);
    assert!(figure.surfaces.is_empty());
    assert_eq!(figure.feet, (148.0, 148.0));
}

#[test]
fn the_same_figure_at_half_the_pixels_has_the_same_surface() {
    let of = |side: u32| {
        RgbaImage::from_fn(side, side, |x, y| {
            let inside = (side / 4..side * 3 / 4).contains(&x) && y >= side / 4;
            Rgba([0, 0, 0, if inside { 255 } else { 0 }])
        })
    };
    let (large, small) = (Figure::read(&of(384), STAND), Figure::read(&of(192), STAND));
    assert_eq!(large.surfaces.len(), 1);
    assert_eq!(small.surfaces.len(), 1);
    assert!((large.surfaces[0][0].0 - small.surfaces[0][0].0).abs() <= 1.0);
}
