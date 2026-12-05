// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The docs gallery: one picture per UI kit building block, drawn by the
//! same renderer as the screenshot tests, for the docs site.
//!
//! A scene is the launcher with a view, as a gadget author would build
//! that view from the kit's public builders. The pictures are written to
//! a directory, never compared: no reference exists, so no change of a
//! scene's text can fail a test. The tests are ignored, which keeps them
//! out of `just test` and `just test-visual`; `just docs-gallery` runs
//! them.

use super::super::actions::{MoveSelection, ViewSelectionMove};
use super::super::{CARD_WIDTH, SHADOW_PADDING};
use super::*;
use crate::test_support::screenshots::{docs_gallery_dir, write_both};
use std::cell::Cell;
use std::rc::Rc;
use torchsnap_ui::layout::Card;

/// What the gallery shows of one building block.
struct GalleryScene {
    /// The file stem of the pictures: `<name>-light.png`, `<name>-dark.png`.
    name: &'static str,
    /// What the user typed to reach the view. It stands in the search
    /// field of the picture.
    query: &'static str,
    /// The view as the gadget sends it.
    tree: fn() -> Tree,
    /// How the selection moves from where the launcher puts it when the
    /// view opens: a step and how often to take it.
    moves: &'static [(ViewSelectionMove, usize)],
}

/// The launcher showing `scene`'s view, cropped to the card without the
/// headroom for the mascot.
fn picture(appearance: WindowAppearance, scene: &GalleryScene) -> RgbaImage {
    let backend = Arc::new(ViewFixtureBackend::default());
    let in_setup = Arc::clone(&backend);
    let (query, tree, moves) = (scene.query, scene.tree, scene.moves);
    let radius = Rc::new(Cell::new(0.0));
    let radius_in_drive = Rc::clone(&radius);
    let window = capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    in_setup,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
        },
        |window: &mut Window, cx: &mut App| cx.new(|cx| Launcher::new(window, cx)),
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    radius_in_drive.set(f32::from(Card::corner_radius(cx)));
                    launcher.set_query(query, window, cx);
                })
                .expect("the window is open");
            cx.run_until_parked();
            backend.deliver(scene_update(1, Some(checked(tree())), None, 0));
            // The keys take a grid's columns from a drawn frame.
            draw_frames(cx, handle, 3);
            for &(step, times) in moves {
                for _ in 0..times {
                    handle
                        .update(cx, |_, window, cx| {
                            window.dispatch_action(Box::new(MoveSelection(step)), cx);
                        })
                        .expect("the window is open");
                    draw_frames(cx, handle, 1);
                }
            }
            cx.run_until_parked();
        },
    ));
    card_only(window, radius.get())
}

/// The scale of the test platform's window: pixels to a point.
const SCALE: u32 = 2;

/// The card of the launcher window `window`, without the mascot's headroom
/// above it and the margin for the shadow around it, and with the corners
/// outside its `radius` transparent. The test window is opaque black
/// around the card, which would show as a dark frame on the docs page.
fn card_only(window: RgbaImage, radius: f32) -> RgbaImage {
    let left = SHADOW_PADDING as u32 * SCALE;
    let top = super::super::CARD_TOP_OFFSET.round() as u32 * SCALE;
    let width = CARD_WIDTH as u32 * SCALE;
    let height = window.height() - top - left;
    let mut card = image::imageops::crop_imm(&window, left, top, width, height).to_image();

    // A corner pixel's colour is the card's blended with the black behind
    // it by the share the card covers. Dividing the share out gives the
    // card's own colour back, so the transparent edge has no dark fringe.
    let radius = radius * SCALE as f32;
    for (x, y, pixel) in card.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let corner_x = if x < radius {
            radius
        } else {
            width as f32 - radius
        };
        let corner_y = if y < radius {
            radius
        } else {
            height as f32 - radius
        };
        let in_corner_box =
            (x < radius || x > width as f32 - radius) && (y < radius || y > height as f32 - radius);
        if !in_corner_box {
            continue;
        }
        let distance = (x - corner_x).hypot(y - corner_y);
        let covered = (radius - distance + 0.5).clamp(0.0, 1.0);
        if covered >= 1.0 {
            continue;
        }
        for channel in &mut pixel.0[..3] {
            *channel = (f32::from(*channel) / covered.max(0.01)).min(255.0).round() as u8;
        }
        pixel.0[3] = (covered * 255.0).round() as u8;
    }
    card
}

