// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Collections: lists, a list beside a detail, a grid, sections and the
//! placeholders of rows on their way.

use super::*;
use torchsnap_ui_kit::components::{
    EntryText, Fact, FactValue, Facts, FactsLayout, ListWithDetail, Share, facts, list_with_detail,
    placeholder_rows, scroll_area, whole_view_area,
};
use torchsnap_ui_kit::primitives::Section;

// =========================================================
// List: a file search
// =========================================================

pub(super) const LIST: GalleryScene =
    GalleryScene::new("collections-list", "files config", "files ", file_search);

/// A list of entries with a title, a subtitle and what the entry shows at
/// its end. The query's matches are marked in each title.
fn file_search() -> Tree {
    // The files, their folders and sizes, and how long ago they changed.
    let files = [
        (
            "config.toml",
            "gadgets/com-example-template",
            "1 KB",
            12,
            "document-text",
        ),
        (
            "config.rs",
            "crates/torchsnap-core/src/settings",
            "6 KB",
            95,
            "code-bracket",
        ),
        (
            "app-config.json",
            "packaging/macos",
            "2 KB",
            1_440,
            "document-text",
        ),
        (
            "config_tests.rs",
            "crates/torchsnap-core/src/settings",
            "9 KB",
            95,
            "code-bracket",
        ),
        (
            "config.example.toml",
            "docs",
            "1 KB",
            4_300,
            "document-text",
        ),
        ("configure.sh", "tools", "3 KB", 20_000, "command-line"),
        ("reconfigure.md", "docs/guides", "4 KB", 43_000, "document"),
        (
            "Config.plist",
            "packaging/macos",
            "1 KB",
            90_000,
            "cog-6-tooth",
        ),
    ];
    let rows = files
        .iter()
        .map(|(name, folder, size, minutes, icon)| {
            // UTF-16 offsets of the letters of "config" in the name.
            let start = name.to_lowercase().find("config").unwrap_or_default() as u32;
            list_entry(ListEntry {
                icon: Some(hero(icon)),
                subtitle: Some(Subtitle::Text(line(folder))),
                accessories: vec![
                    Accessory::Text(line(size)),
                    Accessory::Time {
                        unix_seconds: minutes_ago(*minutes),
                    },
                ],
                title_highlights: (start..start + 6).collect(),
                actions: Actions::new().primary("Open", format!("open {name}")),
                ..ListEntry::new(*name, line(name))
            })
        })
        .collect::<Vec<_>>();
    kit_column(Column {
        fill: true,
        ..Column::new(vec![list(List::new("files", line("Files"), rows))])
    })
}

// =========================================================
// List with detail: the clipboard history
// =========================================================

pub(super) const LIST_WITH_DETAIL: GalleryScene = GalleryScene {
    moves: &[(ViewSelectionMove::Next, CHECKLIST)],
    ..GalleryScene::new(
        "collections-list-with-detail",
        "clip ",
        "clip ",
        clipboard_history,
    )
};

/// One copy of the history, as the clipboard gadget lists it: an icon by
/// the format of the copy, its text or, without text, its format, and
/// when it was copied.
struct Copy {
    format: &'static str,
    text: &'static str,
    minutes: i64,
}

const COPIES: &[Copy] = &[
    Copy {
        format: "text",
        text: "https://docs.torchsnap.app/",
        minutes: 1,
    },
    Copy {
        format: "text",
        text: "cargo build --release --locked",
        minutes: 3,
    },
    Copy {
        format: "html",
        text: "let total: u32 = values.iter().sum();",
        minutes: 6,
    },
    Copy {
        format: "image",
        text: "",
        minutes: 9,
    },
    Copy {
        format: "files",
        text: "",
        minutes: 14,
    },
    Copy {
        format: "text",
        text: "Release checklist\n\n\
               1. Bump the version in both manifests\n\
               2. Move the unreleased notes into the changelog\n\
               3. Run the full test cycle\n\
               4. Build, sign and notarize the bundle\n\
               5. Publish and check the update feed\n\
               6. Tag the docs repository\n\
               7. Post the announcement\n\
               8. Close the milestone\n\
               9. Archive the build logs",
        minutes: 21,
    },
    Copy {
        format: "rtf",
        text: "Agenda for the planning meeting",
        minutes: 35,
    },
    Copy {
        format: "text",
        text: "git rebase --interactive HEAD~3",
        minutes: 52,
    },
    Copy {
        format: "text",
        text: "#E8590C",
        minutes: 61,
    },
    Copy {
        format: "text",
        text: "bun run build",
        minutes: 80,
    },
];

