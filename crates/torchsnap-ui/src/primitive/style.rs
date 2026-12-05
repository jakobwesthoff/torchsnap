// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tokens of the primitives mapped to the theme, and their layout
//! props applied to a GPUI `Div`. Every colour, size and radius comes from
//! the theme's palette, scales and metrics; a primitive names none of its
//! own.

use gpui::{
    AbsoluteLength, DefiniteLength, Div, FontWeight, Hsla, Length, Pixels, Styled, px, relative,
};
use torchsnap_ui_kit::primitives::{Layout, Sizing};
use torchsnap_ui_kit::tokens::{
    Align, Axis, Color, Display, Family, IconSize, Justify, Radius, Scale, Step, Style, TextSize,
    TrackMin, Tracks, Weight,
};
use torchsnap_ui_kit::{Size, Space};

use crate::theme::{Appearance, Theme, radix};

// =========================================================
// Colours
// =========================================================

/// The colour of `color` in the theme's appearance: a role from the
/// theme's palette, a step from its scale for the appearance. Every text,
/// icon, fill and border of a primitive takes its colour here.
pub fn colour(color: Color, theme: &Theme) -> Hsla {
    let palette = &theme.colors;
    let dark = theme.appearance == Appearance::Dark;
    match color {
        Color::Text => palette.text,
        Color::TextSecondary => palette.text_secondary,
        Color::TextMuted => palette.text_muted,
        Color::Surface => palette.surface,
        Color::SurfaceSubtle => palette.surface_subtle,
        Color::Hover => palette.hover,
        Color::Active => palette.active,
        Color::Selection => palette.selection,
        Color::Border => palette.border,
        Color::Divider => palette.divider,
        // The skeleton tint of the host's own placeholders, a tint of the
        // placeholder text, which is fainter than the muted text.
        Color::Placeholder => tint(palette.placeholder, crate::loading::SKELETON_OPACITY),
        Color::Clear => gpui::transparent_black(),
        Color::Neutral(step) => radix::NEUTRAL.step(step.get(), dark),
        Color::Accent(step) => radix::ACCENT.step(step.get(), dark),
        Color::Danger(step) => radix::DANGER.step(step.get(), dark),
        Color::Warning(step) => radix::WARNING.step(step.get(), dark),
        Color::Success(step) => radix::SUCCESS.step(step.get(), dark),
        Color::Info(step) => radix::INFO.step(step.get(), dark),
        Color::Contrast(scale) => scale_of(scale).contrast(),
    }
}

/// `color` at `strength` of its own opacity, 0 to 1: the faint wash of a
/// colour that a banner, a badge, a pill or a hover fill is made of. The
/// colour's hue and saturation stay, so a wash of a translucent colour is
/// as much fainter again. Every such fill takes its colour here, so the
/// strengths in use read side by side.
pub fn tint(color: Hsla, strength: f32) -> Hsla {
    color.opacity(strength)
}

/// How a scale writes and fills: the colour of text in it and the solid
/// hue that its tints and outlines are made of. They are one step for a
/// success, a warning and a neutral and two for an accent, a danger and an
/// info, whose text takes step 11 and whose fills step 9. A badge and a
/// banner both take their colours from here.
pub fn ink(scale: Scale) -> (Color, Color) {
    let (text, hue) = match scale {
        Scale::Neutral | Scale::Success => (11, 11),
        Scale::Warning => (9, 9),
        Scale::Accent | Scale::Danger | Scale::Info => (11, 9),
    };
    let (text, hue) = (Step::of(text), Step::of(hue));
    match scale {
        Scale::Neutral => (Color::Neutral(text), Color::Neutral(hue)),
        Scale::Accent => (Color::Accent(text), Color::Accent(hue)),
        Scale::Danger => (Color::Danger(text), Color::Danger(hue)),
        Scale::Warning => (Color::Warning(text), Color::Warning(hue)),
        Scale::Success => (Color::Success(text), Color::Success(hue)),
        Scale::Info => (Color::Info(text), Color::Info(hue)),
    }
}

fn scale_of(scale: Scale) -> &'static radix::Scale {
    match scale {
        Scale::Neutral => &radix::NEUTRAL,
        Scale::Accent => &radix::ACCENT,
        Scale::Danger => &radix::DANGER,
        Scale::Warning => &radix::WARNING,
        Scale::Success => &radix::SUCCESS,
        Scale::Info => &radix::INFO,
    }
}

