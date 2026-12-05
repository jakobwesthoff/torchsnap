// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the layout primitives: trees drawn by the renderer, the way
//! a tree from a gadget is drawn. No story animates: a frame of an animation depends
//! on when it is captured.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, IntoElement, Window};
use torchsnap_ui::controls::time_label::Now;
use torchsnap_ui::primitive::{ActionableState, Picture, TreeElement, TreeOwner};
use torchsnap_ui_kit::primitives::{
    ActionableProps, Alt, DivProps, IconProps, ImageProps, ImageSource, Layout, Section, Sizing,
    TextProps, TimeProps, VirtualGridProps, VirtualListProps,
};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::tokens::{
    Align, Axis, Color, Display, Grid, Look, Radius, Scale, States, Step, Style, TextSize,
    TimeStyle, TrackMin, Tracks, Weight,
};
use torchsnap_ui_kit::{Actions, Dimensions, Edges, Icon, Primitive, Size, Space};

use super::Story;

pub const STORIES: &[Story] = &[
    Story::new("Primitives", "rows in their states", rows).sized(360.0, 200.0),
    Story::new("Primitives", "text sizes", text_sizes).sized(360.0, 260.0),
    Story::new("Primitives", "scales and fills", scales).sized(360.0, 120.0),
    Story::new("Primitives", "grid div", grid_div).sized(360.0, 120.0),
    Story::new("Primitives", "virtual list with sections", list).sized(360.0, 220.0),
    Story::new("Primitives", "virtual grid", grid).sized(360.0, 180.0),
    Story::new("Primitives", "text alignment and wrapping", text_layout).sized(360.0, 200.0),
    Story::new("Primitives", "text in a row", text_in_a_row).sized(360.0, 240.0),
    Story::new("Primitives", "pictures that do not come", failed_pictures).sized(360.0, 100.0),
    Story::new(
        "Primitives",
        "picture in a rounded box",
        picture_in_a_rounded_box,
    )
    .sized(360.0, 120.0),
];

/// Fixed answers for the stories of primitives and of the components
/// built from them: "row-2" is selected and the clock stands still, so a
/// relative time reads the same in every run.
pub(super) struct StoryHost;

impl TreeOwner<String> for StoryHost {
    fn run(
        &self,
        _: &str,
        _: torchsnap_ui_kit::Slot,
        _: &torchsnap_ui_kit::Action<String>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn dismiss(&self, _: &str, _: &String, _: &mut Window, _: &mut App) {}

    fn actionable_state(&self, path: &str) -> ActionableState {
        ActionableState {
            selected: path.ends_with("/row-2"),
            ..ActionableState::default()
        }
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    // A story loads no pictures, so each one it asks for stays away.
    fn image(&self, _: &str, _: &ImageSource) -> Picture {
        Picture::Failed
    }

    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        Picture::Failed
    }

    fn document(
        &self,
        _: &str,
        source: &torchsnap_ui_kit::text::Block,
    ) -> Option<Arc<torchsnap_markdown::Document>> {
        Some(Arc::new(torchsnap_markdown::parse(source)))
    }

    fn pointed(&self, _: &str, _: gpui::Point<gpui::Pixels>, _: &mut Window, _: &mut App) {}

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        Now {
            unix_seconds: 1_764_201_600,
            utc_offset_seconds: 0,
        }
    }
}

pub(crate) fn line(text: &str) -> Line {
    Line::new(text).expect("a story's line fits")
}

pub(super) fn block(text: &str) -> Block {
    Block::new(text).expect("a story's block fits")
}

pub(crate) fn drawn(tree: Primitive<String>) -> AnyElement {
    let owner = Rc::new(StoryHost) as Rc<dyn TreeOwner<String>>;
    TreeElement::new("story", Arc::new(tree), owner).into_any_element()
}

fn text(text: &str, size: TextSize, color: Color) -> Primitive<String> {
    Primitive::from(TextProps {
        text: block(text),
        size,
        color,
        ..TextProps::default()
    })
}