/// The index of the release checklist in [`COPIES`], which the scene
/// selects.
const CHECKLIST: usize = 5;

/// The icon the clipboard gadget gives a format, and the name it lists a
/// copy without text by.
fn format_icon(format: &str) -> &'static str {
    match format {
        "image" => "photo",
        "files" => "folder",
        "html" => "code-bracket",
        "rtf" => "document",
        _ => "document-text",
    }
}

fn format_label(format: &str) -> &'static str {
    match format {
        "image" => "Image",
        "files" => "Files",
        "html" => "HTML",
        "rtf" => "Rich Text",
        _ => "Text",
    }
}

/// The history beside the detail of the selected copy: its text in a scroll
/// area, and under a divider its facts.
fn clipboard_history() -> Tree {
    let rows = COPIES
        .iter()
        .enumerate()
        .map(|(index, copy)| {
            let title = match copy.text.lines().next() {
                Some(first_line) => first_line,
                None => format_label(copy.format),
            };
            list_entry(ListEntry {
                icon: Some(hero(format_icon(copy.format))),
                subtitle: Some(Subtitle::Time {
                    unix_seconds: minutes_ago(copy.minutes),
                }),
                size: EntrySize::Compact,
                text: EntryText::Small,
                actions: Actions::new()
                    .primary("Copy to Clipboard", format!("paste {index}"))
                    .delete(KitAction::labeled("Remove", format!("remove {index}"))),
                ..ListEntry::new(format!("copy-{index}"), line(title))
            })
        })
        .collect::<Vec<_>>();
    let list = List {
        size: EntrySize::Compact,
        ..List::new("history", line("Clipboard history"), rows)
    };

    let copy = &COPIES[CHECKLIST];
    let content = kit_column(Column {
        gap: 12.0,
        padding: Edges {
            top: DETAIL_PADDING,
            right: DETAIL_PADDING,
            bottom: 0.0,
            left: DETAIL_PADDING,
        },
        ..Column::new(vec![code(Code {
            wrap: true,
            ..Code::new("text", Block::sanitized(copy.text))
        })])
    });
    let footer = kit_column(Column {
        gap: 12.0,
        padding: Edges {
            top: 12.0,
            right: DETAIL_PADDING,
            bottom: DETAIL_PADDING,
            left: DETAIL_PADDING,
        },
        ..Column::new(vec![
            horizontal_divider(),
            facts(Facts {
                layout: FactsLayout::Cells,
                ..Facts::new(vec![
                    Fact {
                        label: line("Type"),
                        value: FactValue::Text(line(format_label(copy.format))),
                    },
                    Fact {
                        label: line("Copied"),
                        value: FactValue::Time {
                            unix_seconds: minutes_ago(copy.minutes),
                        },
                    },
                ])
            }),
        ])
    });
    // The detail fills the pane's height, so the facts stand at its bottom.
    let detail = kit_column(Column {
        fill: true,
        ..Column::new(vec![
            scroll_area("checklist", vec![content]).scrolled_by_search_field(),
            footer,
        ])
    });
    // The history takes the whole area however few clips it lists, as the
    // Clipboard Manager's does, which gives the pane its height.
    whole_view_area(list_with_detail(ListWithDetail {
        share: Share::TwoFifths,
        ..ListWithDetail::new(list, Some(detail))
    }))
}

// =========================================================
// Grid: an emoji picker
// =========================================================

pub(super) const GRID: GalleryScene = GalleryScene {
    moves: &[(ViewSelectionMove::Right, STRAWBERRY)],
    ..GalleryScene::new("collections-grid", ":food", ":", emoji_grid)
};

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
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            grid_pane(grid),
            emoji_caption(":strawberry:", Vec::new(), &name, Vec::new()),
        ])
    })
}