// =========================================================
// List with detail: a clipboard history
// =========================================================

/// One clip of the history: what the list shows and what the detail adds.
struct Clip {
    key: &'static str,
    icon: &'static str,
    kind: &'static str,
    age: &'static str,
    text: &'static str,
    source: &'static str,
}

const CLIPS: &[Clip] = &[
    Clip {
        key: "link",
        icon: "link",
        kind: "Link",
        age: "1 minute ago",
        text: "https://torchsnap.app/docs",
        source: "Safari",
    },
    Clip {
        key: "command",
        icon: "code-bracket",
        kind: "Command",
        age: "3 minutes ago",
        text: "cargo build --release",
        source: "Terminal",
    },
    Clip {
        key: "email",
        icon: "envelope",
        kind: "Email address",
        age: "4 minutes ago",
        text: "mia.keller@example.com",
        source: "Contacts",
    },
    Clip {
        key: "reply",
        icon: "document-text",
        kind: "Text",
        age: "6 minutes ago",
        text: "Re: Workshop on Friday\n\n\
               Hi Mia, thanks for sending the draft over. I read it twice and it \
               is close. Two things before we send it out: the second paragraph \
               repeats the first, and the table on page three still shows the old \
               figures.\n\n\
               Can we go through it tomorrow at ten? Bring the numbers from the \
               pilot, and I will bring the projector for the room. If ten does \
               not work for you, anything before lunch is fine.",
        source: "Mail",
    },
    Clip {
        key: "address",
        icon: "map-pin",
        kind: "Address",
        age: "12 minutes ago",
        text: "Rosenthaler Straße 40\n10178 Berlin\nGermany",
        source: "Maps",
    },
    Clip {
        key: "shopping",
        icon: "shopping-bag",
        kind: "Note",
        age: "25 minutes ago",
        text: "Oat milk, eggs, basil",
        source: "Notes",
    },
    Clip {
        key: "colour",
        icon: "swatch",
        kind: "Colour",
        age: "40 minutes ago",
        text: "#E8590C",
        source: "Figma",
    },
    Clip {
        key: "phone",
        icon: "phone",
        kind: "Phone number",
        age: "1 hour ago",
        text: "+49 30 1234 5678",
        source: "Messages",
    },
];

/// The index of the reply in [`CLIPS`], which the scene selects.
const REPLY: usize = 3;

/// The clipboard history with the clip at `selected` open in the detail:
/// its text in full, and under a divider its facts.
fn clipboard_history(selected: usize) -> Tree {
    let rows: Vec<Tree> = CLIPS
        .iter()
        .map(|clip| {
            let first_line = clip.text.lines().next().unwrap_or_default();
            list_entry(entry(
                clip.key,
                hero(clip.icon),
                first_line,
                &format!("{}, {}", clip.kind, clip.age),
                Actions::new().primary("Copy", format!("copy {}", clip.key)),
            ))
        })
        .collect();

    let clip = &CLIPS[selected];
    let fact = |label: &str, value: String| Fact {
        label: line(label),
        value: FactValue::Text(line(&value)),
    };
    let detail_facts = vec![
        fact("Size", format!("{} characters", clip.text.chars().count())),
        fact("Lines", clip.text.lines().count().to_string()),
        fact("Source", clip.source.to_owned()),
        fact("Copied", clip.age.to_owned()),
    ];

    let text_pane = scroll_area(
        format!("detail-{}", clip.key),
        vec![kit_column(Column {
            padding: Edges {
                top: DETAIL_PADDING,
                right: DETAIL_PADDING,
                left: DETAIL_PADDING,
                bottom: DETAIL_PADDING,
            },
            ..Column::new(vec![text(
                clip.text,
                TextSize::Base,
                Weight::Regular,
                Color::Text,
            )])
        })],
    )
    .scrolled_by_search_field();
    let facts_pane = kit_column(Column {
        gap: 12.0,
        padding: Edges {
            top: 12.0,
            right: DETAIL_PADDING,
            left: DETAIL_PADDING,
            bottom: DETAIL_PADDING,
        },
        ..Column::new(vec![
            horizontal_divider(),
            facts(detail_facts, FactsLayout::Cells, TextSize::Base),
        ])
    });
    let mut detail = kit_column(Column::new(vec![text_pane, facts_pane]));
    if let Primitive::Div(div) = &mut detail {
        div.sizing.grow = 1.0;
        div.sizing.min.height = Size::Points(0.0);
    }

    list_with_detail(ListWithDetail {
        share: Share::TwoFifths,
        ..ListWithDetail::new(List::new("history", line("Clipboard"), rows), Some(detail))
    })
}

