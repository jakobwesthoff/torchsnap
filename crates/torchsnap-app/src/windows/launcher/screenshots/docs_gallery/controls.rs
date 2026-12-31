// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Controls and feedback: what a user acts on and what shows that
//! something is under way.

use super::*;
use torchsnap_ui_kit::components::{
    Button, ButtonKind, ButtonSize, Dialog, DialogAction, EmptyState, badge, button, dialog,
    empty_state, progress, spacer, spinner, status_line, whole_view_area,
};

// =========================================================
// Button: exporting a report
// =========================================================

pub(super) const BUTTON: GalleryScene =
    GalleryScene::new("controls-button", "export ", "export ", export_report);

/// Every kind and size of button, an icon on some, and a disabled one.
fn export_report() -> Tree {
    let make = |key: &str, label: &str, kind: ButtonKind, size: ButtonSize, icon: Option<&str>| {
        button(Button {
            kind,
            size,
            icon: icon.map(hero),
            ..Button::new(
                key,
                line(label),
                Actions::new().primary(label, key.to_owned()),
            )
        })
    };
    let regular = ButtonSize::Regular;
    let small = ButtonSize::Small;
    let caption = |title: &str| text(title, TextSize::Sm, Weight::Semibold, Color::TextSecondary);
    kit_column(Column {
        gap: 30.0,
        padding: padding(28.0, 26.0),
        ..Column::new(vec![
            stacked(
                6.0,
                vec![
                    text(
                        "Export report",
                        TextSize::TwoXl,
                        Weight::Semibold,
                        Color::Text,
                    ),
                    text(
                        "Choose how to send the report. A large export runs in the background.",
                        TextSize::Base,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            ),
            stacked(
                10.0,
                vec![
                    caption("Actions"),
                    row(
                        10.0,
                        vec![
                            make(
                                "export",
                                "Export as PDF",
                                ButtonKind::Filled(Scale::Accent),
                                regular,
                                Some("arrow-down-tray"),
                            ),
                            make(
                                "copy",
                                "Copy link",
                                ButtonKind::Outline,
                                regular,
                                Some("link"),
                            ),
                            make("cancel", "Cancel", ButtonKind::Quiet, regular, None),
                        ],
                    ),
                ],
            ),
            stacked(
                10.0,
                vec![
                    caption("Small"),
                    row(
                        8.0,
                        vec![
                            make(
                                "preview",
                                "Preview",
                                ButtonKind::Filled(Scale::Accent),
                                small,
                                None,
                            ),
                            make("rename", "Rename", ButtonKind::Outline, small, None),
                            make("archive", "Archive", ButtonKind::Quiet, small, None),
                        ],
                    ),
                ],
            ),
            stacked(
                10.0,
                vec![
                    caption("Destructive"),
                    row(
                        10.0,
                        vec![
                            make(
                                "delete",
                                "Delete report",
                                ButtonKind::Filled(Scale::Danger),
                                regular,
                                Some("trash"),
                            ),
                            make(
                                "keep",
                                "Archive instead",
                                ButtonKind::Outline,
                                regular,
                                Some("archive-box"),
                            ),
                        ],
                    ),
                ],
            ),
        ])
    })
}

// =========================================================
// Badge: the state of services
// =========================================================

pub(super) const BADGE: GalleryScene =
    GalleryScene::new("controls-badge", "services ", "services ", services);

/// A badge beside a heading, and badges at the end of entries, one for each
/// scale.
fn services() -> Tree {
    let services = [
        (
            "api-gateway",
            "Handles 1 200 requests a minute",
            "Running",
            Scale::Success,
        ),
        (
            "worker-pool",
            "3 of 8 workers are busy",
            "Degraded",
            Scale::Warning,
        ),
        ("database", "Primary, 14 GB", "Running", Scale::Success),
        ("cache", "Stopped 12 minutes ago", "Stopped", Scale::Danger),
        (
            "search-index",
            "Rebuilding, 64 % done",
            "Updating",
            Scale::Info,
        ),
        ("scheduler", "Next job at 18:00", "New", Scale::Accent),
        ("mailer", "No messages queued", "Idle", Scale::Neutral),
    ];
    let rows = services
        .iter()
        .map(|(name, detail, state, scale)| {
            list_entry(ListEntry {
                icon: Some(hero("server")),
                subtitle: Some(Subtitle::Text(line(detail))),
                accessories: vec![Accessory::Badge {
                    label: line(state),
                    scale: *scale,
                }],
                actions: Actions::new().primary("Open", format!("open {name}")),
                ..ListEntry::new(*name, line(name))
            })
        })
        .collect::<Vec<_>>();
    let header = kit_column(Column {
        padding: padding(14.0, 12.0),
        ..Column::new(vec![row(
            8.0,
            vec![
                text("Services", TextSize::Xl, Weight::Semibold, Color::Text),
                spacer(),
                badge("1 degraded", Scale::Warning),
                badge("1 stopped", Scale::Danger),
            ],
        )])
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            header,
            list(List::new("services", line("Services"), rows)),
        ])
    })
}

