// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The primitives themselves: what a gadget author reaches for when no
//! kit component fits. Each scene builds its view from the primitives'
//! props, as the kit's components do.

use super::*;
use torchsnap_ui_kit::components::{Button, ButtonKind, badge, button, spacer};
use torchsnap_ui_kit::primitives::{
    AnimateProps, OverlayProps, TabgroupProps, VirtualGridProps, VirtualListProps,
};
use torchsnap_ui_kit::tokens::{
    Animation, BorderSides, Display, Family, Grid as TrackGrid, ImageFit, Overflow, OverflowMode,
    States, TrackMin, Tracks,
};

// =========================================================
// Helpers of this group
// =========================================================

/// Padding of `x` points at the sides and `y` above and below, as a
/// `div`'s layout takes it.
fn inner(x: f32, y: f32) -> Edges<Space> {
    Edges {
        top: Space::Points(y),
        right: Space::Points(x),
        bottom: Space::Points(y),
        left: Space::Points(x),
    }
}

/// A look that fills with `fill` and draws a border of `border` with
/// corners of `radius`.
fn surface(fill: Option<Color>, border: Option<Color>, radius: Radius) -> Look {
    Look {
        base: Style {
            fill,
            border,
            radius: Some(radius),
            ..Style::default()
        },
        ..Look::default()
    }
}

/// A `width` by `height` points box that does not shrink.
fn fixed_box(width: f32, height: f32) -> Sizing {
    Sizing {
        size: Dimensions {
            width: Size::Points(width),
            height: Size::Points(height),
        },
        shrink: 0.0,
        ..Sizing::default()
    }
}

/// A small caption over a block of the scene.
fn caption(content: &str) -> Tree {
    text(
        content,
        TextSize::Sm,
        Weight::Semibold,
        Color::TextSecondary,
    )
}

/// `children` in a column with `gap`, padded the way a view's content is.
fn page(gap: f32, children: Vec<Tree>) -> Tree {
    kit_column(Column {
        gap,
        padding: padding(24.0, 20.0),
        ..Column::new(children)
    })
}

/// A quiet outline button, which keeps the scene's own wiring short.
fn outline(key: &str, label: &str, icon: Option<&str>) -> Tree {
    button(Button {
        kind: ButtonKind::Outline,
        icon: icon.map(hero),
        ..Button::new(
            key,
            line(label),
            Actions::new().primary(label, key.to_owned()),
        )
    })
}

// =========================================================
// div: a service card
// =========================================================

pub(super) const DIV: GalleryScene =
    GalleryScene::new("primitives-div", "status ", "status ", service_card);

/// A flex `div` as a card: vertical, with padding, a gap, a fill and a
/// border; a header that pushes its ends apart; a row that wraps; a row
/// whose children share the width by their `grow`.
fn service_card() -> Tree {
    let tag = |label: &str| {
        Tree::from(DivProps {
            layout: Layout {
                padding: inner(10.0, 3.0),
                ..Layout::default()
            },
            look: surface(Some(Color::Neutral(Step::of(3))), None, Radius::Full),
            children: vec![text(
                label,
                TextSize::Sm,
                Weight::Medium,
                Color::TextSecondary,
            )],
            ..DivProps::default()
        })
    };
    let header = Tree::from(DivProps {
        layout: Layout {
            align: Align::Center,
            justify: Justify::SpaceBetween,
            ..Layout::default()
        },
        children: vec![
            row(
                12.0,
                vec![
                    glyph("server-stack", IconSize::Xl, Color::Accent(Step::of(9))),
                    stacked(
                        2.0,
                        vec![
                            text("api-gateway", TextSize::Xl, Weight::Semibold, Color::Text),
                            text(
                                "3 instances in eu-central",
                                TextSize::Sm,
                                Weight::Regular,
                                Color::TextSecondary,
                            ),
                        ],
                    ),
                ],
            ),
            badge("Running", Scale::Success),
        ],
        ..DivProps::default()
    });
    let tags = Tree::from(DivProps {
        layout: Layout {
            wrap: true,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        children: [
            "production",
            "v2.4.0",
            "autoscaling",
            "health checks on",
            "rust",
        ]
        .into_iter()
        .map(tag)
        .collect(),
        ..DivProps::default()
    });
    let actions = Tree::from(DivProps {
        layout: Layout {
            justify: Justify::End,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![
            outline("logs", "Open logs", Some("document-text")),
            outline("restart", "Restart", Some("arrow-path")),
        ],
        ..DivProps::default()
    });
    let card = Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(16.0),
            padding: inner(18.0, 18.0),
            ..Layout::default()
        },
        look: surface(
            Some(Color::SurfaceSubtle),
            Some(Color::Border),
            Radius::TwoXl,
        ),
        children: vec![header, tags, actions],
        ..DivProps::default()
    });
    let metric = |value: &str, label: &str, color: Color| {
        Tree::from(DivProps {
            layout: Layout {
                axis: Axis::Vertical,
                align: Align::Center,
                gap: Space::Points(4.0),
                padding: inner(8.0, 16.0),
                ..Layout::default()
            },
            sizing: Sizing {
                grow: 1.0,
                shrink: 1.0,
                basis: Size::Points(0.0),
                ..Sizing::default()
            },
            look: surface(None, Some(Color::Border), Radius::Lg),
            children: vec![
                text(value, TextSize::TwoXl, Weight::Semibold, color),
                text(label, TextSize::Sm, Weight::Regular, Color::TextSecondary),
            ],
            ..DivProps::default()
        })
    };
    let metrics = row(
        12.0,
        vec![
            metric("1 240", "requests a second", Color::Text),
            metric("82 ms", "95th percentile", Color::Text),
            metric("0.02 %", "errors", Color::Success(Step::of(11))),
        ],
    );
    let event = |time: &str, what: &str| {
        row(
            12.0,
            vec![
                cell(
                    44.0,
                    Tree::from(TextProps {
                        text: Block::sanitized(time),
                        size: TextSize::Md,
                        family: Family::Mono,
                        color: Color::TextSecondary,
                        ..TextProps::default()
                    }),
                ),
                text(what, TextSize::Base, Weight::Regular, Color::Text),
            ],
        )
    };
    let events = Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![
            event("12:04", "Scaled up to 3 instances"),
            event("11:52", "Deployed v2.4.0"),
            event("11:40", "Health check recovered"),
        ],
        ..DivProps::default()
    });
    page(
        14.0,
        vec![
            card,
            // The row's children all stretch, so the metrics stand equally
            // tall.
            stretch(metrics),
            caption("Recent events"),
            events,
        ],
    )
}