// =========================================================
// Text
// =========================================================

pub fn font_weight(weight: Weight) -> FontWeight {
    match weight {
        Weight::Regular => FontWeight::NORMAL,
        Weight::Medium => FontWeight::MEDIUM,
        Weight::Semibold => FontWeight::SEMIBOLD,
    }
}

/// The text props every text-like primitive shares, applied to its box.
pub fn text_style(
    element: Div,
    size: TextSize,
    weight: Weight,
    family: Family,
    colour: Hsla,
    theme: &Theme,
) -> Div {
    let metrics = theme.metrics.text(size);
    let element = element
        .text_size(metrics.size)
        .line_height(metrics.line_height)
        .font_weight(font_weight(weight))
        .text_color(colour);
    match family {
        Family::Sans => element,
        Family::Mono => element.font_family(theme.fonts.mono),
    }
}

/// The side of an icon's box in points.
pub fn icon_side(size: IconSize) -> f32 {
    match size {
        IconSize::Sm => 16.0,
        IconSize::Md => crate::icon::Icon::DEFAULT_SIZE,
        IconSize::Lg => 28.0,
        IconSize::Xl => 36.0,
    }
}

/// The font size of an emoji in an icon's box. An `xl` emoji takes the
/// whole side, so in a list entry it fills the icon box as a glyph and a
/// picture do. A large one takes 24 points beside a large glyph's 28, and
/// a smaller one 80 % of its side.
pub fn emoji_size(size: IconSize) -> f32 {
    match size {
        IconSize::Xl => icon_side(IconSize::Xl),
        IconSize::Lg => 24.0,
        smaller => icon_side(smaller) * 0.8,
    }
}

/// The side of the box an emoji of an icon of `size` clips at: half as
/// large again as the emoji, so one emoji's ink stays whole.
pub fn emoji_clip_side(size: IconSize) -> f32 {
    emoji_size(size) * 1.5
}

// =========================================================
// Layout
// =========================================================

pub fn length(size: Size) -> Length {
    match size {
        Size::Auto => Length::Auto,
        Size::Points(points) => px(points).into(),
        Size::Fraction(fraction) => relative(fraction).into(),
    }
}

pub fn definite(space: Space) -> DefiniteLength {
    match space {
        Space::Points(points) => DefiniteLength::Absolute(AbsoluteLength::Pixels(px(points))),
        Space::Fraction(fraction) => DefiniteLength::Fraction(fraction),
    }
}

/// How a `div` places its children.
pub fn apply_layout<E: Styled>(element: E, layout: &Layout) -> E {
    let element = match layout.display {
        Display::Flex => match layout.axis {
            Axis::Horizontal => element.flex().flex_row(),
            Axis::Vertical => element.flex().flex_col(),
        },
        Display::Grid(grid) => {
            let element = element.grid();
            match (grid.tracks, grid.min) {
                (Tracks::Columns, TrackMin::Zero) => element.grid_cols(grid.count),
                (Tracks::Columns, TrackMin::Content) => element.grid_cols_min_content(grid.count),
                (Tracks::Rows, TrackMin::Zero) => element.grid_rows(grid.count),
                (Tracks::Rows, TrackMin::Content) => element.grid_rows_min_content(grid.count),
            }
        }
    };
    let element = match layout.align {
        Align::Start => element.items_start(),
        Align::Center => element.items_center(),
        Align::End => element.items_end(),
        Align::Stretch => element.items_stretch(),
    };
    let element = match layout.justify {
        Justify::Start => element.justify_start(),
        Justify::Center => element.justify_center(),
        Justify::End => element.justify_end(),
        Justify::SpaceBetween => element.justify_between(),
        Justify::SpaceAround => element.justify_around(),
    };
    let element = if layout.wrap {
        element.flex_wrap()
    } else {
        element
    };
    let element = element.gap(definite(layout.gap));
    let element = match layout.row_gap {
        Some(row_gap) => element.gap_y(definite(row_gap)),
        None => element,
    };
    let padding = layout.padding;
    element
        .pt(definite(padding.top))
        .pr(definite(padding.right))
        .pb(definite(padding.bottom))
        .pl(definite(padding.left))
}

