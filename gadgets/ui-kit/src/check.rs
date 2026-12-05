// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What `PrimitiveProps::check` finds: values the props types cannot rule out,
//! such as a fraction above 1 or a row height of 2 points. The host turns
//! each problem into a diagnostic at the node's path.

use std::ops::RangeInclusive;

use crate::{Size, Space};

/// The largest size in points. No window of the launcher comes near it, so
/// a larger value is a mistake of the gadget.
pub const MAX_POINTS: f32 = 4096.0;

/// The heights of a virtual list's rows and section headers, in points.
pub const ROW_HEIGHT: RangeInclusive<f32> = 16.0..=400.0;

/// The most rows or cells one virtual list or grid sends at a time; the
/// host refuses a tree with more, and asks for the rest by excerpt.
pub const MAX_LIST_ROWS: usize = 512;

/// The minimum width of a virtual grid's cells, in points.
pub const CELL_WIDTH: RangeInclusive<f32> = 16.0..=400.0;

/// A border's width in points.
pub const BORDER_WIDTH: RangeInclusive<f32> = 0.0..=4.0;

/// A width over a height: a virtual grid's cells and a `div`'s aspect.
pub const ASPECT: RangeInclusive<f32> = 0.25..=4.0;

/// The tracks of a grid `div`, and how many of them a child spans.
pub const GRID_TRACKS: RangeInclusive<u16> = 1..=24;

/// One value outside its bounds. `field` is the path inside the props,
/// such as `sizing.min.width`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub field: String,
    pub message: String,
}

/// The problems of one primitive's props.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    problems: Vec<Problem>,
}

impl Report {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn problem(&mut self, field: impl Into<String>, message: impl Into<String>) {
        self.problems.push(Problem {
            field: field.into(),
            message: message.into(),
        });
    }

    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    pub fn into_problems(self) -> Vec<Problem> {
        self.problems
    }

    pub fn is_empty(&self) -> bool {
        self.problems.is_empty()
    }

    pub(crate) fn size(&mut self, field: &str, size: Size) {
        match size {
            Size::Auto => {}
            Size::Points(points) => self.points(field, points),
            Size::Fraction(fraction) => self.fraction(field, fraction),
        }
    }

    pub(crate) fn space(&mut self, field: &str, space: Space) {
        match space {
            Space::Points(points) => self.points(field, points),
            Space::Fraction(fraction) => self.fraction(field, fraction),
        }
    }

    pub(crate) fn points(&mut self, field: &str, points: f32) {
        self.within(field, points, &(0.0..=MAX_POINTS));
    }

    pub(crate) fn fraction(&mut self, field: &str, fraction: f32) {
        self.within(field, fraction, &(0.0..=1.0));
    }

    /// `value` lies in `range`; NaN lies in no range.
    pub(crate) fn within(&mut self, field: &str, value: f32, range: &RangeInclusive<f32>) {
        if !range.contains(&value) {
            self.problem(field, format!("{value} is outside {range:?}"));
        }
    }

    pub(crate) fn within_count(&mut self, field: &str, value: u16, range: &RangeInclusive<u16>) {
        if !range.contains(&value) {
            self.problem(field, format!("{value} is outside {range:?}"));
        }
    }

    /// A grow or shrink factor: finite and not negative.
    pub(crate) fn factor(&mut self, field: &str, factor: f32) {
        if !(factor.is_finite() && factor >= 0.0) {
            self.problem(field, format!("{factor} is not a factor of 0 or more"));
        }
    }

    pub(crate) fn not_blank(&mut self, field: &str, text: &str) {
        if text.trim().is_empty() {
            self.problem(field, "is empty");
        }
    }
}