/// `tree`, a `div`, with its children stretched across the line, which
/// [`row`] centres.
fn stretch(mut tree: Tree) -> Tree {
    if let Primitive::Div(div) = &mut tree {
        div.layout.align = Align::Stretch;
    }
    tree
}

// =========================================================
// div as a grid: a weekly summary
// =========================================================

pub(super) const DIV_GRID: GalleryScene =
    GalleryScene::new("primitives-div-grid", "week ", "week ", weekly_summary);

/// A grid `div` of three equal tracks. A tile spans two of them, and one
/// spans all three.
fn weekly_summary() -> Tree {
    let tile = |span: u16, tone: Scale, children: Vec<Tree>| {
        Tree::from(DivProps {
            layout: Layout {
                axis: Axis::Vertical,
                gap: Space::Points(6.0),
                padding: inner(16.0, 14.0),
                ..Layout::default()
            },
            sizing: Sizing {
                span,
                ..Sizing::default()
            },
            look: surface(Some(tone.step(Step::of(3))), None, Radius::Xl),
            children,
            ..DivProps::default()
        })
    };
    let figure = |label: &str, value: &str, note: &str, tone: Scale| {
        tile(
            1,
            tone,
            vec![
                text(label, TextSize::Sm, Weight::Medium, Color::TextSecondary),
                text(value, TextSize::ThreeXl, Weight::Semibold, Color::Text),
                text(note, TextSize::Sm, Weight::Regular, tone.step(Step::of(11))),
            ],
        )
    };
    let bar = |height: f32, today: bool| {
        Tree::from(DivProps {
            sizing: Sizing {
                grow: 1.0,
                basis: Size::Points(0.0),
                size: Dimensions {
                    width: Size::Auto,
                    height: Size::Points(height),
                },
                ..Sizing::default()
            },
            look: surface(
                Some(if today {
                    Color::Accent(Step::of(9))
                } else {
                    Color::Accent(Step::of(6))
                }),
                None,
                Radius::Sm,
            ),
            ..DivProps::default()
        })
    };
    let chart = Tree::from(DivProps {
        layout: Layout {
            align: Align::End,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(72.0),
            },
            ..Sizing::default()
        },
        children: [38.0, 52.0, 30.0, 61.0, 72.0, 24.0, 44.0]
            .into_iter()
            .enumerate()
            .map(|(day, height)| bar(height, day == 4))
            .collect(),
        ..DivProps::default()
    });
    let grid = Tree::from(DivProps {
        layout: Layout {
            display: Display::Grid(TrackGrid {
                tracks: Tracks::Columns,
                count: 3,
                min: TrackMin::Zero,
            }),
            gap: Space::Points(12.0),
            ..Layout::default()
        },
        children: vec![
            figure("Builds", "128", "up 12 % on last week", Scale::Accent),
            figure("Deploys", "24", "as many as before", Scale::Info),
            figure("Failures", "3", "down from 9", Scale::Success),
            tile(
                2,
                Scale::Neutral,
                vec![
                    text(
                        "Builds a day",
                        TextSize::Sm,
                        Weight::Medium,
                        Color::TextSecondary,
                    ),
                    chart,
                    text(
                        "Mon to Sun, Friday was the busiest",
                        TextSize::Sm,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            ),
            figure("Coverage", "87 %", "1 point up", Scale::Warning),
            tile(
                3,
                Scale::Accent,
                vec![
                    text(
                        "Next release",
                        TextSize::Sm,
                        Weight::Medium,
                        Color::TextSecondary,
                    ),
                    row(
                        10.0,
                        vec![
                            glyph("rocket-launch", IconSize::Md, Color::Accent(Step::of(11))),
                            text(
                                "2.5.0 is planned for Thursday",
                                TextSize::Lg,
                                Weight::Semibold,
                                Color::Text,
                            ),
                        ],
                    ),
                ],
            ),
        ],
        ..DivProps::default()
    });
    page(
        14.0,
        vec![
            text("This week", TextSize::TwoXl, Weight::Semibold, Color::Text),
            grid,
        ],
    )
}

// =========================================================
// icon: the sizes
// =========================================================

pub(super) const ICON: GalleryScene =
    GalleryScene::new("primitives-icon", "icons ", "icons ", icon_sizes);

/// The four sizes of an icon, Heroicons beside emoji, in one table so each
/// size lines up.
fn icon_sizes() -> Tree {
    let sizes = [
        (IconSize::Sm, "Sm", "16 px"),
        (IconSize::Md, "Md", "20 px"),
        (IconSize::Lg, "Lg", "28 px"),
        (IconSize::Xl, "Xl", "36 px"),
    ];
    let heroicons = [
        ("bolt", Color::Warning(Step::of(9))),
        ("heart", Color::Danger(Step::of(9))),
        ("star", Color::Accent(Step::of(9))),
        ("cloud", Color::Info(Step::of(9))),
        ("check-circle", Color::Success(Step::of(9))),
        ("moon", Color::Text),
    ];
    let emoji = ["🚀", "🌿", "🔥", "🎨", "☕", "🌙"];
    const CELL: f32 = 44.0;
    let heading = |title: &str| {
        row(
            0.0,
            vec![cell(
                CELL * 6.0,
                text(title, TextSize::Sm, Weight::Semibold, Color::TextSecondary),
            )],
        )
    };
    let size_cell = |name: &str, label: &str| {
        cell(
            70.0,
            fill_width(stacked(
                1.0,
                vec![
                    text(name, TextSize::Base, Weight::Medium, Color::Text),
                    text(label, TextSize::Sm, Weight::Regular, Color::TextSecondary),
                ],
            )),
        )
    };
    let mut table = vec![row(
        0.0,
        vec![
            cell(70.0, text("", TextSize::Sm, Weight::Regular, Color::Text)),
            heading("Heroicons, coloured by token"),
            heading("Emoji, one grapheme each"),
        ],
    )];
    for (size, name, label) in sizes {
        let mut cells = vec![size_cell(name, label)];
        cells.extend(
            heroicons
                .iter()
                .map(|(icon, color)| cell(CELL, row(0.0, vec![glyph(icon, size, *color)]))),
        );
        cells.extend(emoji.iter().map(|face| {
            cell(
                CELL,
                row(
                    0.0,
                    vec![Tree::from(IconProps {
                        icon: Icon::Emoji((*face).to_owned()),
                        size,
                        color: Color::Text,
                        color_in: Default::default(),
                        label: None,
                    })],
                ),
            )
        }));
        table.push(row(0.0, cells));
    }
    let panel = Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(18.0),
            padding: inner(16.0, 20.0),
            ..Layout::default()
        },
        look: surface(Some(Color::SurfaceSubtle), Some(Color::Border), Radius::Xl),
        children: table,
        ..DivProps::default()
    });
    page(
        18.0,
        vec![
            text("Icon", TextSize::TwoXl, Weight::Semibold, Color::Text),
            panel,
            text(
                "An emoji takes 80 % of a Sm or Md box, 24 px of an Lg box and the whole Xl box. \
                 Its box clips it.",
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ],
    )
}

