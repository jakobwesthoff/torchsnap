// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The closed sets a gadget picks from: the layout directions and
//! alignments of a `div`, and the look tokens the host maps to its theme.
//! A gadget never names a colour, a font or a radius in points.

use serde::{Deserialize, Serialize};

// =========================================================
// Layout
// =========================================================

/// How a `div` lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Display {
    /// A flex line along the `div`'s axis.
    #[default]
    Flex,
    Grid(Grid),
}

/// A grid of `count` equal columns or rows: `repeat(count, minmax(min,
/// 1fr))`. Track sizes of their own are not offered.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub tracks: Tracks,
    pub count: u16,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub min: TrackMin,
}

/// How narrow a grid's track may get. GPUI's grid offers these two of
/// CSS's minimums, not a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackMin {
    /// The tracks share the room evenly and may get narrower than their
    /// content.
    #[default]
    Zero,
    /// A track never gets narrower than its widest content.
    Content,
}

/// Whether a grid's `count` counts columns or rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tracks {
    #[default]
    Columns,
    Rows,
}

/// The main axis of a flex `div`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Children side by side, the CSS default.
    #[default]
    Horizontal,
    Vertical,
}

/// Where children sit across the main axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Start,
    Center,
    End,
    /// The CSS default: children fill the cross axis.
    #[default]
    Stretch,
}

/// Where children sit along the main axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// What a `div` does with content larger than itself on one axis. The
/// values are CSS's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverflowMode {
    /// The content shows outside the `div`, the CSS default.
    #[default]
    Visible,
    /// The content is cut at the `div`'s edge and does not scroll.
    Hidden,
    /// The `div` scrolls and shows its scrollbar even when there is
    /// nothing to scroll.
    Scroll,
    /// The `div` scrolls, and its scrollbar shows only when the content is
    /// larger than the `div`.
    Auto,
}

impl OverflowMode {
    /// Whether the `div` scrolls on this axis, which makes it a scroll
    /// container and a tab stop.
    pub fn scrolls(self) -> bool {
        matches!(self, OverflowMode::Scroll | OverflowMode::Auto)
    }
}

/// The overflow of a `div`, per axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overflow {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub x: OverflowMode,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub y: OverflowMode,
}

impl Overflow {
    /// Whether the `div` scrolls on either axis.
    pub fn scrolls(&self) -> bool {
        self.x.scrolls() || self.y.scrolls()
    }
}

// =========================================================
// Text
// =========================================================

/// The text sizes, which are all the text sizes of the host's theme.
/// `Base` is the size of a list title and of running text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    /// 10 px.
    #[serde(rename = "2xs")]
    TwoXs,
    /// 11 px.
    Xs,
    /// 12 px.
    Sm,
    /// 13 px.
    Md,
    /// 14 px.
    #[default]
    Base,
    /// 16 px.
    Lg,
    /// 18 px.
    Xl,
    /// 20 px.
    #[serde(rename = "2xl")]
    TwoXl,
    /// 28 px.
    #[serde(rename = "3xl")]
    ThreeXl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    #[default]
    Regular,
    Medium,
    Semibold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    #[default]
    Sans,
    Mono,
}

/// The colour of text and icons, and the hue of a tinted fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Normal,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

// =========================================================
// The look of a div
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    Subtle,
    Raised,
    Accent,
    /// The fill of a selected row.
    Selection,
    /// The muted fill of a tone, such as a badge's.
    Tint(Tone),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Border {
    Subtle,
    Strong,
    Accent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radius {
    Small,
    Medium,
    /// Half the shorter side: a pill or a circle.
    Full,
}

/// One look of a `div`: what it fills, which sides get a border, how round
/// its corners are. A field left out has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub border: crate::Edges<Option<Border>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Radius>,
}

/// The look of a `div` in its base state and, per state, what changes. The
/// state comes from the nearest actionable above the `div`; the host
/// decides which state applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub base: Style,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<Style>,
}

/// A value per state, for the parts of a primitive that change with the
/// state of the nearest actionable above it, such as the tone of a text in
/// a selected row. A state left out keeps the base value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct States<T> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<T>,
}

// =========================================================
// Other primitives
// =========================================================

/// How a `time` writes its point in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeStyle {
    /// Such as "3 minutes ago", kept current by the host's clock.
    #[default]
    Relative,
    Date,
    DateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconSize {
    Small,
    #[default]
    Regular,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// The whole picture, centred in its box.
    #[default]
    Contain,
    /// The box filled, the picture cropped around its middle.
    Cover,
}

/// What an `animate` does with its child. The host stops every animation
/// under the system's Reduce Motion setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Animation {
    /// The child's opacity rises and falls.
    Pulse,
    /// The child moves across its parent.
    Slide,
    /// The child turns. GPUI rotates only SVG, so only an icon may spin.
    Spin,
}
