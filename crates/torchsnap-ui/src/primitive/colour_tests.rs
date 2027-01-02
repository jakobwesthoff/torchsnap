// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colour of a `text`, `time` or `icon` under the pointer and while
//! pressed, from its `color_in`. The test platform records no glyphs, so
//! the frames are rendered with the headless renderer and the pixels of
//! the colour counted, as the focus ring's tests do.

use std::cell::Cell;

use gpui::{
    HeadlessAppContext, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, PlatformInput, WindowHandle, point,
};
use torchsnap_ui_kit::primitives::TimeProps;
use torchsnap_ui_kit::tokens::{IconSize, TimeStyle};

use super::*;
use crate::test_support::screenshot::{Scene, capture};

/// The colour a state turns the leaf into, unlike anything else drawn.
const STATE_COLOUR: Color = Color::Danger(Step::of(9));

/// What the pointer does over the actionable before the frame is taken.
#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Away,
    Over,
    Pressing,
}

/// A window that draws `tree` on the card's colour, 20 points in from
/// its corner, where the pointer of a new window rests.
struct Drawn {
    tree: Primitive<String>,
}

impl gpui::Render for Drawn {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        gpui::div()
            .size_full()
            .p(px(20.0))
            .bg(crate::theme::palette(cx).surface)
            .child(TreeElement::new("test", Arc::new(self.tree.clone()), owner))
    }
}

/// `leaf` in a 200 by 80 point frame under an actionable, disabled or not.
fn under_an_actionable(leaf: Primitive<String>, disabled: bool) -> Primitive<String> {
    let frame = Primitive::from(DivProps {
        key: Some("frame".into()),
        layout: Layout {
            align: torchsnap_ui_kit::tokens::Align::Center,
            justify: torchsnap_ui_kit::tokens::Justify::Center,
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(200.0),
                height: Size::Points(80.0),
            },
            ..Sizing::default()
        },
        children: vec![leaf],
        ..DivProps::default()
    });
    Primitive::from(ActionableProps {
        key: "target".into(),
        label: line("Target"),
        actions: Actions::new().primary("Open", "open".to_owned()),
        disabled,
        query_preview: None,
        child: frame,
    })
}

/// How many pixels of [`STATE_COLOUR`] the frame of `tree` shows once the
/// pointer did `pointer` in the middle of the actionable, which stands
/// 20 points in from the window's corner.
fn state_pixels(tree: Primitive<String>, pointer: Pointer) -> usize {
    let colour = Rc::new(Cell::new(gpui::Rgba::default()));
    let measured = colour.clone();
    let image = capture(Scene::new(
        gpui::size(px(240.0), px(120.0)),
        gpui::WindowAppearance::Light,
        |_: &mut App| {},
        move |_: &mut Window, cx: &mut App| cx.new(|_| Drawn { tree }),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Drawn>| {
            measured.set(cx.update(|cx| style::colour(STATE_COLOUR, &Theme::of(cx)).into()));
            if pointer == Pointer::Away {
                return;
            }
            let at = point(px(120.0), px(60.0));
            cx.update_window((*handle).into(), |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Modifiers::none(),
                    }),
                    cx,
                );
                if pointer == Pointer::Pressing {
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: Modifiers::none(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                }
            })
            .expect("the window is open");
        },
    ));
    let target = colour.get();
    let near = |channel: u8, expected: f32| (f32::from(channel) - expected * 255.0).abs() <= 3.0;
    image
        .pixels()
        .filter(|pixel| {
            near(pixel[0], target.r) && near(pixel[1], target.g) && near(pixel[2], target.b)
        })
        .count()
}

/// The fewest pixels of the colour that count as the leaf drawn in it: a
/// glyph's strokes are several pixels wide at the test's scale.
const DRAWN: usize = 30;

fn hover() -> States<Color> {
    States {
        hover: Some(STATE_COLOUR),
        ..States::default()
    }
}

fn pressed() -> States<Color> {
    States {
        pressed: Some(STATE_COLOUR),
        ..States::default()
    }
}

fn text_in(color_in: States<Color>) -> Primitive<String> {
    Primitive::from(TextProps {
        text: torchsnap_ui_kit::text::Block::sanitized("WWWW"),
        size: TextSize::ThreeXl,
        color: Color::Text,
        color_in,
        ..TextProps::default()
    })
}

fn time_in(color_in: States<Color>) -> Primitive<String> {
    Primitive::from(TimeProps {
        unix_seconds: 1_764_201_600,
        style: TimeStyle::Date,
        size: TextSize::ThreeXl,
        color: Color::Text,
        color_in,
        ..TimeProps::default()
    })
}