/// `tree`, a `div`, as wide as its parent.
fn fill_width(mut tree: Tree) -> Tree {
    if let Primitive::Div(div) = &mut tree {
        div.sizing.size.width = Size::Fraction(1.0);
    }
    tree
}

// =========================================================
// image: pictures the gadget sends
// =========================================================

pub(super) const IMAGE: GalleryScene = GalleryScene {
    // The landscape and the first two tiles fit in the budget; the
    // third tile does not, and waits for the next second.
    decode_budget: Some(720_000),
    ..GalleryScene::new("primitives-image", "photos ", "photos ", pictures)
        .with_images(artwork)
        .loading()
};

/// PNG bytes of `picture`, as a gadget sends them.
fn png_bytes(picture: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture.clone())
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

/// A dusk landscape, drawn here pixel by pixel: a sky from violet to
/// orange, a low sun and two ranges of hills. It is the scene's own
/// work, so it carries no licence.
fn landscape_png() -> Vec<u8> {
    let (width, height) = (1280u32, 400u32);
    let mix = |from: [f32; 3], to: [f32; 3], share: f32| {
        let share = share.clamp(0.0, 1.0);
        [
            from[0] + (to[0] - from[0]) * share,
            from[1] + (to[1] - from[1]) * share,
            from[2] + (to[2] - from[2]) * share,
        ]
    };
    // How much of the pixel at `edge` points past a boundary lies beyond
    // it, which blends the edges of the sun and the hills.
    let coverage = |edge: f32| (0.5 + edge).clamp(0.0, 1.0);
    let sun = (880.0_f32, 236.0_f32);
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let horizon = 250.0;
        let mut colour = if fy < horizon * 0.55 {
            mix(
                [30.0, 33.0, 94.0],
                [150.0, 62.0, 124.0],
                fy / (horizon * 0.55),
            )
        } else {
            mix(
                [150.0, 62.0, 124.0],
                [253.0, 168.0, 96.0],
                (fy - horizon * 0.55) / (horizon * 0.45),
            )
        };
        let distance = (fx - sun.0).hypot(fy - sun.1);
        let glow = (1.0 - distance / 230.0).clamp(0.0, 1.0).powi(2);
        colour = mix(colour, [255.0, 214.0, 140.0], glow * 0.75);
        colour = mix(colour, [255.0, 232.0, 168.0], coverage(52.0 - distance));
        let far = 262.0 + 24.0 * (fx / 150.0).sin() + 9.0 * (fx / 41.0).sin();
        let near = 322.0 + 18.0 * (fx / 97.0 + 1.0).sin() + 7.0 * (fx / 27.0).sin();
        colour = mix(
            colour,
            mix([84.0, 48.0, 102.0], [58.0, 36.0, 86.0], (fy - far) / 90.0),
            coverage(fy - far),
        );
        colour = mix(colour, [34.0, 24.0, 62.0], coverage(fy - near));
        image::Rgba([colour[0] as u8, colour[1] as u8, colour[2] as u8, 255])
    });
    png_bytes(&picture)
}

