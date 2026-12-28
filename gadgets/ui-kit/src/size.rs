// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout sizes. A gadget gives them in points, as a share of the parent
//! or as `auto`; the look (text sizes, colours, radii) stays in tokens.

use serde::{Deserialize, Serialize};

/// A size of the layout: a basis, a width or height, a minimum or
/// maximum. On the wire `"auto"`, `{"points": 12}` or `{"fraction": 0.5}`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    /// What the layout engine makes of it: the content's size, no limit
    /// for a maximum, the flex default for a basis.
    #[default]
    Auto,
    /// Points, which the host scales with the display.
    Points(f32),
    /// A share of the parent's size, from 0 to 1.
    Fraction(f32),
}

/// A gap or a padding: a [`Size`] that cannot be `auto`, and no space
/// unless given.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    Points(f32),
    Fraction(f32),
}

impl Default for Space {
    fn default() -> Self {
        Space::Points(0.0)
    }
}

/// A pair of sizes, one per axis, such as a minimum width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(
        serialize = "T: Serialize + Default + PartialEq",
        deserialize = "T: Deserialize<'de> + Default"
    )
)]
pub struct Dimensions<T> {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub width: T,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub height: T,
}

/// One value per side, such as a padding or the borders of a `div`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(
        serialize = "T: Serialize + Default + PartialEq",
        deserialize = "T: Deserialize<'de> + Default"
    )
)]
pub struct Edges<T> {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub top: T,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub right: T,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub bottom: T,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub left: T,
}

impl<T: Copy> Edges<T> {
    /// The same value on every side.
    pub fn all(value: T) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// `x` on the left and right, `y` on the top and bottom.
    pub fn symmetric(x: T, y: T) -> Self {
        Self {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }

    /// Each side turned by `side`, such as points into `Space::Points`.
    pub fn map<U>(self, mut side: impl FnMut(T) -> U) -> Edges<U> {
        Edges {
            top: side(self.top),
            right: side(self.right),
            bottom: side(self.bottom),
            left: side(self.left),
        }
    }

    /// The sides with their names, top, right, bottom, left.
    pub fn sides(&self) -> [(&'static str, T); 4] {
        [
            ("top", self.top),
            ("right", self.right),
            ("bottom", self.bottom),
            ("left", self.left),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_edges_give_x_to_the_sides_and_y_to_top_and_bottom() {
        assert_eq!(
            Edges::symmetric(1, 2).sides(),
            [("top", 2), ("right", 1), ("bottom", 2), ("left", 1)]
        );
    }
}