fn column(gap: f32, children: Vec<Primitive<String>>) -> Primitive<String> {
    Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

/// A list entry: an icon, a title over a subtitle, and a time at the end.
/// Every state has the same 2 px left border, clear until the row is
/// selected, so the content does not move. The selected row takes the
/// selection fill and an accent edge, its subtitle the normal tone.
fn entry(key: &str, title: &str, disabled: bool) -> Primitive<String> {
    let icon = Primitive::from(IconProps {
        icon: Icon::HeroIcon("clipboard".into()),
        size: torchsnap_ui_kit::tokens::IconSize::Md,
        color: Color::TextSecondary,
        color_in: States {
            selected: Some(Color::Accent(Step::of(9))),
            ..States::default()
        },
        label: None,
    });
    let heading = Primitive::from(TextProps {
        text: block(title),
        size: TextSize::Sm,
        weight: Weight::Medium,
        max_lines: Some(1),
        highlights: vec![0, 1],
        ..TextProps::default()
    });
    let subtitle = Primitive::from(TextProps {
        text: block("Copied from the terminal"),
        size: TextSize::Xs,
        color: Color::TextSecondary,
        color_in: States {
            selected: Some(Color::Text),
            ..States::default()
        },
        max_lines: Some(1),
        ..TextProps::default()
    });
    let lines = column(0.0, vec![heading, subtitle]);
    let texts = Primitive::from(DivProps {
        sizing: Sizing {
            grow: 1.0,
            ..Sizing::default()
        },
        children: vec![lines],
        ..DivProps::default()
    });
    let time = Primitive::from(TimeProps {
        unix_seconds: 1_764_201_000,
        style: TimeStyle::Relative,
        size: TextSize::Xs,
        color: Color::TextSecondary,
        ..TimeProps::default()
    });
    let row = Primitive::from(DivProps {
        layout: Layout {
            align: Align::Center,
            gap: Space::Points(10.0),
            padding: Edges::all(Space::Points(8.0)),
            ..Layout::default()
        },
        look: Look {
            base: Style {
                radius: Some(Radius::Md),
                border: Edges {
                    left: Some(Color::Clear),
                    ..Edges::default()
                },
                border_width: Some(2.0),
                ..Style::default()
            },
            selected: Some(Style {
                fill: Some(Color::Selection),
                border: Edges {
                    left: Some(Color::Accent(Step::of(9))),
                    ..Edges::default()
                },
                ..Style::default()
            }),
            disabled: Some(Style {
                fill: Some(Color::SurfaceSubtle),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![icon, texts, time],
        ..DivProps::default()
    });
    Primitive::from(ActionableProps {
        key: key.into(),
        label: line(title),
        actions: Actions::new().primary("Paste", format!("paste:{key}")),
        disabled,
        query_preview: None,
        child: row,
    })
}

fn rows(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(column(
        4.0,
        vec![
            entry("row-1", "git status", false),
            entry("row-2", "cargo nextest run", false),
            entry("row-3", "rm -rf target", true),
        ],
    ))
}

fn text_sizes(_: &mut Window, _: &mut App) -> AnyElement {
    let sizes = [
        (TextSize::TwoXs, "2xs, 10 px"),
        (TextSize::Xs, "xs, 11 px"),
        (TextSize::Sm, "sm, 12 px"),
        (TextSize::Md, "md, 13 px"),
        (TextSize::Base, "base, 14 px"),
        (TextSize::Lg, "lg, 16 px"),
        (TextSize::Xl, "xl, 18 px"),
        (TextSize::TwoXl, "2xl, 20 px"),
        (TextSize::ThreeXl, "3xl, 28 px"),
    ];
    drawn(column(
        2.0,
        sizes
            .into_iter()
            .map(|(size, name)| text(name, size, Color::Text))
            .collect(),
    ))
}

fn scales(_: &mut Window, _: &mut App) -> AnyElement {
    // Each scale as a pill: its text step on its fill at rest.
    let scales = [
        (Scale::Neutral, "neutral"),
        (Scale::Accent, "accent"),
        (Scale::Success, "success"),
        (Scale::Warning, "warning"),
        (Scale::Danger, "danger"),
        (Scale::Info, "info"),
    ];
    let badges = scales
        .into_iter()
        .map(|(scale, name)| {
            let label = text(name, TextSize::Xs, scale.step(Step::of(11)));
            Primitive::from(DivProps {
                layout: Layout {
                    padding: Edges {
                        top: Space::Points(2.0),
                        right: Space::Points(8.0),
                        bottom: Space::Points(2.0),
                        left: Space::Points(8.0),
                    },
                    ..Layout::default()
                },
                look: Look {
                    base: Style {
                        fill: Some(scale.step(Step::of(3))),
                        radius: Some(Radius::Full),
                        ..Style::default()
                    },
                    ..Look::default()
                },
                children: vec![label],
                ..DivProps::default()
            })
        })
        .collect();
    let row = Primitive::from(DivProps {
        layout: Layout {
            gap: Space::Points(6.0),
            ..Layout::default()
        },
        children: badges,
        ..DivProps::default()
    });
    let boxes = [
        Color::SurfaceSubtle,
        Color::SurfaceSubtle,
        Color::Accent(Step::of(9)),
        Color::Selection,
    ]
    .into_iter()
    .map(|fill| {
        Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(40.0),
                    height: Size::Points(24.0),
                },
                ..Sizing::default()
            },
            look: Look {
                base: Style {
                    fill: Some(fill),
                    border: Edges::all(Some(Color::Divider)),
                    radius: Some(Radius::Sm),
                    ..Style::default()
                },
                ..Look::default()
            },
            ..DivProps::default()
        })
    })
    .collect();
    let fills = Primitive::from(DivProps {
        layout: Layout {
            gap: Space::Points(6.0),
            ..Layout::default()
        },
        children: boxes,
        ..DivProps::default()
    });
    drawn(column(12.0, vec![row, fills]))
}

