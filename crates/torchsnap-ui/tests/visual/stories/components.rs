// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the shared components, drawn by the renderer as a gadget's
//! tree is. The spinner, indeterminate progress and the placeholders are
//! left out: they animate, and a placeholder shows only after the loading
//! wait, so a capture would hold nothing fixed.

use gpui::{AnyElement, App, Window};
use torchsnap_ui_kit::components::column as kit_column;
use torchsnap_ui_kit::components::*;
use torchsnap_ui_kit::primitives::{ActionableProps, DivProps, Layout, TextProps};
use torchsnap_ui_kit::tokens::{Align, Axis, Color, Look, Radius, Scale, Style};
use torchsnap_ui_kit::{Actions, Edges, Icon, Primitive, Size, Space};

use super::Story;
use super::primitives::{block, drawn, line};

pub const STORIES: &[Story] = &[
    Story::new("Components", "list entries", entries).sized(400.0, 240.0),
    Story::new("Components", "compact list entries", compact_entries).sized(400.0, 132.0),
    Story::new("Components", "badges", badges).sized(360.0, 40.0),
    Story::new("Components", "card", card_story).sized(400.0, 136.0),
    Story::new("Components", "group", group_story).sized(360.0, 160.0),
    Story::new("Components", "group selected at its ends", group_ends).sized(360.0, 200.0),
    Story::new("Components", "facts", facts_story).sized(360.0, 190.0),
    Story::new("Components", "buttons", buttons).sized(400.0, 80.0),
    Story::new("Components", "empty state", empty).sized(360.0, 160.0),
    Story::new("Components", "list with detail", list_with_detail_story).sized(560.0, 240.0),
    Story::new(
        "Components",
        "list with detail, wide",
        list_with_detail_wide_story,
    )
    .sized(680.0, 240.0),
    Story::new("Components", "code", code_story).sized(360.0, 100.0),
    Story::new("Components", "long text", long_text_story).sized(360.0, 100.0),
    Story::new("Components", "progress", progress_story).sized(360.0, 60.0),
];

/// `children` stacked with `gap` points between them.
fn column(gap: f32, children: Vec<Primitive<String>>) -> Primitive<String> {
    Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

fn text(text: &str) -> Primitive<String> {
    Primitive::from(TextProps {
        text: block(text),
        ..TextProps::default()
    })
}

fn entry(key: &str, title: &str, size: EntrySize) -> Primitive<String> {
    list_entry(ListEntry {
        icon: Some(Icon::HeroIcon("clipboard".into())),
        subtitle: Some(Subtitle::Text(line(
            "Copied from the terminal, with a subtitle long enough to wrap onto a second line",
        ))),
        size,
        accessories: vec![
            Accessory::Text(line("2 KB")),
            Accessory::Badge {
                label: line("Pinned"),
                scale: Scale::Accent,
            },
        ],
        title_highlights: vec![0, 1, 2],
        subtitle_highlights: vec![12, 13, 14],
        ..ListEntry::new(key, line(title))
    })
}

fn entries(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(column(
        0.0,
        vec![
            entry("row-1", "cargo test", EntrySize::Single),
            entry("row-2", "cargo build", EntrySize::Single),
            entry("row-3", "cargo clippy", EntrySize::Double),
        ],
    ))
}

/// A history as the clipboard lists it: small titles over the time each
/// entry was copied, relative to the story host's clock.
fn compact_entries(_: &mut Window, _: &mut App) -> AnyElement {
    let rows = [
        ("clip-1", "document-text", "cargo test --workspace", 120),
        ("clip-2", "photo", "Image (1280×800)", 3 * 3600),
        ("clip-3", "folder", "notes.md", 2 * 86_400),
    ];
    drawn(column(
        0.0,
        rows.into_iter()
            .map(|(key, icon, title, seconds_ago)| {
                list_entry(ListEntry {
                    icon: Some(Icon::HeroIcon(icon.into())),
                    subtitle: Some(Subtitle::Time {
                        unix_seconds: 1_764_201_600 - seconds_ago,
                    }),
                    size: EntrySize::Compact,
                    text: EntryText::Small,
                    ..ListEntry::new(key, line(title))
                })
            })
            .collect(),
    ))
}

fn badges(_: &mut Window, _: &mut App) -> AnyElement {
    let scales = [
        ("Draft", Scale::Neutral),
        ("New", Scale::Accent),
        ("Done", Scale::Success),
        ("Beta", Scale::Warning),
        ("Failed", Scale::Danger),
    ];
    let badges = scales
        .into_iter()
        .map(|(label, scale)| badge(line(label), scale))
        .collect();
    drawn(Primitive::from(DivProps {
        layout: Layout {
            gap: Space::Points(6.0),
            ..Layout::default()
        },
        children: badges,
        ..DivProps::default()
    }))
}

/// A card unselected above one selected, on the surface a launcher card or
/// a settings section gives it: the card draws no surface of its own. The
/// story host selects "row-2", so the second card shows the accent bar and
/// the selection fill.
fn card_story(_: &mut Window, _: &mut App) -> AnyElement {
    let selectable = |key: &str, expression: &str| {
        Primitive::from(ActionableProps {
            key: key.into(),
            label: line(expression),
            actions: Actions::new(),
            disabled: false,
            query_preview: None,
            child: card(text(expression)),
        })
    };
    let surface = Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            gap: Space::Points(8.0),
            padding: Edges::all(Space::Points(8.0)),
            ..Layout::default()
        },
        look: Look {
            base: Style {
                fill: Some(Color::Surface),
                radius: Some(Radius::Md),
                ..Style::default()
            },
            ..Look::default()
        },
        children: vec![
            selectable("row-1", "2 + 2 = 4"),
            selectable("row-2", "3 * 7 = 21"),
        ],
        ..DivProps::default()
    });
    drawn(surface)
}