// =========================================================
// Grid: an emoji picker
// =========================================================

/// Food emoji with their shortcodes, in the order the picker browses
/// them: fruit, vegetables, baked goods, meals, sweets.
const FOOD: &[(&str, &str)] = &[
    ("🍇", "grapes"),
    ("🍈", "melon"),
    ("🍉", "watermelon"),
    ("🍊", "tangerine"),
    ("🍋", "lemon"),
    ("🍌", "banana"),
    ("🍍", "pineapple"),
    ("🥭", "mango"),
    ("🍎", "apple"),
    ("🍏", "green_apple"),
    ("🍐", "pear"),
    ("🍑", "peach"),
    ("🍒", "cherries"),
    ("🍓", "strawberry"),
    ("🫐", "blueberries"),
    ("🥝", "kiwi_fruit"),
    ("🍅", "tomato"),
    ("🫒", "olive"),
    ("🥥", "coconut"),
    ("🥑", "avocado"),
    ("🍆", "eggplant"),
    ("🥔", "potato"),
    ("🥕", "carrot"),
    ("🌽", "corn"),
    ("🫑", "bell_pepper"),
    ("🥒", "cucumber"),
    ("🥬", "leafy_green"),
    ("🥦", "broccoli"),
    ("🧄", "garlic"),
    ("🧅", "onion"),
    ("🍄", "mushroom"),
    ("🥜", "peanuts"),
    ("🍞", "bread"),
    ("🥐", "croissant"),
    ("🥖", "baguette_bread"),
    ("🥨", "pretzel"),
    ("🥯", "bagel"),
    ("🥞", "pancakes"),
    ("🧇", "waffle"),
    ("🧀", "cheese"),
    ("🍖", "meat_on_bone"),
    ("🍗", "poultry_leg"),
    ("🥩", "cut_of_meat"),
    ("🥓", "bacon"),
    ("🍔", "hamburger"),
    ("🍟", "fries"),
    ("🍕", "pizza"),
    ("🌭", "hotdog"),
    ("🥪", "sandwich"),
    ("🌮", "taco"),
    ("🌯", "burrito"),
    ("🥙", "stuffed_flatbread"),
    ("🍳", "fried_egg"),
    ("🥗", "green_salad"),
    ("🍿", "popcorn"),
    ("🍦", "icecream"),
    ("🍩", "doughnut"),
    ("🍪", "cookie"),
    ("🎂", "birthday"),
    ("🧁", "cupcake"),
];

/// The emoji picker's view for `:food`, the strawberry selected.
fn emoji_grid() -> Tree {
    let cells: Vec<Tree> = FOOD
        .iter()
        .map(|(glyph, shortcode)| emoji_cell(glyph, shortcode))
        .collect();
    let grid = grid(Grid::new("emoji", line("Emoji"), 64.0, 1.0, cells));
    let name = "strawberry".replace('_', " ");
    column(
        0.0,
        vec![
            grid_pane(grid),
            emoji_caption(":strawberry:", Vec::new(), &name, Vec::new()),
        ],
    )
}