// =========================================================
// Progress: downloads
// =========================================================

pub(super) const PROGRESS: GalleryScene =
    GalleryScene::new("controls-progress", "downloads ", "downloads ", downloads);

/// Bars at every point of a download: partway, of unknown length, done and
/// waiting.
fn downloads() -> Tree {
    kit_column(Column {
        gap: 24.0,
        padding: padding(28.0, 24.0),
        ..Column::new(vec![
            text("Downloads", TextSize::TwoXl, Weight::Semibold, Color::Text),
            progress(Some(line("Torchsnap-2.4.0.dmg, 24 of 38 MB")), Some(0.62)),
            progress(
                Some(line("ubuntu-26.04-desktop-amd64.iso, 1.8 of 5.9 GB")),
                Some(0.31),
            ),
            progress(Some(line("backup-2026-12-03.tar.zst, preparing")), None),
            progress(Some(line("fonts.zip, finished")), Some(1.0)),
            progress(Some(line("datasheet.pdf, waiting")), Some(0.0)),
            progress(Some(line("release-notes.md, 9 of 12 KB")), Some(0.75)),
            progress(Some(line("screenshots.zip, 410 of 960 MB")), Some(0.43)),
        ])
    })
}

// =========================================================
// Spinner: updating gadgets
// =========================================================

pub(super) const SPINNER: GalleryScene =
    GalleryScene::new("controls-spinner", "update ", "update ", updating_gadgets);