fn grid_div(_: &mut Window, _: &mut App) -> AnyElement {
    let cells: Vec<Primitive<String>> =
        ["Copied", "3 min ago", "Size", "42 B", "Source", "Terminal"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let color = if index % 2 == 0 {
                    Color::TextSecondary
                } else {
                    Color::Text
                };
                text(name, TextSize::Xs, color)
            })
            .collect();
    drawn(Primitive::from(DivProps {
        layout: Layout {
            display: Display::Grid(Grid {
                tracks: Tracks::Columns,
                count: 2,
                min: TrackMin::Zero,
            }),
            gap: Space::Points(4.0),
            ..Layout::default()
        },
        children: cells,
        ..DivProps::default()
    }))
}

/// The placeholder of a row not sent yet: two muted bars.
fn placeholder_row() -> Primitive<String> {
    let bar = |width: f32| {
        Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(width),
                    height: Size::Points(8.0),
                },
                ..Sizing::default()
            },
            look: Look {
                base: Style {
                    fill: Some(Color::Neutral(Step::of(3))),
                    radius: Some(Radius::Sm),
                    ..Style::default()
                },
                ..Look::default()
            },
            ..DivProps::default()
        })
    };
    Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            justify: torchsnap_ui_kit::tokens::Justify::Center,
            gap: Space::Points(4.0),
            padding: Edges::all(Space::Points(8.0)),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        children: vec![bar(160.0), bar(100.0)],
        ..DivProps::default()
    })
}

/// The placeholder of a cell not sent yet: a muted square in its middle.
fn placeholder_cell() -> Primitive<String> {
    let square = Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(24.0),
                height: Size::Points(24.0),
            },
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                fill: Some(Color::Neutral(Step::of(3))),
                radius: Some(Radius::Sm),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    });
    Primitive::from(DivProps {
        layout: Layout {
            align: Align::Center,
            justify: torchsnap_ui_kit::tokens::Justify::Center,
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(1.0),
                height: Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        children: vec![square],
        ..DivProps::default()
    })
}