/// The index of the strawberry in [`FOOD`], which the scene selects.
const STRAWBERRY: usize = 13;

// =========================================================
// Facts: the weather
// =========================================================

/// The weather of a city: the temperature large, the details as facts in
/// cells and the next days as facts in rows, each part under its heading.
fn weather() -> Tree {
    let fact = |label: &str, value: &str| Fact {
        label: line(label),
        value: FactValue::Text(line(value)),
    };
    let heading = |title: &str| text(title, TextSize::Sm, Weight::Semibold, Color::TextSecondary);
    let row = |gap: f32, children: Vec<Tree>| {
        Tree::from(DivProps {
            layout: Layout {
                axis: Axis::Horizontal,
                align: Align::Center,
                gap: Space::Points(gap),
                ..Layout::default()
            },
            children,
            ..DivProps::default()
        })
    };
    let sky = Tree::from(IconProps {
        icon: Icon::Emoji("⛅".to_owned()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let now = row(
        16.0,
        vec![
            sky,
            text("19°", TextSize::ThreeXl, Weight::Semibold, Color::Text),
            Tree::from(stack(
                2.0,
                vec![
                    text("Partly cloudy", TextSize::Lg, Weight::Regular, Color::Text),
                    text(
                        "High 21°, low 14°",
                        TextSize::Sm,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            )),
        ],
    );
    let today = facts(
        vec![
            fact("Feels like", "17°"),
            fact("Wind", "14 km/h NW"),
            fact("Humidity", "62 %"),
            fact("Pressure", "1018 hPa"),
            fact("UV index", "3, moderate"),
            fact("Visibility", "10 km"),
            fact("Sunrise", "07:42"),
            fact("Sunset", "17:31"),
        ],
        FactsLayout::Cells,
        TextSize::Base,
    );
    let next_days = facts(
        vec![
            fact("Tomorrow", "Sunny, 21° / 13°"),
            fact("Friday", "Light rain, 17° / 12°"),
            fact("Saturday", "Cloudy, 16° / 11°"),
            fact("Sunday", "Cloudy, 17° / 12°"),
            fact("Monday", "Sunny, 20° / 13°"),
        ],
        FactsLayout::Rows,
        TextSize::Base,
    );
    kit_column(Column {
        gap: 16.0,
        padding: Edges {
            top: 20.0,
            right: 24.0,
            bottom: 20.0,
            left: 24.0,
        },
        ..Column::new(vec![
            stack_of(vec![
                text(
                    "Lisbon, Portugal",
                    TextSize::Base,
                    Weight::Medium,
                    Color::TextSecondary,
                ),
                now,
            ]),
            horizontal_divider(),
            stack_of(vec![heading("Today"), today]),
            horizontal_divider(),
            stack_of(vec![heading("Next days"), next_days]),
        ])
    })
}

/// `children` one above the other, 12 points apart.
fn stack_of(children: Vec<Tree>) -> Tree {
    Tree::from(stack(12.0, children))
}

// =========================================================
// The scenes and their tests
// =========================================================

const CLIPBOARD_HISTORY: GalleryScene = GalleryScene {
    name: "list-with-detail",
    query: "clip ",
    tree: || clipboard_history(REPLY),
    moves: &[(ViewSelectionMove::Next, REPLY)],
};

const EMOJI_PICKER: GalleryScene = GalleryScene {
    name: "grid",
    query: ":food",
    tree: emoji_grid,
    moves: &[(ViewSelectionMove::Right, STRAWBERRY)],
};

const WEATHER: GalleryScene = GalleryScene {
    name: "facts",
    query: "weather lisbon",
    tree: weather,
    moves: &[],
};

fn write(scene: &GalleryScene) {
    write_both(&docs_gallery_dir(), scene.name, |appearance| {
        picture(appearance, scene)
    });
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_list_with_detail() {
    write(&CLIPBOARD_HISTORY);
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_grid() {
    write(&EMOJI_PICKER);
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_facts() {
    write(&WEATHER);
}