/// A square tile of nested squares in three tones.
fn tile_png() -> Vec<u8> {
    let side = 240u32;
    let picture = RgbaImage::from_fn(side, side, |x, y| {
        let centre = side as i32 / 2;
        let ring = (x as i32 - centre).abs().max((y as i32 - centre).abs()) / 20;
        let [r, g, b] = match ring % 3 {
            0 => [249, 115, 22],
            1 => [254, 215, 170],
            _ => [124, 45, 18],
        };
        image::Rgba([r, g, b, 255])
    });
    png_bytes(&picture)
}

/// What the gadget sends with the view, under the keys its `image`
/// nodes name. The key `missing` has no bytes.
fn artwork() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("landscape", landscape_png()),
        ("tile", tile_png()),
        ("pending", landscape_png()),
    ]
}

/// An `image` in a box of `width` by `height` points, whose corners
/// the box rounds and whose margins it fills.
fn picture_box(key: &str, label: &str, fit: ImageFit, width: Size, height: f32) -> Tree {
    Tree::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width,
                height: Size::Points(height),
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Hidden,
        },
        look: surface(Some(Color::SurfaceSubtle), Some(Color::Border), Radius::Lg),
        children: vec![Tree::from(ImageProps {
            source: ImageSource::Key(key.into()),
            alt: Alt::Text(line(label)),
            fit,
        })],
        ..DivProps::default()
    })
}

/// A picture over four boxes: the same square tile contained and
/// covered, a picture still on its way and one that does not come.
fn pictures() -> Tree {
    let labelled = |title: &str, content: Tree| {
        let mut part = stack(
            8.0,
            vec![
                content,
                text(title, TextSize::Sm, Weight::Medium, Color::TextSecondary),
            ],
        );
        part.sizing.grow = 1.0;
        part.sizing.basis = Size::Points(0.0);
        Tree::from(part)
    };
    let small = Size::Fraction(1.0);
    page(
        16.0,
        vec![
            picture_box(
                "landscape",
                "A landscape at dusk",
                ImageFit::Cover,
                Size::Fraction(1.0),
                212.0,
            ),
            row(
                14.0,
                vec![
                    labelled(
                        "Contain",
                        picture_box("tile", "A tile", ImageFit::Contain, small, 124.0),
                    ),
                    labelled(
                        "Cover",
                        picture_box("tile", "A tile", ImageFit::Cover, small, 124.0),
                    ),
                    labelled(
                        "On its way",
                        picture_box(
                            "pending",
                            "A picture waiting for its turn",
                            ImageFit::Cover,
                            small,
                            124.0,
                        ),
                    ),
                    labelled(
                        "Does not come",
                        picture_box(
                            "missing",
                            "A picture that failed",
                            ImageFit::Cover,
                            small,
                            124.0,
                        ),
                    ),
                ],
            ),
        ],
    )
}

// =========================================================
// actionable: choosing a sound output
// =========================================================

pub(super) const ACTIONABLE: GalleryScene =
    GalleryScene::new("primitives-actionable", "sound ", "sound ", sound_output);

/// The look of a row that can be selected: a clear 2 point left edge
/// that becomes the accent bar, a fill that follows the selection, and
/// the fills of the pressed state.
fn selectable_look() -> Look {
    Look {
        base: Style {
            border: Some(Color::Clear),
            border_sides: Some(BorderSides::LEFT),
            border_width: Some(2.0),
            ..Style::default()
        },
        hover: Some(Style {
            fill: Some(Color::Hover),
            ..Style::default()
        }),
        selected: Some(Style {
            fill: Some(Color::Selection),
            border: Some(Color::Accent(Step::of(9))),
            ..Style::default()
        }),
        pressed: Some(Style {
            fill: Some(Color::Active),
            ..Style::default()
        }),
        ..Look::default()
    }
}

/// Audio outputs as rows built from `div`, `icon` and `text`. Each row is
/// one `actionable` that carries its key, its label and its action, and
/// the nodes inside it change with the state of the row: the selected
/// row's icon and text turn to the accent, a disabled row's text steps
/// back.
fn sound_output() -> Tree {
    let device = |key: &str, icon: &str, name: &str, detail: &str, disabled: bool| {
        let states = |selected: Color| States {
            selected: Some(selected),
            ..States::default()
        };
        let mut look = selectable_look();
        if disabled {
            look.hover = None;
            look.pressed = None;
        }
        let content = Tree::from(DivProps {
            layout: Layout {
                align: Align::Center,
                gap: Space::Points(14.0),
                padding: Edges {
                    top: Space::Points(0.0),
                    right: Space::Points(20.0),
                    bottom: Space::Points(0.0),
                    left: Space::Points(18.0),
                },
                ..Layout::default()
            },
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Auto,
                    height: Size::Points(60.0),
                },
                ..Sizing::default()
            },
            look,
            children: vec![
                Tree::from(IconProps {
                    icon: hero(icon),
                    size: IconSize::Lg,
                    color: if disabled {
                        Color::TextMuted
                    } else {
                        Color::TextSecondary
                    },
                    color_in: states(Color::Accent(Step::of(11))),
                    label: None,
                }),
                Tree::from(DivProps {
                    layout: Layout {
                        axis: Axis::Vertical,
                        ..Layout::default()
                    },
                    sizing: Sizing {
                        grow: 1.0,
                        ..Sizing::default()
                    },
                    children: vec![
                        Tree::from(TextProps {
                            text: Block::sanitized(name),
                            size: TextSize::Base,
                            weight: Weight::Medium,
                            color: if disabled {
                                Color::TextMuted
                            } else {
                                Color::Text
                            },
                            color_in: states(Color::Accent(Step::of(11))),
                            ..TextProps::default()
                        }),
                        text(
                            detail,
                            TextSize::Sm,
                            Weight::Regular,
                            if disabled {
                                Color::TextMuted
                            } else {
                                Color::TextSecondary
                            },
                        ),
                    ],
                    ..DivProps::default()
                }),
            ],
            ..DivProps::default()
        });
        Tree::from(ActionableProps {
            key: key.into(),
            label: line(name),
            actions: Actions::new().primary("Use as output", format!("use {key}")),
            disabled,
            query_preview: None,
            child: content,
        })
    };
    let devices = vec![
        device(
            "speakers",
            "speaker-wave",
            "Built-in speakers",
            "Default output, 62 % volume",
            false,
        ),
        device(
            "display",
            "computer-desktop",
            "Studio display",
            "USB audio",
            false,
        ),
        device(
            "headphones",
            "musical-note",
            "Wireless headphones",
            "Bluetooth, 80 % battery",
            false,
        ),
        device(
            "conference",
            "microphone",
            "Conference speaker",
            "Not connected",
            true,
        ),
        device("television", "tv", "Living room television", "HDMI", false),
    ];
    let list = Tree::from(TabgroupProps {
        key: "outputs".into(),
        active: true,
        initial: None,
        child: stacked(0.0, devices),
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            inset(
                20.0,
                18.0,
                stacked(
                    4.0,
                    vec![
                        text(
                            "Sound output",
                            TextSize::TwoXl,
                            Weight::Semibold,
                            Color::Text,
                        ),
                        text(
                            "Choose where sound plays. A row that is not connected stays dimmed.",
                            TextSize::Base,
                            Weight::Regular,
                            Color::TextSecondary,
                        ),
                    ],
                ),
            ),
            list,
        ])
    })
}