/// How a `div` sizes itself in its parent, whose grid tracks, if it is a
/// grid, are `grid`. The span and the start apply along those tracks
/// only: in CSS's grid a placement on the other axis is no default, so a
/// span of two columns would also take two rows. A flex parent places by
/// neither.
pub fn apply_sizing<E: Styled>(element: E, sizing: &Sizing, grid: Option<Tracks>) -> E {
    let mut element = element
        .flex_grow(sizing.grow)
        .flex_shrink(sizing.shrink)
        .flex_basis(length(sizing.basis))
        .w(length(sizing.size.width))
        .h(length(sizing.size.height))
        .min_w(length(sizing.min.width))
        .min_h(length(sizing.min.height));
    // A maximum of `auto` is no limit, which GPUI has as no value at all.
    if sizing.max.width != Size::Auto {
        element = element.max_w(length(sizing.max.width));
    }
    if sizing.max.height != Size::Auto {
        element = element.max_h(length(sizing.max.height));
    }
    if let Some(aspect) = sizing.aspect {
        element = element.aspect_ratio(aspect);
    }
    apply_placement(element, sizing, grid)
}

/// The grid placement of `sizing`, the span and the start, along the
/// parent's tracks `grid`.
pub fn apply_placement<E: Styled>(element: E, sizing: &Sizing, grid: Option<Tracks>) -> E {
    let Some(tracks) = grid else {
        return element;
    };
    let mut element = element;
    if sizing.span != 1 {
        element = match tracks {
            Tracks::Columns => element.col_span(sizing.span),
            Tracks::Rows => element.row_span(sizing.span),
        };
    }
    if let Some(start) = sizing.start {
        // `check` keeps the line within 1 to 25.
        let start = i16::try_from(start).unwrap_or(i16::MAX);
        element = match tracks {
            Tracks::Columns => element.col_start(start),
            Tracks::Rows => element.row_start(start),
        };
    }
    element
}

/// Sizes the one child of a column, the element of an `actionable` or an
/// `animate` that took over the child's sizing, to fill it: along the
/// column it grows and shrinks to the column's height, down to nothing,
/// and across it the column stretches it. Where the column takes its size
/// from the child, the child keeps its own.
pub fn fill_wrapper<E: Styled>(element: E) -> E {
    element
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .flex_basis(Length::Auto)
        .min_h(px(0.0))
}

/// One look of a `div`: its fill, borders and radius. Sides with
/// different border tokens take the colour of the first side that has
/// one, since GPUI draws one border colour per element.
pub fn apply_style<E: Styled>(element: E, style: &Style, theme: &Theme) -> E {
    let mut element = element;
    if let Some(fill) = style.fill {
        element = element.bg(colour(fill, theme));
    }
    let border = style.border;
    // `check` holds a width within 0 to 4 points.
    let width = px(style.border_width.unwrap_or(BORDER_WIDTH));
    if border.top.is_some() {
        element = element.border_t(width);
    }
    if border.right.is_some() {
        element = element.border_r(width);
    }
    if border.bottom.is_some() {
        element = element.border_b(width);
    }
    if border.left.is_some() {
        element = element.border_l(width);
    }
    if let Some(token) = [border.top, border.right, border.bottom, border.left]
        .into_iter()
        .flatten()
        .next()
    {
        element = element.border_color(colour(token, theme));
    }
    match style.radius.map(|radius| corner_radius(radius, theme)) {
        None => element,
        Some(Some(radius)) => element.rounded(radius),
        Some(None) => element.rounded_full(),
    }
}

/// The width of a border whose look sets none.
pub const BORDER_WIDTH: f32 = 1.0;

/// The corner radius of `radius` in the theme, `None` for `full`, which is
/// half the shorter side.
pub fn corner_radius(radius: Radius, theme: &Theme) -> Option<Pixels> {
    let metrics = &theme.metrics;
    match radius {
        Radius::Sm => Some(metrics.radius_sm),
        Radius::Md => Some(metrics.radius_md),
        Radius::Lg => Some(metrics.radius_lg),
        Radius::Xl => Some(metrics.radius_xl),
        Radius::Full => None,
    }
}