/// A spinner beside the task under way, and check marks for what is done.
fn updating_gadgets() -> Tree {
    let done = |name: &str, version: &str| {
        row(
            12.0,
            vec![
                glyph("check-circle", IconSize::Md, Color::Success(Step::of(9))),
                text(name, TextSize::Base, Weight::Regular, Color::Text),
                spacer(),
                text(
                    version,
                    TextSize::Base,
                    Weight::Regular,
                    Color::TextSecondary,
                ),
            ],
        )
    };
    let waiting = |name: &str| {
        row(
            12.0,
            vec![
                glyph("clock", IconSize::Md, Color::TextMuted),
                text(name, TextSize::Base, Weight::Regular, Color::TextMuted),
                spacer(),
                text("Waiting", TextSize::Base, Weight::Regular, Color::TextMuted),
            ],
        )
    };
    kit_column(Column {
        gap: 20.0,
        padding: padding(28.0, 24.0),
        ..Column::new(vec![
            row(
                12.0,
                vec![
                    spinner(),
                    text(
                        "Updating gadgets",
                        TextSize::TwoXl,
                        Weight::Semibold,
                        Color::Text,
                    ),
                ],
            ),
            horizontal_divider(),
            done("Calculator", "1.8.2"),
            done("Emoji Picker", "2.0.1"),
            done("Clipboard", "3.1.0"),
            done("ZeroTier", "1.2.4"),
            row(
                12.0,
                vec![
                    spinner(),
                    text("Awake", TextSize::Base, Weight::Medium, Color::Text),
                    spacer(),
                    text(
                        "Downloading 1.4.0",
                        TextSize::Base,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            ),
            waiting("Bangs"),
            waiting("Open URL"),
        ])
    })
}

// =========================================================
// Empty state: a search without results
// =========================================================

pub(super) const EMPTY_STATE: GalleryScene =
    GalleryScene::new("controls-empty-state", "emoji flux", "emoji ", no_results);

/// What a list shows when it has nothing: an icon, a title and a hint,
/// centred in the view's whole area.
fn no_results() -> Tree {
    whole_view_area(kit_column(Column {
        fill: true,
        ..Column::new(vec![
            spacer(),
            empty_state(EmptyState {
                icon: Some(hero("magnifying-glass")),
                description: Some(line("Check the spelling or search for a shorter word.")),
                ..EmptyState::new(line("No emoji match \"flux\""))
            }),
            spacer(),
        ])
    }))
}

// =========================================================
// Dialog: deleting a note
// =========================================================

pub(super) const DIALOG: GalleryScene =
    GalleryScene::new("controls-dialog", "notes ", "notes ", delete_note);

/// A question over the view that asks before something cannot be undone.
fn delete_note() -> Tree {
    let notes = [
        ("Release checklist", "Edited 2 hours ago"),
        ("Meeting agenda", "Edited yesterday"),
        ("Roadmap draft", "Edited yesterday"),
        ("Reading list", "Edited 3 days ago"),
        ("Packing list", "Edited last week"),
        ("Gift ideas", "Edited last week"),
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
    let asking = dialog(Dialog {
        icon: Some(hero("exclamation-triangle")),
        message: Some(Block::sanitized(
            "The note and its history are removed. This cannot be undone.",
        )),
        cancel: Some(DialogAction {
            label: line("Keep note"),
            message: "keep".to_owned(),
        }),
        ..Dialog::new(
            "delete-note",
            Scale::Danger,
            line("Delete \"Release checklist\"?"),
            DialogAction {
                label: line("Delete note"),
                message: "delete".to_owned(),
            },
        )
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![list(List::new("notes", line("Notes"), rows)), asking])
    })
}

// =========================================================
// Status line: a crate search
// =========================================================

pub(super) const STATUS_LINE: GalleryScene = GalleryScene::new(
    "controls-status-line",
    "crates serde",
    "crates ",
    crate_search,
);

/// A line of quiet status text under a list. The status line has no
/// padding: the view places it.
fn crate_search() -> Tree {
    let crates = [
        ("serde", "A serialization framework", "1.0"),
        ("serde_json", "Read and write JSON", "1.0"),
        ("serde_yaml", "Read and write YAML", "0.9"),
        ("serde_with", "Custom de/serialization helpers", "3.12"),
        ("serde_repr", "Derive for C-like enums", "0.1"),
        (
            "serde_urlencoded",
            "The x-www-form-urlencoded format",
            "0.7",
        ),
    ];
    let rows = crates
        .iter()
        .map(|(name, summary, version)| {
            list_entry(ListEntry {
                icon: Some(hero("cube")),
                subtitle: Some(Subtitle::Text(line(summary))),
                accessories: vec![Accessory::Text(line(version))],
                actions: Actions::new().primary("Open", format!("open {name}")),
                ..ListEntry::new(*name, line(name))
            })
        })
        .collect::<Vec<_>>();
    kit_column(Column::new(vec![
        list(List::new("crates", line("Crates"), rows)),
        kit_column(Column {
            padding: Edges {
                top: 8.0,
                right: 20.0,
                bottom: 12.0,
                left: 20.0,
            },
            ..Column::new(vec![status_line("6 of 1 204 matches, sorted by relevance")])
        }),
    ]))
}