/// The same rows with the pointer down on the third: the pressed look of
/// its `div`.
pub(super) const ACTIONABLE_PRESSED: GalleryScene = GalleryScene {
    pointer: Some(Pointer {
        x: 300.0,
        y: 300.0,
        pressed: true,
    }),
    ..GalleryScene::new(
        "primitives-actionable-pressed",
        "sound ",
        "sound ",
        sound_output,
    )
};

// =========================================================
// tabgroup: periods in one tab stop
// =========================================================

pub(super) const TABGROUP: GalleryScene =
    GalleryScene::new("primitives-tabgroup", "activity ", "activity ", activity).pressing(&["tab"]);

/// Two groups of choices, a period and a measure. Each is one tab stop:
/// Tab moves between the groups and the arrow keys inside one. The first
/// group has the keyboard's focus, which draws its ring round the member
/// the group rests on.
fn activity() -> Tree {
    let pill = |key: &str, label: &str| {
        let states = |selected: Color| States {
            selected: Some(selected),
            ..States::default()
        };
        Tree::from(ActionableProps {
            key: key.into(),
            label: line(label),
            actions: Actions::new().primary(label, format!("show {key}")),
            disabled: false,
            query_preview: None,
            child: Tree::from(DivProps {
                layout: Layout {
                    align: Align::Center,
                    justify: Justify::Center,
                    padding: inner(16.0, 0.0),
                    ..Layout::default()
                },
                sizing: Sizing {
                    size: Dimensions {
                        width: Size::Auto,
                        height: Size::Points(32.0),
                    },
                    ..Sizing::default()
                },
                look: Look {
                    base: Style {
                        fill: Some(Color::Neutral(Step::of(3))),
                        border: Some(Color::Clear),
                        radius: Some(Radius::Full),
                        ..Style::default()
                    },
                    hover: Some(Style {
                        fill: Some(Color::Neutral(Step::of(4))),
                        ..Style::default()
                    }),
                    selected: Some(Style {
                        fill: Some(Color::Accent(Step::of(3))),
                        border: Some(Color::Accent(Step::of(9))),
                        ..Style::default()
                    }),
                    focus_ring: true,
                    ..Look::default()
                },
                children: vec![Tree::from(TextProps {
                    text: Block::sanitized(label),
                    size: TextSize::Base,
                    weight: Weight::Medium,
                    color: Color::TextSecondary,
                    color_in: states(Color::Accent(Step::of(11))),
                    ..TextProps::default()
                })],
                ..DivProps::default()
            }),
        })
    };
    let group_of = |key: &str, initial: &str, pills: Vec<Tree>, active: bool| {
        Tree::from(TabgroupProps {
            key: key.into(),
            active,
            initial: Some(initial.into()),
            child: row(8.0, pills),
        })
    };
    let bar = |height: f32, today: bool| {
        Tree::from(DivProps {
            sizing: Sizing {
                grow: 1.0,
                basis: Size::Points(0.0),
                size: Dimensions {
                    width: Size::Auto,
                    height: Size::Points(height),
                },
                ..Sizing::default()
            },
            look: surface(
                Some(Color::Accent(Step::of(if today { 9 } else { 5 }))),
                None,
                Radius::Md,
            ),
            ..DivProps::default()
        })
    };
    let chart = Tree::from(DivProps {
        layout: Layout {
            align: Align::End,
            gap: Space::Points(10.0),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(216.0),
            },
            ..Sizing::default()
        },
        children: [112.0, 152.0, 84.0, 180.0, 216.0, 68.0, 122.0]
            .into_iter()
            .enumerate()
            .map(|(day, height)| bar(height, day == 4))
            .collect(),
        ..DivProps::default()
    });
    let days = row(
        10.0,
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .map(|day| {
                let mut label = text(day, TextSize::Sm, Weight::Regular, Color::TextSecondary);
                if let Primitive::Text(props) = &mut label {
                    props.align = torchsnap_ui_kit::tokens::TextAlign::Center;
                }
                Tree::from(DivProps {
                    sizing: Sizing {
                        grow: 1.0,
                        basis: Size::Points(0.0),
                        ..Sizing::default()
                    },
                    children: vec![label],
                    ..DivProps::default()
                })
            })
            .collect(),
    );
    page(
        16.0,
        vec![
            text("Activity", TextSize::TwoXl, Weight::Semibold, Color::Text),
            row(
                24.0,
                vec![
                    group_of(
                        "period",
                        "week",
                        vec![
                            pill("day", "Day"),
                            pill("week", "Week"),
                            pill("month", "Month"),
                            pill("year", "Year"),
                        ],
                        true,
                    ),
                    spacer(),
                    group_of(
                        "measure",
                        "builds",
                        vec![pill("builds", "Builds"), pill("deploys", "Deploys")],
                        false,
                    ),
                ],
            ),
            stacked(8.0, vec![chart, days]),
            text(
                "Friday had the most builds this week.",
                TextSize::Base,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ],
    )
}

