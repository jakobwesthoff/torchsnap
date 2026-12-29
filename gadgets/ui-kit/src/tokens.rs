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

/// Where the lines of a text stand in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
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

// =========================================================
// Colours
// =========================================================

/// A colour: of text, an icon, a fill or a border. It is a role the host
/// resolves for the light and the dark appearance, or a step of one of the
/// host's colour scales.
///
/// A role names a job, such as the selected row's fill, and the host may
/// give it different steps in light and in dark. A step is the same step
/// in both appearances, and as every scale has its own values per
/// appearance, the step keeps its job in both: step 12 is
/// dark text in light and light text in dark. The steps' jobs: 1 and 2
/// backgrounds, 3 to 5 the fills of an element at rest, under the pointer
/// and pressed, 6 to 8 borders, 9 and 10 the solid colour and its hover,
/// 11 and 12 text.
///
/// On the wire a role is its name (`"text_muted"`), a step names its scale
/// and the step (`{"accent": 9}`), and a contrast its scale
/// (`{"contrast": "accent"}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    /// Text and icons.
    #[default]
    Text,
    /// Text that supports the main text, such as a subtitle.
    TextSecondary,
    /// Text that steps back, such as a hint.
    TextMuted,
    /// The plain surface, such as the body of a group.
    Surface,
    /// A surface set off from the one around it, such as an image's
    /// margins or a raised card.
    SurfaceSubtle,
    /// A quiet control under the pointer.
    Hover,
    /// A quiet control while it is pressed.
    Active,
    /// The fill of a selected row.
    Selection,
    /// A border or a line, such as a progress track.
    Border,
    /// A quieter line between parts, such as a divider.
    Divider,
    /// The faint fill of a placeholder that stands for content on its way.
    Placeholder,
    /// No colour, but the room: a border edge that takes a colour in one
    /// state keeps its width in the others, so nothing moves.
    Clear,
    /// A step of the neutral grey scale.
    Neutral(Step),
    /// A step of the accent scale.
    Accent(Step),
    /// A step of the scale of errors and destructive actions.
    Danger(Step),
    /// A step of the scale of warnings.
    Warning(Step),
    /// A step of the scale of positive states.
    Success(Step),
    /// A step of the scale of information.
    Info(Step),
    /// Text and icons on step 9 of the scale, such as the label of a
    /// primary button on `Accent(9)`.
    Contrast(Scale),
}

/// A colour scale of the host, by its job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Neutral,
    Accent,
    Danger,
    Warning,
    Success,
    Info,
}

impl Scale {
    /// The colour of step `step` of this scale.
    pub fn step(self, step: Step) -> Color {
        match self {
            Scale::Neutral => Color::Neutral(step),
            Scale::Accent => Color::Accent(step),
            Scale::Danger => Color::Danger(step),
            Scale::Warning => Color::Warning(step),
            Scale::Success => Color::Success(step),
            Scale::Info => Color::Info(step),
        }
    }
}

/// A step of a colour scale, 1 to 12. Decoding refuses any other number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Step(u8);

impl Step {
    /// Step `step`. Fails to compile in a constant, and panics otherwise,
    /// when `step` is not 1 to 12; [`Step::try_from`] checks a number that
    /// comes from outside.
    pub const fn of(step: u8) -> Self {
        assert!(step >= 1 && step <= 12, "a colour step is 1 to 12");
        Self(step)
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for Step {
    type Error = String;

    fn try_from(step: u8) -> Result<Self, Self::Error> {
        if (1..=12).contains(&step) {
            Ok(Self(step))
        } else {
            Err(format!("a colour step is 1 to 12, not {step}"))
        }
    }
}

impl From<Step> for u8 {
    fn from(step: Step) -> Self {
        step.0
    }
}

// =========================================================
// The look of a div
// =========================================================

/// The corner radii, which are all the radii of the host's theme. Like
/// every step of the theme they take the names of the text scale; a kind
/// offers only the steps its theme has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radius {
    /// 4 px.
    Sm,
    /// 6 px.
    Md,
    /// 8 px.
    Lg,
    /// 12 px.
    Xl,
    /// 16 px.
    #[serde(rename = "2xl")]
    TwoXl,
    /// Half the shorter side: a pill or a circle.
    Full,
}

/// Which sides of a `div` have a border. A side left out has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BorderSides {
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub top: bool,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub right: bool,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub bottom: bool,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub left: bool,
}

impl BorderSides {
    /// All four sides.
    pub const ALL: Self = Self {
        top: true,
        right: true,
        bottom: true,
        left: true,
    };

    /// The top side alone.
    pub const TOP: Self = Self {
        top: true,
        ..Self::NONE
    };

    /// The left side alone.
    pub const LEFT: Self = Self {
        left: true,
        ..Self::NONE
    };

    /// No side.
    pub const NONE: Self = Self {
        top: false,
        right: false,
        bottom: false,
        left: false,
    };
}

/// One look of a `div`: what it fills, which sides get a border, how round
/// its corners are. A field left out has none.
///
/// A look has one border colour, as the host draws one per element. It
/// goes on every side unless `border_sides` names some.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Color>,
    /// The sides that have the border: all four when a look sets a border
    /// colour and no sides. A state that sets sides replaces the base
    /// look's, and a state that sets only a colour keeps them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_sides: Option<BorderSides>,
    /// The width in points of every side that has a border, 1 when no
    /// look sets one; a state that leaves it out keeps the base look's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Radius>,
}

impl Style {
    /// This style with the border colour and sides it leaves out taken
    /// from `base`. A state's border is read against the base look's, as a
    /// colour without sides means the sides the base look has.
    pub fn with_border_of(self, base: Style) -> Style {
        Style {
            border: self.border.or(base.border),
            border_sides: self.border_sides.or(base.border_sides),
            ..self
        }
    }

    /// The sides that show a border: none without a colour, else the named
    /// sides, all four when none are named.
    pub fn drawn_border_sides(&self) -> BorderSides {
        match (self.border, self.border_sides) {
            (None, _) => BorderSides::NONE,
            (Some(_), sides) => sides.unwrap_or(BorderSides::ALL),
        }
    }
}

/// The look of a `div` in its base state and, per state, what changes. The
/// state comes from the nearest actionable above the `div`; the host
/// decides which state applies.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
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
    /// While the actionable above is focused and not disabled, the host
    /// draws its focus ring round the `div`: 2 points wide, 2 points
    /// outside its border, with its corners grown by as much. The ring
    /// takes no room, so nothing moves when it shows, and a clipping
    /// ancestor closer than 4 points cuts it. A `div` that clips or
    /// scrolls cannot carry it.
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub focus_ring: bool,
}

/// A value per state, for the parts of a primitive that change with the
/// state of the nearest actionable above it, such as the colour of a text in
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
    /// 16 px.
    Sm,
    /// 20 px.
    #[default]
    Md,
    /// 28 px: the icon of an empty state.
    Lg,
    /// 36 px: the icon of a list entry, as large as the entry's icon box.
    Xl,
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
    /// The child turns. GPUI rotates only SVG, so only an icon with a
    /// Heroicon (`Icon::Hero`) may spin.
    Spin,
}
