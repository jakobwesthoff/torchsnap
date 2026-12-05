// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::tokens::{BorderSides, Color, Look, Step, Style};

/// The width of a border whose look sets none.
const DEFAULT_BORDER_WIDTH: f32 = 1.0;

/// Whether no state of `look` changes the room the `div` takes: every
/// border side a state draws is a side the base look has, at the base's
/// width. A border is room, not paint on top, so a state that adds one
/// pushes the content sideways. The base gives the room with a `Clear`
/// edge and the state only recolours it.
pub(crate) fn keeps_its_box(look: &Look) -> bool {
    let base = look.base;
    let base_sides = sides(&base);
    let base_width = base.border_width.unwrap_or(DEFAULT_BORDER_WIDTH);
    [
        look.hover,
        look.selected,
        look.focused,
        look.pressed,
        look.disabled,
    ]
    .into_iter()
    .flatten()
    .all(|state| {
        // A state is read on the base look: a colour without sides keeps
        // the base's sides.
        let adds_a_side = sides(&state.with_border_of(base))
            .into_iter()
            .zip(base_sides)
            .any(|(in_state, in_base)| in_state && !in_base);
        let changes_the_width = base_sides.contains(&true)
            && state.border_width.is_some_and(|width| width != base_width);
        !adds_a_side && !changes_the_width
    })
}

/// Which of the top, right, bottom and left sides `style` draws.
fn sides(style: &Style) -> [bool; 4] {
    let drawn = style.drawn_border_sides();
    [drawn.top, drawn.right, drawn.bottom, drawn.left]
}

/// A style with a border of `colour` on the left side alone.
fn left(colour: Color) -> Style {
    Style {
        border: Some(colour),
        border_sides: Some(BorderSides::LEFT),
        ..Style::default()
    }
}

/// A 2 point left edge in the base state, clear until selected: the shape
/// of the kit's selection edge.
fn selection_edge() -> Look {
    Look {
        base: Style {
            border_width: Some(2.0),
            ..left(Color::Clear)
        },
        selected: Some(Style {
            border: Some(Color::Accent(Step::of(9))),
            ..Style::default()
        }),
        ..Look::default()
    }
}

#[test]
fn a_look_without_a_border_keeps_its_box() {
    let look = Look {
        base: Style {
            fill: Some(Color::Selection),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(Color::Hover),
            ..Style::default()
        }),
        ..Look::default()
    };
    assert!(keeps_its_box(&look));
    assert!(keeps_its_box(&Look::default()));
}

#[test]
fn a_state_that_only_recolours_the_base_border_keeps_the_box() {
    assert!(keeps_its_box(&selection_edge()));
}

/// The state that adds the border is the one that pushes the content
/// sideways, so every state of the look is checked.
#[test]
fn a_state_that_adds_a_side_the_base_lacks_changes_the_box() {
    let add = Some(left(Color::Accent(Step::of(9))));
    for look in [
        Look {
            selected: add,
            ..Look::default()
        },
        Look {
            hover: add,
            ..Look::default()
        },
        Look {
            focused: add,
            ..Look::default()
        },
        Look {
            pressed: add,
            ..Look::default()
        },
        Look {
            disabled: add,
            ..Look::default()
        },
    ] {
        assert!(!keeps_its_box(&look), "{look:?}");
    }
}

#[test]
fn a_state_that_adds_a_second_side_changes_the_box() {
    let mut look = selection_edge();
    look.hover = Some(Style {
        border_sides: Some(BorderSides::TOP),
        ..Style::default()
    });
    assert!(!keeps_its_box(&look));
}

/// A colour with no sides means every side, so a state that sets one on a
/// look with no border adds all four.
#[test]
fn a_state_colour_without_sides_on_a_borderless_base_changes_the_box() {
    let look = Look {
        hover: Some(Style {
            border: Some(Color::Border),
            ..Style::default()
        }),
        ..Look::default()
    };
    assert!(!keeps_its_box(&look));
}

/// Sides without a colour of their own take the base look's colour, so
/// they add room wherever the base has none.
#[test]
fn a_state_that_names_sides_but_no_colour_is_read_on_the_base_colour() {
    let look = Look {
        base: Style {
            border: Some(Color::Border),
            border_sides: Some(BorderSides::LEFT),
            ..Style::default()
        },
        hover: Some(Style {
            border_sides: Some(BorderSides::ALL),
            ..Style::default()
        }),
        ..Look::default()
    };
    assert!(!keeps_its_box(&look));
}

#[test]
fn a_border_is_drawn_on_the_named_sides_and_on_all_four_when_none_are_named() {
    let style = |border, border_sides| Style {
        border,
        border_sides,
        ..Style::default()
    };
    let colour = Some(Color::Border);
    assert_eq!(style(None, None).drawn_border_sides(), BorderSides::NONE);
    assert_eq!(
        style(None, Some(BorderSides::LEFT)).drawn_border_sides(),
        BorderSides::NONE,
        "sides without a colour draw nothing"
    );
    assert_eq!(style(colour, None).drawn_border_sides(), BorderSides::ALL);
    assert_eq!(
        style(colour, Some(BorderSides::TOP)).drawn_border_sides(),
        BorderSides::TOP
    );
}

#[test]
fn a_state_takes_the_border_it_leaves_out_from_the_base() {
    let base = left(Color::Clear);
    let colour_only = Style {
        border: Some(Color::Border),
        ..Style::default()
    };
    let sides_only = Style {
        border_sides: Some(BorderSides::ALL),
        ..Style::default()
    };
    let merged = colour_only.with_border_of(base);
    assert_eq!(merged.border, Some(Color::Border));
    assert_eq!(merged.border_sides, Some(BorderSides::LEFT));
    let merged = sides_only.with_border_of(base);
    assert_eq!(merged.border, Some(Color::Clear));
    assert_eq!(merged.border_sides, Some(BorderSides::ALL));
}

#[test]
fn a_state_that_widens_the_border_changes_the_box() {
    let mut look = selection_edge();
    look.selected = Some(Style {
        border_width: Some(3.0),
        ..Style::default()
    });
    assert!(!keeps_its_box(&look));
}

/// A base border without a width is 1 point, so a state that spells out
/// 1 point keeps the box and one that spells out 2 does not.
#[test]
fn a_width_is_compared_with_the_default_of_one_point() {
    let base = Style {
        border: Some(Color::Border),
        ..Style::default()
    };
    let with_width = |width| Look {
        base,
        selected: Some(Style {
            border_width: Some(width),
            ..Style::default()
        }),
        ..Look::default()
    };
    assert!(keeps_its_box(&with_width(1.0)));
    assert!(!keeps_its_box(&with_width(2.0)));
}