fn group_story(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(group(
        Some(line("Recent")),
        vec![
            entry("row-1", "cargo test", EntrySize::Single),
            entry("row-2", "cargo build", EntrySize::Single),
        ],
    ))
}

/// The story host selects "row-2": it is the first row of one group and
/// the only row of another, so the selection fill and the accent bar
/// follow the corners at the top and at all four.
fn group_ends(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(column(
        16.0,
        vec![
            group(
                None,
                vec![
                    entry("row-2", "cargo build", EntrySize::Single),
                    entry("row-3", "cargo test", EntrySize::Single),
                ],
            ),
            group(None, vec![entry("row-2", "cargo run", EntrySize::Single)]),
        ],
    ))
}

fn sample_facts() -> Vec<Fact> {
    vec![
        Fact {
            label: line("Size"),
            value: FactValue::Text(line("2 KB")),
        },
        Fact {
            label: line("Source"),
            value: FactValue::Text(line("Terminal")),
        },
        Fact {
            label: line("Copied"),
            value: FactValue::Time {
                unix_seconds: 1_764_201_000,
            },
        },
    ]
}

fn facts_story(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(column(
        16.0,
        vec![
            facts(Facts::new(sample_facts())),
            facts(Facts {
                layout: FactsLayout::Cells,
                ..Facts::new(sample_facts())
            }),
        ],
    ))
}

fn buttons(_: &mut Window, _: &mut App) -> AnyElement {
    let kinds = [
        ("primary", "Save", ButtonKind::Filled(Scale::Accent)),
        ("destructive", "Delete", ButtonKind::Filled(Scale::Danger)),
        ("quiet", "Skip", ButtonKind::Quiet),
        ("outline", "Cancel", ButtonKind::Outline),
    ];
    let row = kinds
        .into_iter()
        .map(|(key, label, kind)| {
            button(Button {
                kind,
                ..Button::new(key, line(label), Actions::new())
            })
        })
        .chain([button(Button {
            size: ButtonSize::Small,
            icon: Some(Icon::HeroIcon("star".into())),
            ..Button::new("small", line("Star"), Actions::new())
        })])
        .collect();
    drawn(Primitive::from(DivProps {
        layout: Layout {
            gap: Space::Points(8.0),
            align: Align::Center,
            ..Layout::default()
        },
        children: row,
        ..DivProps::default()
    }))
}

fn empty(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(empty_state(EmptyState {
        icon: Some(Icon::HeroIcon("inbox".into())),
        description: Some(line("Copy something to see it here.")),
        ..EmptyState::new(line("No clips yet"))
    }))
}

/// The narrow case: the list column leaves its entries a few letters of text.
fn list_with_detail_story(_: &mut Window, _: &mut App) -> AnyElement {
    list_with_detail_sample()
}

/// The same list at the width of the launcher's card (`CARD_WIDTH`, 680
/// points), to show how an entry reads where users see it.
fn list_with_detail_wide_story(_: &mut Window, _: &mut App) -> AnyElement {
    list_with_detail_sample()
}

/// The detail as the clipboard history lays it out: over the pane's whole
/// height, its content in a scroll area, and its facts under it.
fn list_with_detail_sample() -> AnyElement {
    let padding = |left, right, top, bottom| Edges {
        top,
        right,
        bottom,
        left,
    };
    let content = kit_column(Column {
        gap: 12.0,
        padding: padding(DETAIL_PADDING, DETAIL_PADDING, DETAIL_PADDING, 0.0),
        ..Column::new(vec![text(
            "cargo build --release --target x86_64-unknown-linux-gnu, copied from the terminal",
        )])
    });
    let footer = kit_column(Column {
        gap: 12.0,
        padding: padding(DETAIL_PADDING, DETAIL_PADDING, 12.0, DETAIL_PADDING),
        ..Column::new(vec![
            horizontal_divider(),
            facts(Facts {
                layout: FactsLayout::Cells,
                ..Facts::new(sample_facts())
            }),
        ])
    });
    let mut detail = kit_column(Column::new(vec![
        scroll_area("detail-row-2", vec![content]).scrolled_by_search_field(),
        footer,
    ]));
    if let Primitive::Div(div) = &mut detail {
        div.sizing.grow = 1.0;
        div.sizing.min.height = Size::Points(0.0);
    }
    let rows = vec![
        entry("row-1", "cargo test", EntrySize::Single),
        entry("row-2", "cargo build", EntrySize::Single),
    ];
    drawn(list_with_detail(ListWithDetail::new(
        List::new("history", line("History"), rows),
        Some(detail),
    )))
}

fn code_story(_: &mut Window, _: &mut App) -> AnyElement {
    // The middle line runs past the area; the list scrolls sideways to it.
    let source = block(
        "fn main() {\n    let config = std::env::var(\"TORCHSNAP_CONFIG\").unwrap_or_else(|_| default_path());\n}",
    );
    drawn(code(Code::new("source", source.clone())))
}

fn long_text_story(_: &mut Window, _: &mut App) -> AnyElement {
    // The middle line runs past the area; the list scrolls sideways to it.
    let log = block(
        "Backup started\nCopied 3 of 4 folders to the external disk, 2.1 GB in 41 seconds, 12 files skipped\nBackup finished",
    );
    drawn(long_text(LongText::new("log", log)))
}

fn progress_story(_: &mut Window, _: &mut App) -> AnyElement {
    drawn(progress(Some(line("Copying 3 of 4")), Some(0.75)))
}
