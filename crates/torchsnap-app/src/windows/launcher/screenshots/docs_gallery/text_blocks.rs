// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Text: the blocks that show words, code and times.

use super::*;
use torchsnap_ui_kit::components::{LongText, badge, long_text, spacer};
use torchsnap_ui_kit::primitives::{MarkdownProps, TimeProps};
use torchsnap_ui_kit::tokens::{Family, TimeStyle};

// =========================================================
// Text: a morning summary
// =========================================================

pub(super) const TEXT: GalleryScene =
    GalleryScene::new("text-text", "today ", "today ", morning_summary);

/// Text in the sizes, weights and colours a view reads by.
fn morning_summary() -> Tree {
    let count = |number: &str, label: &str, color: Color| {
        stacked(
            2.0,
            vec![
                text(number, TextSize::ThreeXl, Weight::Semibold, color),
                text(label, TextSize::Sm, Weight::Regular, Color::TextSecondary),
            ],
        )
    };
    let agenda = |start: &str, title: &str| {
        row(
            14.0,
            vec![
                cell(
                    52.0,
                    text(start, TextSize::Base, Weight::Medium, Color::Text),
                ),
                text(title, TextSize::Base, Weight::Regular, Color::TextSecondary),
            ],
        )
    };
    kit_column(Column {
        gap: 16.0,
        padding: padding(28.0, 22.0),
        ..Column::new(vec![
            stacked(
                4.0,
                vec![
                    text(
                        "Thursday, 3 December",
                        TextSize::Base,
                        Weight::Medium,
                        Color::TextSecondary,
                    ),
                    text(
                        "Good morning",
                        TextSize::ThreeXl,
                        Weight::Semibold,
                        Color::Text,
                    ),
                ],
            ),
            text(
                "Three meetings and five tasks are on the list today.",
                TextSize::Lg,
                Weight::Regular,
                Color::Text,
            ),
            text(
                "The first meeting starts at 10:00. The build of release 2.4.0 finished \
                 overnight and every check passed, so nothing is waiting for you there.",
                TextSize::Base,
                Weight::Regular,
                Color::TextSecondary,
            ),
            horizontal_divider(),
            row(
                40.0,
                vec![
                    count("12", "done this week", Color::Success(Step::of(11))),
                    count("3", "due today", Color::Warning(Step::of(11))),
                    count("1", "overdue", Color::Danger(Step::of(11))),
                    count("4", "later", Color::TextMuted),
                ],
            ),
            horizontal_divider(),
            stacked(
                10.0,
                vec![
                    text(
                        "Next up",
                        TextSize::Sm,
                        Weight::Semibold,
                        Color::TextSecondary,
                    ),
                    agenda("10:00", "Planning for the 2.4 release"),
                    agenda("13:30", "Review of the settings design"),
                    agenda("16:00", "Demo for the support team"),
                ],
            ),
            text(
                "Updated a moment ago",
                TextSize::Xs,
                Weight::Regular,
                Color::TextMuted,
            ),
        ])
    })
}

// =========================================================
// Long text: a deploy log
// =========================================================

pub(super) const LONG_TEXT: GalleryScene =
    GalleryScene::new("text-long-text", "log ", "log ", deploy_log);

/// Lines the view scrolls, in the monospaced font. The list holds every
/// line and draws only those in view, so a log of any length is the same
/// call.
fn deploy_log() -> Tree {
    const LOG: &str = "\
12:04:51  Fetching the release manifest
12:04:52  Resolved 214 packages in 0.8 s
12:04:52  Compiling torchsnap-core v2.4.0
12:04:58  Compiling torchsnap-ui v2.4.0
12:05:09  Compiling torchsnap-app v2.4.0
12:05:31  Finished release profile in 40.2 s
12:05:31  Running 412 tests
12:05:44  test result: ok. 412 passed; 0 failed; 0 ignored
12:05:44  Signing Torchsnap.app with the hardened runtime
12:05:47  Submitting the archive for notarization
12:06:12  Notarization accepted
12:06:13  Stapling the ticket
12:06:13  Building Torchsnap.dmg
12:06:21  Writing the update archive Torchsnap.app.tar.gz
12:06:22  Writing release.json
12:06:23  Uploading 4 files
12:06:41  Upload finished, 3 of 4 files were new
12:06:41  The release is staged and waiting for a go
12:06:41  Done in 1 min 50 s";
    let header = kit_column(Column {
        padding: padding(24.0, 14.0),
        ..Column::new(vec![row(
            10.0,
            vec![
                text("Release build", TextSize::Lg, Weight::Semibold, Color::Text),
                spacer(),
                badge("Passed", Scale::Success),
            ],
        )])
    });
    let log = long_text(LongText {
        family: Family::Mono,
        ..LongText::new("log", Block::sanitized(LOG))
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![header, horizontal_divider(), log])
    })
}

