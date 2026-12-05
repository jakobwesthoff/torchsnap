// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Edges;
use crate::tokens::{Color, Look, Step, Style};

/// The width of a border whose look sets none.
const DEFAULT_BORDER_WIDTH: f32 = 1.0;

/// Which of the top, right, bottom and left sides have a border.
fn sides(border: &Edges<Option<Color>>) -> [bool; 4] {
    [
        border.top.is_some(),
        border.right.is_some(),
        border.bottom.is_some(),
        border.left.is_some(),
    ]
}

/// Whether no state of `look` changes the room the `div` takes: every
/// border side a state sets is a side the base look has, at the base's
/// width. A border is room, not paint on top, so a state that adds one
/// pushes the content sideways. The base gives the room with a `Clear`
/// edge and the state only recolours it.
pub(crate) fn keeps_its_box(look: &Look) -> bool {
    let base = look.base;
    let base_sides = sides(&base.border);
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
        let adds_a_side = sides(&state.border)
            .into_iter()
            .zip(base_sides)
            .any(|(in_state, in_base)| in_state && !in_base);
        let changes_the_width = base_sides.contains(&true)
            && state.border_width.is_some_and(|width| width != base_width);
        !adds_a_side && !changes_the_width
    })
}

fn left(colour: Color) -> Edges<Option<Color>> {
    Edges {
        left: Some(colour),
        ..Edges::default()
    }
}

/// A 2 point left edge in the base state, clear until selected: the shape
/// of the kit's selection edge.
fn selection_edge() -> Look {
    Look {
        base: Style {
            border: left(Color::Clear),
            border_width: Some(2.0),
            ..Style::default()
        },
        selected: Some(Style {
            border: left(Color::Accent(Step::of(9))),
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
    let add = Some(Style {
        border: left(Color::Accent(Step::of(9))),
        ..Style::default()
    });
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
        border: Edges {
            top: Some(Color::Border),
            ..Edges::default()
        },
        ..Style::default()
    });
    assert!(!keeps_its_box(&look));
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
        border: Edges::all(Some(Color::Border)),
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
