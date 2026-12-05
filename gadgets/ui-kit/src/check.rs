// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What `Primitive::check` finds and repairs: values the props types
//! cannot rule out, such as a fraction above 1 or a row height of 2
//! points. Each problem names the value it put in place; the host turns it
//! into a diagnostic at the node's path.

use std::ops::RangeInclusive;

use crate::{Size, Space};

/// The largest size in points. No window of the launcher comes near it, so
/// a larger value is a mistake of the gadget.
pub const MAX_POINTS: f32 = 4096.0;

/// The heights of a virtual list's rows and section headers, in points.
pub const ROW_HEIGHT: RangeInclusive<f32> = 16.0..=400.0;

/// The minimum width of a virtual grid's cells, in points.
pub const CELL_WIDTH: RangeInclusive<f32> = 16.0..=400.0;

/// A virtual grid cell's width over its height.
pub const CELL_ASPECT: RangeInclusive<f32> = 0.25..=4.0;

/// The height of a section header of a virtual collection that has
/// sections but names no height for them.
pub const DEFAULT_SECTION_HEIGHT: f32 = 24.0;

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

    pub(crate) fn size(&mut self, field: &str, size: &mut Size) {
        match size {
            Size::Auto => {}
            Size::Points(points) => self.points(field, points),
            Size::Fraction(fraction) => self.fraction(field, fraction),
        }
    }

    pub(crate) fn space(&mut self, field: &str, space: &mut Space) {
        match space {
            Space::Points(points) => self.points(field, points),
            Space::Fraction(fraction) => self.fraction(field, fraction),
        }
    }

    pub(crate) fn points(&mut self, field: &str, points: &mut f32) {
        self.within(field, points, &(0.0..=MAX_POINTS));
    }

    pub(crate) fn fraction(&mut self, field: &str, fraction: &mut f32) {
        self.within(field, fraction, &(0.0..=1.0));
    }

    /// Puts `value` back into `range`: the nearest end, or the start for
    /// NaN, which lies in no range.
    pub(crate) fn within(&mut self, field: &str, value: &mut f32, range: &RangeInclusive<f32>) {
        if range.contains(value) {
            return;
        }
        let repaired = if value.is_nan() {
            *range.start()
        } else {
            value.clamp(*range.start(), *range.end())
        };
        self.problem(
            field,
            format!("{value} is outside {range:?}, {repaired} is used"),
        );
        *value = repaired;
    }

    pub(crate) fn within_count(
        &mut self,
        field: &str,
        value: &mut u16,
        range: &RangeInclusive<u16>,
    ) {
        if range.contains(value) {
            return;
        }
        let repaired = (*value).clamp(*range.start(), *range.end());
        self.problem(
            field,
            format!("{value} is outside {range:?}, {repaired} is used"),
        );
        *value = repaired;
    }

    /// A grow or shrink factor: finite and not negative, or `default`.
    pub(crate) fn factor(&mut self, field: &str, factor: &mut f32, default: f32) {
        if factor.is_finite() && *factor >= 0.0 {
            return;
        }
        self.problem(
            field,
            format!("{factor} is not a factor of 0 or more, {default} is used"),
        );
        *factor = default;
    }

    pub(crate) fn not_blank(&mut self, field: &str, text: &str) {
        if text.trim().is_empty() {
            self.problem(field, "is empty");
        }
    }
}