fn pane(height: f32, child: Primitive<String>) -> Primitive<String> {
    Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(1.0),
                height: Size::Points(height),
            },
            ..Sizing::default()
        },
        children: vec![child],
        ..DivProps::default()
    })
}

fn list(_: &mut Window, _: &mut App) -> AnyElement {
    let rows = vec![
        entry("row-1", "git status", false),
        entry("row-2", "cargo nextest run", false),
    ];
    let list = Primitive::from(VirtualListProps {
        key: "story-list".into(),
        label: line("History"),
        row_height: 52.0,
        section_height: Some(24.0),
        total: Some(40),
        offset: 0,
        rows: rows.into(),
        sections: vec![
            Section {
                title: line("Today"),
                first: 0,
            },
            Section {
                title: line("Yesterday"),
                first: 2,
            },
        ],
        placeholder: placeholder_row(),
        scroll_x: false,
        reading: false,
        active: false,
    });
    drawn(pane(200.0, list))
}

fn grid(_: &mut Window, _: &mut App) -> AnyElement {
    let names = [
        "star", "heart", "bolt", "fire", "sun", "moon", "cloud", "gift", "bell", "cake",
    ];
    let cells = names
        .into_iter()
        .map(|name| {
            let icon = Primitive::from(IconProps {
                icon: Icon::HeroIcon(name.into()),
                size: torchsnap_ui_kit::tokens::IconSize::Md,
                color: Color::Text,
                color_in: States::default(),
                label: Some(line(name)),
            });
            Primitive::from(DivProps {
                layout: Layout {
                    align: Align::Center,
                    justify: torchsnap_ui_kit::tokens::Justify::Center,
                    ..Layout::default()
                },
                sizing: Sizing {
                    size: Dimensions {
                        width: Size::Fraction(1.0),
                        height: Size::Fraction(1.0),
                    },
                    ..Sizing::default()
                },
                children: vec![icon],
                ..DivProps::default()
            })
        })
        .collect();
    let grid = Primitive::from(VirtualGridProps {
        key: "story-grid".into(),
        label: line("Symbols"),
        min_cell_width: 48.0,
        aspect: 1.0,
        section_height: None,
        total: Some(14),
        offset: 0,
        cells,
        sections: Vec::new(),
        placeholder: placeholder_cell(),
        active: false,
    });
    drawn(pane(160.0, grid))
}

/// The same sentence wrapping at the start, the centre and the end of a
/// box, and once not wrapping, cut by its box.
fn text_layout(_: &mut Window, _: &mut App) -> AnyElement {
    use torchsnap_ui_kit::tokens::{OverflowMode, TextAlign};
    let sentence = "A sentence long enough to wrap onto a second line in this box";
    let boxed = |align, wrap| {
        Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(240.0),
                    height: Size::Auto,
                },
                ..Sizing::default()
            },
            // A column, whose text child takes the box's width and wraps
            // inside it.
            layout: Layout {
                axis: Axis::Vertical,
                ..Layout::default()
            },
            overflow: torchsnap_ui_kit::tokens::Overflow {
                x: OverflowMode::Hidden,
                y: OverflowMode::Visible,
            },
            look: Look {
                base: Style {
                    border: Edges::all(Some(Color::Divider)),
                    ..Style::default()
                },
                ..Look::default()
            },
            children: vec![Primitive::from(TextProps {
                text: block(sentence),
                align,
                wrap,
                ..TextProps::default()
            })],
            ..DivProps::default()
        })
    };
    drawn(Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![
            boxed(TextAlign::Start, true),
            boxed(TextAlign::Center, true),
            boxed(TextAlign::End, true),
            boxed(TextAlign::Start, false),
        ],
        ..DivProps::default()
    }))
}