// =========================================================
// overlay: moving notes to a folder
// =========================================================

pub(super) const OVERLAY: GalleryScene =
    GalleryScene::new("primitives-overlay", "notes ", "notes ", move_notes);

/// A picker over a list. The overlay holds its own tab stops: Escape
/// sends its `dismiss` message, and the view behind it takes no keys.
fn move_notes() -> Tree {
    let notes = [
        ("Release checklist", "Edited 2 hours ago"),
        ("Meeting agenda", "Edited yesterday"),
        ("Roadmap draft", "Edited yesterday"),
        ("Reading list", "Edited 3 days ago"),
        ("Packing list", "Edited last week"),
        ("Trip ideas", "Edited 2 weeks ago"),
        ("Book recommendations", "Edited 3 weeks ago"),
    ];
    let rows = notes
        .iter()
        .map(|(title, edited)| {
            list_entry(ListEntry {
                icon: Some(hero("document-text")),
                subtitle: Some(Subtitle::Text(line(edited))),
                actions: Actions::new().primary("Open", format!("open {title}")),
                ..ListEntry::new(*title, line(title))
            })
        })
        .collect::<Vec<_>>();
    let folder = |key: &str, icon: &str, name: &str, count: &str| {
        Tree::from(ActionableProps {
            key: key.into(),
            label: line(name),
            actions: Actions::new().primary("Move here", format!("move {key}")),
            disabled: false,
            query_preview: None,
            child: Tree::from(DivProps {
                layout: Layout {
                    align: Align::Center,
                    gap: Space::Points(12.0),
                    padding: inner(14.0, 0.0),
                    ..Layout::default()
                },
                sizing: Sizing {
                    size: Dimensions {
                        width: Size::Auto,
                        height: Size::Points(44.0),
                    },
                    ..Sizing::default()
                },
                look: Look {
                    base: Style {
                        border: Some(Color::Clear),
                        radius: Some(Radius::Md),
                        ..Style::default()
                    },
                    selected: Some(Style {
                        fill: Some(Color::Selection),
                        border: Some(Color::Accent(Step::of(9))),
                        ..Style::default()
                    }),
                    ..Look::default()
                },
                children: vec![
                    glyph(icon, IconSize::Md, Color::TextSecondary),
                    Tree::from(DivProps {
                        sizing: Sizing {
                            grow: 1.0,
                            ..Sizing::default()
                        },
                        children: vec![text(name, TextSize::Base, Weight::Medium, Color::Text)],
                        ..DivProps::default()
                    }),
                    text(count, TextSize::Sm, Weight::Regular, Color::TextSecondary),
                ],
                ..DivProps::default()
            }),
        })
    };
    let folders = Tree::from(TabgroupProps {
        key: "folders".into(),
        active: true,
        initial: Some("projects".into()),
        child: stacked(
            4.0,
            vec![
                folder("inbox", "inbox", "Inbox", "12 notes"),
                folder("projects", "folder", "Projects", "8 notes"),
                folder("reading", "book-open", "Reading", "5 notes"),
                folder("archive", "archive-box", "Archive", "143 notes"),
            ],
        ),
    });
    let picker = Tree::from(OverlayProps {
        label: line("Move notes to a folder"),
        dismiss: Some("dismiss".to_owned()),
        child: kit_column(Column {
            gap: 14.0,
            padding: padding(18.0, 18.0),
            ..Column::new(vec![
                stacked(
                    2.0,
                    vec![
                        text(
                            "Move 3 notes to",
                            TextSize::Xl,
                            Weight::Semibold,
                            Color::Text,
                        ),
                        text(
                            "Pick a folder. The notes keep their tags.",
                            TextSize::Sm,
                            Weight::Regular,
                            Color::TextSecondary,
                        ),
                    ],
                ),
                folders,
                row(
                    8.0,
                    vec![
                        spacer(),
                        button(Button {
                            kind: ButtonKind::Quiet,
                            ..Button::new(
                                "cancel",
                                line("Cancel"),
                                Actions::new().primary("Cancel", "dismiss".to_owned()),
                            )
                        }),
                        button(Button {
                            kind: ButtonKind::Filled(Scale::Accent),
                            icon: Some(hero("folder-arrow-down")),
                            ..Button::new(
                                "move",
                                line("Move here"),
                                Actions::new().primary("Move here", "move".to_owned()),
                            )
                        }),
                    ],
                ),
            ])
        }),
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![list(List::new("notes", line("Notes"), rows)), picker])
    })
}

// =========================================================
// animate: a sync in progress
// =========================================================

pub(super) const ANIMATE: GalleryScene =
    GalleryScene::new("primitives-animate", "sync ", "sync ", sync_progress).loading();