fn icon_in(color_in: States<Color>) -> Primitive<String> {
    Primitive::from(IconProps {
        icon: Icon::Hero("stop".into()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in,
        label: None,
    })
}

/// The leaf shows the state's colour only in that state.
fn assert_in_state(
    leaf: fn(States<Color>) -> Primitive<String>,
    state: States<Color>,
    pointer: Pointer,
) {
    let tree = || under_an_actionable(leaf(state), false);
    assert_eq!(state_pixels(tree(), Pointer::Away), 0, "at rest");
    let shown = state_pixels(tree(), pointer);
    assert!(shown > DRAWN, "{shown} pixels in the state's colour");
}

#[test]
fn a_text_takes_its_hover_colour_under_the_pointer() {
    assert_in_state(text_in, hover(), Pointer::Over);
}

#[test]
fn a_text_takes_its_pressed_colour_while_pressed() {
    assert_in_state(text_in, pressed(), Pointer::Pressing);
}

#[test]
fn a_time_takes_its_hover_colour_under_the_pointer() {
    assert_in_state(time_in, hover(), Pointer::Over);
}

#[test]
fn a_time_takes_its_pressed_colour_while_pressed() {
    assert_in_state(time_in, pressed(), Pointer::Pressing);
}

#[test]
fn an_icon_takes_its_hover_colour_under_the_pointer() {
    assert_in_state(icon_in, hover(), Pointer::Over);
}

#[test]
fn an_icon_takes_its_pressed_colour_while_pressed() {
    assert_in_state(icon_in, pressed(), Pointer::Pressing);
}

#[test]
fn disabled_wins_over_hover_and_pressed() {
    let states = States {
        hover: Some(STATE_COLOUR),
        pressed: Some(STATE_COLOUR),
        disabled: Some(Color::TextMuted),
        ..States::default()
    };
    for pointer in [Pointer::Over, Pointer::Pressing] {
        let shown = state_pixels(under_an_actionable(text_in(states), true), pointer);
        assert_eq!(shown, 0, "a disabled text keeps its disabled colour");
    }
}

// =========================================================
// A div's hover and pressed looks
// =========================================================

/// A fill in a look's state.
fn filled(colour: Color) -> Option<Style> {
    Some(Style {
        fill: Some(colour),
        ..Style::default()
    })
}

/// A 120 by 40 point `div` with `look`, which the pointer in the middle of
/// the actionable stands over.
fn div_with(look: Look) -> Primitive<String> {
    Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(120.0),
                height: Size::Points(40.0),
            },
            ..Sizing::default()
        },
        look,
        ..DivProps::default()
    })
}

/// A `div` with `look` under an actionable shows the state's colour only
/// while the pointer does `pointer`.
fn assert_div_in_state(look: Look, pointer: Pointer) {
    let tree = || under_an_actionable(div_with(look), false);
    assert_eq!(state_pixels(tree(), Pointer::Away), 0, "at rest");
    let shown = state_pixels(tree(), pointer);
    assert!(shown > DRAWN, "{shown} pixels in the state's colour");
}

#[test]
fn a_div_takes_its_hover_look_under_the_pointer() {
    let look = Look {
        hover: filled(STATE_COLOUR),
        ..Look::default()
    };
    assert_div_in_state(look, Pointer::Over);
}

#[test]
fn a_div_takes_its_pressed_look_while_pressed_without_a_hover_look() {
    let look = Look {
        pressed: filled(STATE_COLOUR),
        ..Look::default()
    };
    assert_div_in_state(look, Pointer::Pressing);
    assert_eq!(
        state_pixels(under_an_actionable(div_with(look), false), Pointer::Over),
        0,
        "the pressed look waits for the press"
    );
}

#[test]
fn a_div_takes_its_pressed_look_over_its_hover_look_while_pressed() {
    let look = Look {
        hover: filled(Color::Hover),
        pressed: filled(STATE_COLOUR),
        ..Look::default()
    };
    assert_div_in_state(look, Pointer::Pressing);
}

#[test]
fn a_disabled_actionable_ignores_the_hover_and_pressed_looks_of_its_divs() {
    for look in [
        Look {
            hover: filled(STATE_COLOUR),
            ..Look::default()
        },
        Look {
            pressed: filled(STATE_COLOUR),
            ..Look::default()
        },
        Look {
            hover: filled(STATE_COLOUR),
            pressed: filled(STATE_COLOUR),
            ..Look::default()
        },
    ] {
        for pointer in [Pointer::Over, Pointer::Pressing] {
            let shown = state_pixels(under_an_actionable(div_with(look), true), pointer);
            assert_eq!(shown, 0, "{look:?} shows its state's colour disabled");
        }
    }
}