/// A long text in a row of a 240 point box, with the box's overflow
/// hidden: beside an icon, beside a short label, and beside the same label
/// in a `div` that does not shrink. A wrapping text shrinks to the room the
/// row leaves it and wraps there; so does the bare label, which breaks
/// mid-word, while the label in its `div` stays whole.
fn text_in_a_row(_: &mut Window, _: &mut App) -> AnyElement {
    let sentence = "A sentence long enough to wrap onto a second line in this box";
    let row = |first: Primitive<String>| {
        Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(240.0),
                    height: Size::Auto,
                },
                ..Sizing::default()
            },
            layout: Layout {
                gap: Space::Points(8.0),
                align: Align::Start,
                ..Layout::default()
            },
            overflow: torchsnap_ui_kit::tokens::Overflow {
                x: torchsnap_ui_kit::tokens::OverflowMode::Hidden,
                y: torchsnap_ui_kit::tokens::OverflowMode::Visible,
            },
            look: Look {
                base: Style {
                    border: Edges::all(Some(Color::Divider)),
                    ..Style::default()
                },
                ..Look::default()
            },
            children: vec![
                first,
                Primitive::from(TextProps {
                    text: block(sentence),
                    ..TextProps::default()
                }),
            ],
            ..DivProps::default()
        })
    };
    let icon = Primitive::from(IconProps {
        icon: Icon::HeroIcon("clipboard".into()),
        size: Default::default(),
        color: Color::TextSecondary,
        color_in: Default::default(),
        label: None,
    });
    let label = || text("Note", TextSize::Base, Color::TextSecondary);
    let kept_whole = Primitive::from(DivProps {
        sizing: Sizing {
            shrink: 0.0,
            ..Sizing::default()
        },
        children: vec![label()],
        ..DivProps::default()
    });
    drawn(Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![row(icon), row(label()), row(kept_whole)],
        ..DivProps::default()
    }))
}

/// An image in a 4:3 box and picture icons of three sizes whose pictures
/// do not come, as the story's owner has none: each box keeps the still
/// placeholder. A picture on its way shows the same placeholder at the
/// bright end of its pulse, once the loading wait has passed.
fn failed_pictures(_: &mut Window, _: &mut App) -> AnyElement {
    use torchsnap_ui_kit::tokens::IconSize;
    let image = Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(96.0),
                height: Size::Points(72.0),
            },
            ..Sizing::default()
        },
        children: vec![Primitive::from(ImageProps {
            source: ImageSource::Key("photo".into()),
            alt: Alt::Text(line("A photo")),
            fit: Default::default(),
        })],
        ..DivProps::default()
    });
    let icon = |size| {
        Primitive::from(IconProps {
            icon: Icon::AssetIcon("icon.png".into()),
            size,
            color: Color::Text,
            color_in: States::default(),
            label: None,
        })
    };
    drawn(Primitive::from(DivProps {
        layout: Layout {
            align: Align::Center,
            gap: Space::Points(16.0),
            ..Layout::default()
        },
        children: vec![
            image,
            icon(IconSize::Sm),
            icon(IconSize::Md),
            icon(IconSize::Lg),
        ],
        ..DivProps::default()
    }))
}

/// A picture that does not come, as the only child of a box with a 16
/// point radius and a border. The placeholder follows the curve inside the
/// border instead of standing square over it.
fn picture_in_a_rounded_box(_: &mut Window, _: &mut App) -> AnyElement {
    let picture = Primitive::from(ImageProps {
        source: ImageSource::Key("photo".into()),
        alt: Alt::Text(line("A photo")),
        fit: Default::default(),
    });
    drawn(Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(160.0),
                height: Size::Points(96.0),
            },
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                fill: Some(Color::Surface),
                border: Edges::all(Some(Color::Border)),
                radius: Some(Radius::TwoXl),
                ..Style::default()
            },
            ..Look::default()
        },
        children: vec![picture],
        ..DivProps::default()
    }))
}