/// The index of the strawberry in [`FOOD`], which the scene selects.
const STRAWBERRY: usize = 13;

// =========================================================
// Sections: tasks by when they are due
// =========================================================

pub(super) const SECTIONS: GalleryScene =
    GalleryScene::new("collections-sections", "tasks ", "tasks ", tasks);

/// A list whose rows fall into titled sections, each title above the first
/// row of its section.
fn tasks() -> Tree {
    // The title, when it is due and its priority.
    let tasks = [
        (
            "Reply to the review comments",
            "Yesterday",
            "High",
            Scale::Danger,
        ),
        (
            "Prepare the release notes",
            "Today, 17:00",
            "Medium",
            Scale::Warning,
        ),
        (
            "Review the dependency update",
            "Today, 12:00",
            "Medium",
            Scale::Warning,
        ),
        ("Record the demo", "Today", "Low", Scale::Neutral),
        ("Update the screenshots", "Friday", "Medium", Scale::Warning),
        ("Plan the next sprint", "Friday", "Low", Scale::Neutral),
    ];
    let rows = tasks
        .iter()
        .map(|(title, due, priority, scale)| {
            list_entry(ListEntry {
                icon: Some(hero("check-circle")),
                subtitle: Some(Subtitle::Text(line(due))),
                accessories: vec![Accessory::Badge {
                    label: line(priority),
                    scale: *scale,
                }],
                actions: Actions::new().primary("Complete", format!("complete {title}")),
                ..ListEntry::new(*title, line(title))
            })
        })
        .collect::<Vec<_>>();
    let section = |title: &str, first: u32| Section {
        title: line(title),
        first,
    };
    kit_column(Column {
        fill: true,
        ..Column::new(vec![list(List {
            sections: vec![
                section("Overdue", 0),
                section("Today", 1),
                section("This week", 4),
            ],
            ..List::new("tasks", line("Tasks"), rows)
        })])
    })
}

// =========================================================
// Placeholders: rows on their way
// =========================================================

pub(super) const PLACEHOLDERS: GalleryScene = GalleryScene::new(
    "collections-placeholders",
    "search ",
    "search ",
    loading_rows,
)
.loading();

/// The stand-ins of a view's first rows, shown until they arrive.
fn loading_rows() -> Tree {
    kit_column(Column {
        fill: true,
        ..Column::new(vec![placeholder_rows(EntrySize::Single, 8)])
    })
}

pub(super) const PLACEHOLDERS_DETAIL: GalleryScene = GalleryScene::new(
    "collections-placeholders-detail",
    "inbox ",
    "inbox ",
    loading_detail,
)
.loading();

/// A list beside a detail that has not arrived: without a detail the pane
/// shows its placeholder.
fn loading_detail() -> Tree {
    let messages = [
        ("Release 2.4.0 is out", "Notes", 4),
        ("Weekly summary", "Reports", 38),
        ("Build 7731 passed", "Builds", 55),
        ("Planning next week", "Calendar", 120),
        ("Review for #482", "Reviews", 190),
        ("Welcome to the beta", "Updates", 1_500),
        ("November invoice", "Billing", 2_900),
        ("Backup finished", "Backups", 4_300),
        ("Security update", "Updates", 6_000),
    ];
    let rows = messages
        .iter()
        .map(|(title, folder, minutes)| {
            list_entry(ListEntry {
                icon: Some(hero("envelope")),
                subtitle: Some(Subtitle::Text(line(folder))),
                size: EntrySize::Compact,
                text: EntryText::Small,
                accessories: vec![Accessory::Time {
                    unix_seconds: minutes_ago(*minutes),
                }],
                actions: Actions::new().primary("Open", format!("open {title}")),
                ..ListEntry::new(*title, line(title))
            })
        })
        .collect::<Vec<_>>();
    let list = List {
        size: EntrySize::Compact,
        ..List::new("inbox", line("Inbox"), rows)
    };
    list_with_detail(ListWithDetail::new(list, None))
}