// =========================================================
// Code: a gadget's catalog
// =========================================================

pub(super) const CODE: GalleryScene =
    GalleryScene::new("text-code", "snippet ", "snippet ", gadget_snippet);

/// A block of code that does not wrap and scrolls sideways.
fn gadget_snippet() -> Tree {
    const SOURCE: &str = "\
use torchsnap_gadget_sdk::prelude::*;

struct HelloWorld;
define_gadget!(HelloWorld);

enum Command { Greet }

impl Gadget for HelloWorld {
    type Msg = Command;

    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item(\"greet\", \"Say Hello\")
                .icon(Icon::HeroIcon(\"hand-raised\".into()))
                .primary(\"Run\", Command::Greet),
        ]
    }
}";
    let header = kit_column(Column {
        padding: padding(24.0, 14.0),
        ..Column::new(vec![row(
            10.0,
            vec![
                glyph("code-bracket", IconSize::Md, Color::TextSecondary),
                text("src/lib.rs", TextSize::Base, Weight::Medium, Color::Text),
            ],
        )])
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            header,
            horizontal_divider(),
            code(Code::new("lib.rs", Block::sanitized(SOURCE))),
        ])
    })
}

// =========================================================
// Markdown: release notes
// =========================================================

pub(super) const MARKDOWN: GalleryScene =
    GalleryScene::new("text-markdown", "notes ", "notes ", release_notes);

/// Markdown the host parses and draws with the launcher's own text styles.
fn release_notes() -> Tree {
    const SOURCE: &str = "\
# Release 2.4.0

This release adds **dark mode** to the settings page and brings sections to \
lists. Upgrading needs no changes to your gadgets.

## What is new

- Lists take `sections`, each with a title above its first row
- The settings page follows the system appearance
- Facts line up their values in one column

## Fixed

1. Return in a dialog ran the wrong button
2. The grid kept its scroll offset between views

## Upgrading

Run `cargo update -p torchsnap-gadget-sdk` and build again. The \
[gadget guide](https://docs.torchsnap.app/) lists every change to the kit.
";
    kit_column(Column {
        padding: padding(28.0, 20.0),
        ..Column::new(vec![Tree::from(MarkdownProps {
            source: Block::sanitized(SOURCE),
        })])
    })
}

// =========================================================
// Time: a backup
// =========================================================

pub(super) const TIME: GalleryScene = GalleryScene::new("text-time", "backup ", "backup ", backup);

/// Times the host writes in the user's own format, and keeps current.
fn backup() -> Tree {
    // 12:00 UTC on 12 November 2026, a day in every time zone.
    const CREATED: i64 = 1_794_484_800;
    let when = |unix_seconds: i64, style: TimeStyle, color: Color| {
        Tree::from(TimeProps {
            unix_seconds,
            style,
            size: TextSize::Base,
            weight: Weight::Regular,
            family: Family::Sans,
            color,
            color_in: Default::default(),
        })
    };
    let entry = |icon: &str, label: &str, time: Tree| {
        row(
            12.0,
            vec![
                glyph(icon, IconSize::Md, Color::TextSecondary),
                text(label, TextSize::Base, Weight::Regular, Color::Text),
                spacer(),
                time,
            ],
        )
    };
    kit_column(Column {
        gap: 24.0,
        padding: padding(28.0, 24.0),
        ..Column::new(vec![
            row(
                14.0,
                vec![
                    glyph("shield-check", IconSize::Xl, Color::Success(Step::of(9))),
                    stacked(
                        2.0,
                        vec![
                            text(
                                "Backup is up to date",
                                TextSize::TwoXl,
                                Weight::Semibold,
                                Color::Text,
                            ),
                            text(
                                "1 840 files, 6.2 GB",
                                TextSize::Base,
                                Weight::Regular,
                                Color::TextSecondary,
                            ),
                        ],
                    ),
                ],
            ),
            horizontal_divider(),
            entry(
                "clock",
                "Last backup",
                when(minutes_ago(3), TimeStyle::Relative, Color::TextSecondary),
            ),
            entry(
                "arrow-path",
                "Last verified",
                when(minutes_ago(125), TimeStyle::Relative, Color::TextSecondary),
            ),
            entry(
                "app-torchsnap-calendar",
                "First backup",
                when(CREATED, TimeStyle::Date, Color::TextSecondary),
            ),
            entry(
                "calendar-days",
                "Newest snapshot",
                when(minutes_ago(3), TimeStyle::DateTime, Color::TextSecondary),
            ),
            entry(
                "scissors",
                "Last pruned",
                when(
                    minutes_ago(2_880),
                    TimeStyle::Relative,
                    Color::TextSecondary,
                ),
            ),
            entry(
                "archive-box",
                "Oldest snapshot",
                when(CREATED - 90 * 86_400, TimeStyle::Date, Color::TextSecondary),
            ),
        ])
    })
}