/// The three animations, each around the one child it moves: an icon
/// that spins, placeholder lines that pulse, and a bar that slides along
/// a track. The picture is a still frame. The host draws the same frame
/// whenever Reduce Motion is on, and the gallery turns it on.
fn sync_progress() -> Tree {
    let animated =
        |animation: Animation, child: Tree| Tree::from(AnimateProps { animation, child });
    let block = |width: f32, height: f32| {
        Tree::from(DivProps {
            sizing: fixed_box(width, height),
            look: surface(Some(Color::Placeholder), None, Radius::Md),
            ..DivProps::default()
        })
    };
    let panel = |title: &str, note: &str, content: Tree| {
        Tree::from(DivProps {
            layout: Layout {
                axis: Axis::Vertical,
                gap: Space::Points(12.0),
                padding: inner(18.0, 16.0),
                ..Layout::default()
            },
            look: surface(Some(Color::SurfaceSubtle), Some(Color::Border), Radius::Xl),
            children: vec![
                row(
                    8.0,
                    vec![
                        text(title, TextSize::Base, Weight::Semibold, Color::Text),
                        text(note, TextSize::Sm, Weight::Regular, Color::TextSecondary),
                    ],
                ),
                content,
            ],
            ..DivProps::default()
        })
    };
    let spinning = panel(
        "spin",
        "turns an icon",
        row(
            12.0,
            vec![
                animated(
                    Animation::Spin,
                    glyph("arrow-path", IconSize::Lg, Color::Accent(Step::of(9))),
                ),
                stacked(
                    2.0,
                    vec![
                        text(
                            "Syncing 128 notes",
                            TextSize::Base,
                            Weight::Medium,
                            Color::Text,
                        ),
                        text(
                            "41 of 128 uploaded",
                            TextSize::Sm,
                            Weight::Regular,
                            Color::TextSecondary,
                        ),
                    ],
                ),
            ],
        ),
    );
    let pulsing = panel(
        "pulse",
        "fades a placeholder in and out",
        animated(
            Animation::Pulse,
            stacked(
                10.0,
                vec![block(260.0, 14.0), block(420.0, 12.0), block(340.0, 12.0)],
            ),
        ),
    );
    let track = Tree::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(6.0),
            },
            ..Sizing::default()
        },
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Hidden,
        },
        look: surface(Some(Color::Border), None, Radius::Full),
        children: vec![animated(
            Animation::Slide,
            Tree::from(DivProps {
                sizing: fixed_box(120.0, 6.0),
                look: surface(Some(Color::Accent(Step::of(9))), None, Radius::Full),
                ..DivProps::default()
            }),
        )],
        ..DivProps::default()
    });
    let sliding = panel(
        "slide",
        "moves a child along its parent",
        stacked(
            10.0,
            vec![
                text(
                    "Waiting for the server",
                    TextSize::Base,
                    Weight::Medium,
                    Color::Text,
                ),
                track,
            ],
        ),
    );
    page(
        14.0,
        vec![
            text("Sync", TextSize::TwoXl, Weight::Semibold, Color::Text),
            spinning,
            pulsing,
            sliding,
        ],
    )
}

// =========================================================
// virtual_list: an agenda with sections
// =========================================================

pub(super) const VIRTUAL_LIST: GalleryScene =
    GalleryScene::new("primitives-virtual-list", "agenda ", "agenda ", agenda);

/// The nodes of a `placeholder` row: a block the row's height, which the
/// host draws for every row the gadget has not sent.
fn placeholder_row(height: f32) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            align: Align::Center,
            padding: inner(20.0, 0.0),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(height),
            },
            ..Sizing::default()
        },
        children: vec![Tree::from(DivProps {
            sizing: fixed_box(240.0, 14.0),
            look: surface(Some(Color::Placeholder), None, Radius::Md),
            ..DivProps::default()
        })],
        ..DivProps::default()
    })
}

