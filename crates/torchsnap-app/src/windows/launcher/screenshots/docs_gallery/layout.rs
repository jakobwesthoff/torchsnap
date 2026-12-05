// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout: what holds and separates other content.

use super::*;
use torchsnap_ui_kit::components::{
    Button, ButtonKind, Fact, FactValue, FactsLayout, badge, button, card, facts, group, spacer,
    vertical_divider,
};
use torchsnap_ui_kit::primitives::TabgroupProps;

// =========================================================
// Column, row and spacer: a release ready to publish
// =========================================================

pub(super) const COLUMN: GalleryScene =
    GalleryScene::new("layout-column", "release ", "release ", release_summary);

/// A column with gaps and padding, a row beside an icon, and a spacer that
/// pushes the buttons to the bottom of the view.
fn release_summary() -> Tree {
    let check = |label: &str| {
        row(
            10.0,
            vec![
                glyph("check-circle", IconSize::Md, Color::Success(Step::of(9))),
                text(label, TextSize::Base, Weight::Regular, Color::Text),
            ],
        )
    };
    let heading = row(
        14.0,
        vec![
            glyph("rocket-launch", IconSize::Xl, Color::Accent(Step::of(9))),
            Tree::from(stack(
                2.0,
                vec![
                    text(
                        "Release 2.4.0",
                        TextSize::TwoXl,
                        Weight::Semibold,
                        Color::Text,
                    ),
                    text(
                        "Ready to publish",
                        TextSize::Base,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            )),
        ],
    );
    let buttons = row(
        8.0,
        vec![
            spacer(),
            button(Button {
                kind: ButtonKind::Quiet,
                ..Button::new(
                    "discard",
                    line("Discard draft"),
                    Actions::new().primary("Discard", "discard".to_owned()),
                )
            }),
            button(Button {
                kind: ButtonKind::Filled(Scale::Accent),
                icon: Some(hero("arrow-up-tray")),
                ..Button::new(
                    "publish",
                    line("Publish release"),
                    Actions::new().primary("Publish", "publish".to_owned()),
                )
            }),
        ],
    );
    fill_height(kit_column(Column {
        gap: 20.0,
        padding: padding(28.0, 24.0),
        ..Column::new(vec![
            heading,
            text(
                "The last run of the checks passed on every platform. Publishing tags \
                 the commit, uploads the build and posts the notes to the changelog.",
                TextSize::Base,
                Weight::Regular,
                Color::Text,
            ),
            kit_column(Column {
                gap: 12.0,
                ..Column::new(vec![
                    check("All 412 tests pass"),
                    check("Changelog is up to date"),
                    check("Version is bumped in both manifests"),
                    check("The signed build is notarized"),
                    check("The update feed validates"),
                    check("The docs for the release are published"),
                ])
            }),
            spacer(),
            buttons,
        ])
    }))
}

// =========================================================
// Group: preferences in two groups
// =========================================================

pub(super) const GROUP: GalleryScene =
    GalleryScene::new("layout-group", "settings ", "settings ", preferences);

/// Two titled groups of rows, a hairline between the rows of each.
fn preferences() -> Tree {
    // A row of a group: the label at the start, its value at the end.
    let setting = |label: &str, value: Tree| {
        kit_column(Column {
            padding: padding(16.0, 14.0),
            ..Column::new(vec![row(
                12.0,
                vec![
                    text(label, TextSize::Base, Weight::Regular, Color::Text),
                    spacer(),
                    value,
                ],
            )])
        })
    };
    let value = |content: &str| {
        text(
            content,
            TextSize::Base,
            Weight::Regular,
            Color::TextSecondary,
        )
    };
    kit_column(Column {
        gap: 16.0,
        padding: padding(24.0, 20.0),
        ..Column::new(vec![
            group(
                Some(line("Appearance")),
                vec![
                    setting("Theme", value("Follow the system")),
                    setting("Accent colour", value("Orange")),
                    setting("Text size", value("Default")),
                    setting("Reduce motion", badge("Off", Scale::Neutral)),
                ],
            ),
            group(
                Some(line("Behaviour")),
                vec![
                    setting("Open at login", badge("On", Scale::Success)),
                    setting("Check for updates", value("Every day")),
                    setting("Keep the clipboard history", value("30 days")),
                ],
            ),
        ])
    })
}

// =========================================================
// Card: the answer of a conversion
// =========================================================

pub(super) const CARD: GalleryScene =
    GalleryScene::new("layout-card", "convert ", "convert ", unit_conversion);

/// A card around the answer of a conversion, which the user selects and
/// copies, above a group of other units and the facts of the conversion.
fn unit_conversion() -> Tree {
    let answer = card(stacked(
        4.0,
        vec![
            text(
                "3.11 miles",
                TextSize::ThreeXl,
                Weight::Semibold,
                Color::Text,
            ),
            text("5 km", TextSize::Sm, Weight::Regular, Color::TextSecondary),
        ],
    ));
    // A lone actionable never takes the search field's Return, the tabgroup
    // around it does, so Return copies the answer.
    let stop = Tree::from(TabgroupProps {
        key: "entry".into(),
        active: true,
        initial: None,
        child: Tree::from(ActionableProps {
            key: "result".into(),
            label: line("3.11 miles"),
            actions: Actions::new().primary("Copy to Clipboard", "copy 3.11 miles".to_owned()),
            disabled: false,
            query_preview: None,
            child: answer,
        }),
    });
    let unit = |name: &str, value: &str| {
        kit_column(Column {
            padding: padding(16.0, 12.0),
            ..Column::new(vec![row(
                12.0,
                vec![
                    text(name, TextSize::Base, Weight::Regular, Color::Text),
                    spacer(),
                    text(value, TextSize::Base, Weight::Regular, Color::TextSecondary),
                ],
            )])
        })
    };
    let fact = |label: &str, value: FactValue| Fact {
        label: line(label),
        value,
    };
    kit_column(Column {
        gap: 18.0,
        ..Column::new(vec![
            stop,
            kit_column(Column {
                gap: 18.0,
                padding: padding(20.0, 0.0),
                ..Column::new(vec![
                    group(
                        Some(line("The same distance in")),
                        vec![
                            unit("Metres", "5 000"),
                            unit("Yards", "5 468"),
                            unit("Feet", "16 404"),
                            unit("Nautical miles", "2.70"),
                        ],
                    ),
                    facts(
                        vec![
                            fact("Rate", FactValue::Text(line("1 km = 0.6214 miles"))),
                            fact("Rounded to", FactValue::Text(line("2 decimals"))),
                            fact(
                                "Converted",
                                FactValue::Time {
                                    unix_seconds: minutes_ago(1),
                                },
                            ),
                        ],
                        FactsLayout::Rows,
                        TextSize::Base,
                    ),
                ])
            }),
        ])
    })
}

// =========================================================
// Scroll area: the changelog
// =========================================================

pub(super) const SCROLL_AREA: GalleryScene =
    GalleryScene::new("layout-scroll-area", "changelog ", "changelog ", changelog);

/// A header that stays, over a scroll area holding more than the view
/// shows.
fn changelog() -> Tree {
    let release = |version: &str, date: &str, changes: &[(&str, &str)]| {
        let mut parts = vec![row(
            10.0,
            vec![
                text(version, TextSize::Lg, Weight::Semibold, Color::Text),
                text(date, TextSize::Sm, Weight::Regular, Color::TextMuted),
            ],
        )];
        parts.extend(changes.iter().map(|(kind, change)| {
            row(
                10.0,
                vec![
                    cell(
                        64.0,
                        text(kind, TextSize::Sm, Weight::Medium, Color::TextSecondary),
                    ),
                    text(change, TextSize::Base, Weight::Regular, Color::Text),
                ],
            )
        }));
        kit_column(Column {
            gap: 8.0,
            ..Column::new(parts)
        })
    };
    let header = kit_column(Column {
        padding: padding(24.0, 14.0),
        ..Column::new(vec![row(
            10.0,
            vec![
                text("Changelog", TextSize::Xl, Weight::Semibold, Color::Text),
                spacer(),
                badge("Latest 2.4.0", Scale::Accent),
            ],
        )])
    });
    let releases = scroll_area(
        "releases",
        vec![kit_column(Column {
            gap: 30.0,
            padding: padding(24.0, 16.0),
            ..Column::new(vec![
                release(
                    "2.4.0",
                    "3 December",
                    &[
                        ("Added", "Dark mode for the settings page"),
                        ("Added", "Sections in lists"),
                        ("Added", "A button kind for destructive actions"),
                        ("Fixed", "The grid kept its scroll offset"),
                    ],
                ),
                release(
                    "2.3.2",
                    "19 November",
                    &[
                        ("Fixed", "Return in a dialog ran the wrong button"),
                        ("Fixed", "Progress bars above 100 percent"),
                        ("Fixed", "A dialog without a cancel button"),
                    ],
                ),
                release(
                    "2.3.1",
                    "12 November",
                    &[
                        ("Changed", "Facts line up their values in a column"),
                        ("Fixed", "Badges in selected rows were hard to read"),
                    ],
                ),
                release(
                    "2.3.0",
                    "29 October",
                    &[
                        ("Added", "Placeholders while a list loads"),
                        ("Added", "The clipboard shows copied files"),
                        ("Changed", "Entries take a compact size"),
                    ],
                ),
                release(
                    "2.2.0",
                    "8 October",
                    &[("Added", "Gadgets can open views behind a prefix")],
                ),
            ])
        })],
    );
    column(0.0, vec![header, horizontal_divider(), releases])
}

// =========================================================
// Dividers: a pull request
// =========================================================

pub(super) const DIVIDERS: GalleryScene =
    GalleryScene::new("layout-dividers", "pr ", "pr ", pull_request);

/// Hairlines between the parts of a column, and between the facts of a
/// row.
fn pull_request() -> Tree {
    let separated = |parts: Vec<Tree>| {
        let mut items = Vec::new();
        for (index, part) in parts.into_iter().enumerate() {
            if index > 0 {
                items.push(vertical_divider());
            }
            items.push(part);
        }
        row(14.0, items)
    };
    let detail = |content: &str| {
        text(
            content,
            TextSize::Base,
            Weight::Regular,
            Color::TextSecondary,
        )
    };
    let check = |label: &str, result: Tree| {
        row(
            10.0,
            vec![
                glyph("check-circle", IconSize::Md, Color::Success(Step::of(9))),
                text(label, TextSize::Base, Weight::Regular, Color::Text),
                spacer(),
                result,
            ],
        )
    };
    kit_column(Column {
        gap: 16.0,
        padding: padding(24.0, 20.0),
        ..Column::new(vec![
            stacked(
                8.0,
                vec![
                    text(
                        "Add dark mode to the settings page",
                        TextSize::TwoXl,
                        Weight::Semibold,
                        Color::Text,
                    ),
                    separated(vec![
                        badge("Open", Scale::Success),
                        detail("#482"),
                        detail("4 files changed"),
                        detail("+182 -41"),
                        detail("opened 2 hours ago"),
                    ]),
                ],
            ),
            horizontal_divider(),
            text(
                "The settings page followed the light palette even with the system in dark \
                 mode. It now reads the palette from the theme like the launcher does, so \
                 both windows change together.",
                TextSize::Base,
                Weight::Regular,
                Color::Text,
            ),
            horizontal_divider(),
            stacked(
                12.0,
                vec![
                    text(
                        "Checks",
                        TextSize::Sm,
                        Weight::Semibold,
                        Color::TextSecondary,
                    ),
                    check("Build", detail("2 min 14 s")),
                    check("Tests", detail("412 passed")),
                    check("Lint", detail("no warnings")),
                    check("Pictures", detail("0 changed")),
                ],
            ),
            horizontal_divider(),
            stacked(
                12.0,
                vec![
                    text(
                        "Labels",
                        TextSize::Sm,
                        Weight::Semibold,
                        Color::TextSecondary,
                    ),
                    row(
                        8.0,
                        vec![
                            badge("settings", Scale::Neutral),
                            badge("dark mode", Scale::Info),
                            badge("ready to merge", Scale::Success),
                        ],
                    ),
                ],
            ),
        ])
    })
}
