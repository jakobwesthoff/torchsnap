// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tokens of the primitives mapped to the theme, and their layout
//! props applied to a GPUI `Div`. Every colour, size and radius comes from
//! `Palette` and `Metrics`; a primitive names none of its own.

use gpui::{AbsoluteLength, DefiniteLength, Div, FontWeight, Hsla, Length, Styled, px, relative};
use torchsnap_ui_kit::primitives::{Layout, Sizing};
use torchsnap_ui_kit::tokens::{
    Align, Axis, Border, BorderWidth, Display, Family, Fill, IconSize, Justify, Radius, Style,
    TextSize, Tone, TrackMin, Tracks, Weight,
};
use torchsnap_ui_kit::{Size, Space};

use crate::text::label::TextStep;
use crate::theme::{Metrics, Palette, Theme};

// =========================================================
// Colours
// =========================================================

/// The colour of a text in `tone`. Warning text takes the primary text
/// colour: the amber reaches 2.13:1 on the light surface, too little for
/// text, so only an icon carries it.
pub fn text_colour(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Warning => palette.text_primary,
        other => tone_colour(other, palette),
    }
}

/// The colour of an icon in `tone`, and the hue of a tinted fill.
pub fn tone_colour(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Normal => palette.text_primary,
        Tone::Muted => palette.text_secondary,
        Tone::Accent => palette.accent,
        Tone::Success => palette.success,
        Tone::Warning => palette.warning,
        Tone::Danger => palette.error,
        Tone::OnAccent => palette.on_accent,
    }
}

pub fn fill_colour(fill: Fill, palette: &Palette) -> Hsla {
    match fill {
        Fill::Subtle => palette.surface_inset,
        Fill::Raised => palette.surface_group,
        Fill::Surface => palette.surface,
        Fill::Line => palette.border,
        Fill::Hover => palette.surface_hover,
        Fill::Active => palette.surface_active,
        Fill::Accent => palette.accent,
        Fill::AccentHover => palette.accent_hover,
        Fill::Danger => palette.error,
        Fill::Selection => palette.selection,
        // The skeleton tint of the host's own placeholders.
        Fill::Placeholder => palette.text_muted.opacity(crate::loading::SKELETON_OPACITY),
        // The faint tint a badge has: its tone at 15 %. A muted or normal
        // tint is the secondary text's, as on a neutral badge.
        Fill::Tint(tone) => {
            let hue = match tone {
                Tone::Normal | Tone::Muted => palette.text_secondary,
                other => tone_colour(other, palette),
            };
            hue.opacity(0.15)
        }
    }
}

pub fn border_colour(border: Border, palette: &Palette) -> Hsla {
    match border {
        Border::Subtle => palette.border_divider,
        Border::Strong => palette.border,
        Border::Accent => palette.accent,
        Border::Clear => gpui::transparent_black(),
    }
}

// =========================================================
// Text
// =========================================================

pub fn text_step(size: TextSize) -> TextStep {
    match size {
        TextSize::TwoXs => TextStep::TwoXs,
        TextSize::Xs => TextStep::Xs,
        TextSize::Sm => TextStep::Sm,
        TextSize::Md => TextStep::Md,
        TextSize::Base => TextStep::Base,
        TextSize::Lg => TextStep::Lg,
        TextSize::Xl => TextStep::Xl,
        TextSize::TwoXl => TextStep::TwoXl,
        TextSize::ThreeXl => TextStep::ThreeXl,
    }
}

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
    let step = text_step(size).of(&theme.metrics);
    let element = element
        .text_size(step.size)
        .line_height(step.line_height)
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
        IconSize::Small => 16.0,
        IconSize::Regular => crate::icon::Icon::DEFAULT_SIZE,
        IconSize::Large => 28.0,
    }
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

/// How a `div` sizes itself in its parent. The grid placement applies to
/// columns and rows alike; the parent's tracks decide which one counts.
pub fn apply_sizing<E: Styled>(element: E, sizing: &Sizing) -> E {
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
    if sizing.span != 1 {
        element = element.col_span(sizing.span).row_span(sizing.span);
    }
    if let Some(aspect) = sizing.aspect {
        element = element.aspect_ratio(aspect);
    }
    if let Some(start) = sizing.start {
        // `check` keeps the line within 1 to 25.
        let start = i16::try_from(start).unwrap_or(i16::MAX);
        element = element.col_start(start).row_start(start);
    }
    element
}

/// One look of a `div`: its fill, borders and radius. Sides with
/// different border tokens take the colour of the first side that has
/// one, since GPUI draws one border colour per element.
pub fn apply_style<E: Styled>(
    element: E,
    style: &Style,
    palette: &Palette,
    metrics: &Metrics,
) -> E {
    let mut element = element;
    if let Some(fill) = style.fill {
        element = element.bg(fill_colour(fill, palette));
    }
    let border = style.border;
    let width = match style.border_width.unwrap_or_default() {
        BorderWidth::Thin => px(1.0),
        BorderWidth::Thick => px(2.0),
    };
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
        element = element.border_color(border_colour(token, palette));
    }
    match style.radius {
        None => element,
        Some(Radius::Small) => element.rounded(metrics.radius_sm),
        Some(Radius::Medium) => element.rounded(metrics.radius_md),
        Some(Radius::Large) => element.rounded(metrics.radius_lg),
        Some(Radius::XLarge) => element.rounded(metrics.radius_xl),
        Some(Radius::Full) => element.rounded_full(),
    }
}