/// A `virtual_list` built from its props: a row height of its own, a
/// section header height and rows that are not list entries. Each row is
/// an `actionable` around a free layout of a time, a coloured bar, a
/// title and a place.
fn agenda() -> Tree {
    const ROW_HEIGHT: f32 = 60.0;
    const SECTION_HEIGHT: f32 = 36.0;
    let events = [
        ("09:30", "Planning", "Room Birch, 45 min", Scale::Accent),
        ("11:00", "Design review", "Room Cedar, 30 min", Scale::Info),
        (
            "13:00",
            "Lunch with the team",
            "Garden terrace",
            Scale::Success,
        ),
        ("15:30", "Release sync", "Video call, 25 min", Scale::Accent),
        (
            "10:00",
            "Customer workshop",
            "Room Birch, 2 h",
            Scale::Warning,
        ),
        ("14:00", "Retrospective", "Room Cedar, 1 h", Scale::Info),
        (
            "09:00",
            "Quarterly planning",
            "Main hall, all day",
            Scale::Accent,
        ),
        ("16:00", "Demo day", "Main hall, 1 h", Scale::Danger),
    ];
    let row_of = |index: usize, (time, title, place, tone): &(&str, &str, &str, Scale)| {
        let states = |selected: Color| States {
            selected: Some(selected),
            ..States::default()
        };
        Tree::from(ActionableProps {
            key: format!("event-{index}"),
            label: line(title),
            actions: Actions::new().primary("Open event", format!("open {index}")),
            disabled: false,
            query_preview: None,
            child: Tree::from(DivProps {
                layout: Layout {
                    align: Align::Center,
                    gap: Space::Points(14.0),
                    padding: Edges {
                        top: Space::Points(0.0),
                        right: Space::Points(20.0),
                        bottom: Space::Points(0.0),
                        left: Space::Points(18.0),
                    },
                    ..Layout::default()
                },
                sizing: Sizing {
                    size: Dimensions {
                        width: Size::Auto,
                        height: Size::Points(ROW_HEIGHT),
                    },
                    ..Sizing::default()
                },
                look: selectable_look(),
                children: vec![
                    cell(
                        48.0,
                        Tree::from(TextProps {
                            text: Block::sanitized(time),
                            size: TextSize::Md,
                            weight: Weight::Medium,
                            family: Family::Mono,
                            color: Color::TextSecondary,
                            color_in: states(Color::Accent(Step::of(11))),
                            ..TextProps::default()
                        }),
                    ),
                    Tree::from(DivProps {
                        sizing: fixed_box(4.0, 34.0),
                        look: surface(Some(tone.step(Step::of(9))), None, Radius::Full),
                        ..DivProps::default()
                    }),
                    stacked(
                        1.0,
                        vec![
                            text(title, TextSize::Base, Weight::Medium, Color::Text),
                            text(place, TextSize::Sm, Weight::Regular, Color::TextSecondary),
                        ],
                    ),
                ],
                ..DivProps::default()
            }),
        })
    };
    let rows: Vec<Tree> = events
        .iter()
        .enumerate()
        .map(|(index, event)| row_of(index, event))
        .collect();
    let sections = vec![
        torchsnap_ui_kit::primitives::Section {
            title: line("Today"),
            first: 0,
        },
        torchsnap_ui_kit::primitives::Section {
            title: line("Tomorrow"),
            first: 4,
        },
        torchsnap_ui_kit::primitives::Section {
            title: line("Thursday"),
            first: 6,
        },
    ];
    Tree::from(VirtualListProps {
        key: "agenda".into(),
        label: line("Agenda"),
        row_height: ROW_HEIGHT,
        section_height: Some(SECTION_HEIGHT),
        total: rows.len() as u32,
        offset: 0,
        rows: rows.into(),
        sections,
        placeholder: placeholder_row(ROW_HEIGHT),
        scroll_x: false,
        reading: false,
        active: true,
    })
}

// =========================================================
// virtual_grid: the steps of the accent scale
// =========================================================

pub(super) const VIRTUAL_GRID: GalleryScene = GalleryScene {
    moves: &[(ViewSelectionMove::Right, 8)],
    ..GalleryScene::new("primitives-virtual-grid", "scale ", "scale ", accent_steps)
};

/// A `virtual_grid` of cells that are not the kit's `grid` cells: a
/// colour swatch that fills most of the cell over its name and its job.
/// The grid fits as many columns of at least 150 points as the width
/// holds and makes each cell 1.2 times as wide as high.
fn accent_steps() -> Tree {
    let jobs = [
        "Background",
        "Subtle background",
        "Element at rest",
        "Element hovered",
        "Element pressed",
        "Subtle border",
        "Border",
        "Hovered border",
        "Solid colour",
        "Solid hovered",
        "Low contrast text",
        "High contrast text",
    ];
    let cells: Vec<Tree> = jobs
        .iter()
        .enumerate()
        .map(|(index, job)| {
            let step = index as u8 + 1;
            Tree::from(ActionableProps {
                key: format!("accent-{step}"),
                label: line(&format!("Accent {step}, {job}")),
                actions: Actions::new().primary("Copy token", format!("copy {step}")),
                disabled: false,
                query_preview: None,
                child: Tree::from(DivProps {
                    layout: Layout {
                        axis: Axis::Vertical,
                        gap: Space::Points(8.0),
                        padding: inner(10.0, 10.0),
                        ..Layout::default()
                    },
                    sizing: Sizing {
                        size: Dimensions {
                            width: Size::Fraction(1.0),
                            height: Size::Fraction(1.0),
                        },
                        ..Sizing::default()
                    },
                    look: Look {
                        base: Style {
                            border: Some(Color::Clear),
                            radius: Some(Radius::Lg),
                            ..Style::default()
                        },
                        selected: Some(Style {
                            fill: Some(Color::Selection),
                            border: Some(Color::Accent(Step::of(9))),
                            ..Style::default()
                        }),
                        ..Look::default()
                    },
                    children: vec![
                        Tree::from(DivProps {
                            sizing: Sizing {
                                grow: 1.0,
                                min: Dimensions {
                                    width: Size::Auto,
                                    height: Size::Points(0.0),
                                },
                                ..Sizing::default()
                            },
                            look: surface(
                                Some(Color::Accent(Step::of(step))),
                                Some(Color::Divider),
                                Radius::Md,
                            ),
                            ..DivProps::default()
                        }),
                        stacked(
                            1.0,
                            vec![
                                text(
                                    &format!("Accent {step}"),
                                    TextSize::Md,
                                    Weight::Medium,
                                    Color::Text,
                                ),
                                Tree::from(TextProps {
                                    text: Block::sanitized(job),
                                    size: TextSize::Xs,
                                    color: Color::TextSecondary,
                                    max_lines: Some(1),
                                    ..TextProps::default()
                                }),
                            ],
                        ),
                    ],
                    ..DivProps::default()
                }),
            })
        })
        .collect();
    Tree::from(VirtualGridProps {
        key: "steps".into(),
        label: line("Steps of the accent scale"),
        min_cell_width: 150.0,
        aspect: 1.2,
        total: cells.len() as u32,
        offset: 0,
        cells: cells.into(),
        placeholder: Tree::from(DivProps {
            look: surface(Some(Color::Placeholder), None, Radius::Lg),
            ..DivProps::default()
        }),
        active: true,
    })
}
