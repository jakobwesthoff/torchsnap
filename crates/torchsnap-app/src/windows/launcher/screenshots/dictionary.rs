// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dictionary gadget's launcher view (`gadgets/app-torchsnap-dictionary/src/ui/view.rs`),
//! drawn from the kit's components and real lines of the Ding word list,
//! version 2026-12-03.
//!
//! The scenes mirror the gadget's code: each function names the gadget
//! function it follows, and a change there changes the scene. The gadget
//! reads its rows and its detail from its database through `display.rs`;
//! the scenes hold the same texts as data.

use super::*;
use torchsnap_ui_kit::Key;
use torchsnap_ui_kit::components::badge;
use torchsnap_ui_kit::components::group;
use torchsnap_ui_kit::tokens::Family;

/// A state or layout of the view.
#[derive(Clone, Copy)]
pub(super) enum DictScene {
    NotInstalled,
    /// The import job runs: the progress card under the title.
    Importing,
    /// The download runs: a bar that slides.
    Downloading,
    ImportFailed,
    Hint,
    NoHit,
    /// The list with detail for `dict laufen`.
    Laufen,
    /// The list with detail for `dict run`.
    Run,
    /// A list that ends in the row that says there are more hits.
    MoreHits,
    /// The list with detail for `dict werwolf`, the werewolf Snappy's
    /// window in the showcase picture.
    Werwolf,
}

impl DictScene {
    /// What the user has typed when the scene is drawn.
    pub(super) fn query(self) -> &'static str {
        match self {
            DictScene::Hint => "dict ",
            DictScene::NoHit => "dict qxzvt",
            DictScene::Run => "dict run",
            DictScene::MoreHits => "dict s",
            DictScene::Werwolf => "dict werwolf",
            _ => "dict laufen",
        }
    }

    /// The word of the query, which the rows mark in their matched side.
    fn word(self) -> &'static str {
        self.query().trim_start_matches("dict ")
    }
}

/// The tree the view sends for `scene`: `DictView::view`.
pub(super) fn tree(scene: DictScene) -> Tree {
    match scene {
        DictScene::NotInstalled => not_installed(),
        DictScene::Importing => importing(),
        DictScene::Downloading => downloading(),
        DictScene::ImportFailed => import_failed(),
        DictScene::Hint => hint(),
        DictScene::NoHit => no_hit(),
        DictScene::Laufen | DictScene::Run | DictScene::MoreHits | DictScene::Werwolf => {
            results(scene)
        }
    }
}

fn entries_of(scene: DictScene) -> Vec<Entry> {
    match scene {
        DictScene::Run => run(),
        DictScene::MoreHits => many(),
        DictScene::Werwolf => werwolf(),
        _ => laufen(),
    }
}

// =========================================================
// The data: real lines of Ding's de-en.txt, version 2026-12-03
// =========================================================

#[derive(Clone, Copy, PartialEq)]
enum Side {
    German,
    English,
}

impl Side {
    fn marker(self) -> &'static str {
        match self {
            Side::German => "DE",
            Side::English => "EN",
        }
    }
}

/// One line of the file. `grammar` holds the short form a row shows and
/// the long form the detail shows.
struct Entry {
    key: &'static str,
    /// The side of the query that matched.
    side: Side,
    german: &'static str,
    german_comment: &'static str,
    english: &'static str,
    english_comment: &'static str,
    /// Irregular forms that stand in the English head, such as `{ran; run}`.
    irregular: &'static str,
    grammar: Option<(&'static str, &'static str)>,
    labels: &'static [(&'static str, Scale)],
    forms: &'static [(&'static str, &'static str)],
    phrases: &'static [(&'static str, &'static str)],
}

const SUBJECT: Scale = Scale::Info;
const REGISTER: Scale = Scale::Warning;

const NEUTER: Option<(&str, &str)> = Some(("neuter", "neuter noun"));
const FEMININE: Option<(&str, &str)> = Some(("feminine", "feminine noun"));
const MASCULINE: Option<(&str, &str)> = Some(("masculine", "masculine noun"));
const INTRANSITIVE: Option<(&str, &str)> = Some(("intr. verb", "intransitive verb"));
const TRANSITIVE: Option<(&str, &str)> = Some(("tr. verb", "transitive verb"));
const VERB: Option<(&str, &str)> = Some(("verb", "verb"));
const ADJECTIVE: Option<(&str, &str)> = Some(("adj.", "adjective"));
const PLURAL: Option<(&str, &str)> = Some(("plural", "plural"));

impl Entry {
    fn matched_head(&self) -> &'static str {
        match self.side {
            Side::German => self.german,
            Side::English => self.english,
        }
    }

    fn matched_comment(&self) -> &'static str {
        match self.side {
            Side::German => self.german_comment,
            Side::English => self.english_comment,
        }
    }

    fn other_head(&self) -> &'static str {
        match self.side {
            Side::German => self.english,
            Side::English => self.german,
        }
    }

    fn other_comment(&self) -> &'static str {
        match self.side {
            Side::German => self.english_comment,
            Side::English => self.german_comment,
        }
    }

    /// The matched side's head with its comment, as a row's title.
    fn title(&self) -> String {
        with_comment(self.matched_head(), self.matched_comment())
    }

    /// The other side's head with its comment, a row's subtitle.
    fn translation(&self) -> String {
        with_comment(self.other_head(), self.other_comment())
    }
}

fn with_comment(head: &str, comment: &str) -> String {
    if comment.is_empty() {
        head.to_owned()
    } else {
        format!("{head} {comment}")
    }
}

fn entry_of(key: &'static str, side: Side, german: &'static str, english: &'static str) -> Entry {
    Entry {
        key,
        side,
        german,
        german_comment: "",
        english,
        english_comment: "",
        irregular: "",
        grammar: None,
        labels: &[],
        forms: &[],
        phrases: &[],
    }
}

/// The four hits of `werwolf`, in the order the gadget's search returns
/// them on the 2026-12-03 file. The second hit matches inside
/// `Werwolf-Syndrom`; the last is the plural part of the first line.
fn werwolf() -> Vec<Entry> {
    vec![
        Entry {
            grammar: MASCULINE,
            forms: &[("Werwölfe", "werewolves; werwolves")],
            ..entry_of("werwolf", Side::German, "Werwolf", "werewolf; werwolf")
        },
        Entry {
            german_comment: "(Hypertrichosis)",
            grammar: NEUTER,
            labels: &[("ugs.", REGISTER), ("med.", SUBJECT)],
            ..entry_of(
                "werwolf-syndrom",
                Side::German,
                "übermäßige Körperbehaarung; Überbehaarung; Ambras-Syndrom; Werwolf-Syndrom; Hypertrichose",
                "hypertrichosis; hypertrichiasis; Ambras syndrome; werewolf syndrome; pilosis",
            )
        },
        Entry {
            grammar: MASCULINE,
            labels: &[("lit.", SUBJECT)],
            ..entry_of("werwolfmensch", Side::German, "Werwolfmensch", "wolfman")
        },
        Entry {
            grammar: PLURAL,
            ..entry_of(
                "werwolf-plural",
                Side::German,
                "Werwölfe",
                "werewolves; werwolves",
            )
        },
    ]
}

fn laufen() -> Vec<Entry> {
    vec![
        Entry {
            irregular: "{ran; run}",
            grammar: INTRANSITIVE,
            forms: &[
                ("laufend", "running"),
                ("gelaufen", "run"),
                ("er/sie läuft", "he/she runs"),
                ("ich/er/sie lief", "I/he/she ran"),
                ("wir liefen", "we ran"),
                ("er/sie ist/war gelaufen", "he/she has/had run"),
            ],
            phrases: &[
                (
                    "zu laufen anfangen; zu rennen beginnen",
                    "to break into a run",
                ),
                ("zum Bus laufen; zum Bus rennen", "to run for the bus"),
                ("um sein Leben laufen", "to run for one’s life"),
                ("Er lief wie der Blitz.", "He ran like lightning."),
            ],
            ..entry_of("laufen-vi", Side::German, "laufen", "to run")
        },
        Entry {
            german_comment: "(Software)",
            english_comment: "(of software)",
            grammar: INTRANSITIVE,
            labels: &[("comp.", SUBJECT)],
            phrases: &[
                (
                    "Diese Software läuft nicht unter Windows.",
                    "This software doesn’t run on Windows.",
                ),
                (
                    "Die App läuft auf allen Android-Geräten.",
                    "The app runs on all Android devices.",
                ),
                (
                    "Im Netzwerk laufen zu viele Programme gleichzeitig.",
                    "There are too many programs running simultaneously in the network.",
                ),
            ],
            ..entry_of("laufen-software", Side::German, "laufen", "to run")
        },
        Entry {
            grammar: TRANSITIVE,
            labels: &[("comp.", SUBJECT)],
            phrases: &[
                (
                    "ein Programm unter Windows laufen haben",
                    "to run a program in Windows",
                ),
                (
                    "Sie können das Programm über Nacht laufen lassen.",
                    "You can run the program overnight.",
                ),
                ("Auf meinem PC läuft Linux.", "My PC runs Linux."),
            ],
            ..entry_of(
                "laufen-lassen",
                Side::German,
                "ein Programm laufen lassen; laufen haben",
                "to run a program",
            )
        },
        Entry {
            german_comment: "(mit etw.) (Gerät)",
            english_comment: "(on sth.) (of a device)",
            grammar: VERB,
            forms: &[
                ("laufend; betrieben werdend", "running"),
                ("gelaufen; betrieben worden", "run"),
            ],
            phrases: &[
                (
                    "Der Generator läuft mit Diesel.",
                    "The generator runs on diesel.",
                ),
                (
                    "Das Radio kann mit Batterien oder Netzstrom betrieben werden.",
                    "The radio runs on batteries or mains electricity.",
                ),
            ],
            ..entry_of(
                "laufen-betrieben",
                Side::German,
                "laufen; betrieben werden",
                "to run",
            )
        },
        Entry {
            grammar: ADJECTIVE,
            phrases: &[
                (
                    "im laufenden Jahr",
                    "in the ongoing year; in the current year",
                ),
                (
                    "die laufenden Aktivitäten des Vereins",
                    "the ongoing activities of the club",
                ),
                (
                    "die laufenden Ermittlungen gefährden",
                    "to jeopardize the ongoing investigation",
                ),
            ],
            ..entry_of(
                "laufend-adj",
                Side::German,
                "laufend; im Gang befindlich",
                "ongoing",
            )
        },
        Entry {
            grammar: Some(("adv.", "adverb")),
            labels: &[("geh.", REGISTER)],
            phrases: &[("laufend aktualisiert werden", "to be continually updated")],
            ..entry_of(
                "laufend-adv",
                Side::German,
                "laufend; fortlaufend; ständig; stetig",
                "continuously; continually",
            )
        },
        Entry {
            german_comment: "/lfd./",
            grammar: None,
            labels: &[("econ.", SUBJECT)],
            phrases: &[
                ("die laufenden Erträge", "the current returns"),
                ("laufende Kosten", "current costs"),
            ],
            ..entry_of("laufend-econ", Side::German, "laufend", "current")
        },
        Entry {
            grammar: ADJECTIVE,
            labels: &[("comp.", SUBJECT)],
            ..entry_of(
                "lauffaehig",
                Side::German,
                "lauffähig; anwendbar",
                "runnable",
            )
        },
    ]
}

/// The hits of `run` in both languages, best first: the English headwords,
/// then the German words that start with the letters.
fn run() -> Vec<Entry> {
    vec![
        Entry {
            irregular: "{ran; run}",
            grammar: INTRANSITIVE,
            forms: laufen_forms(),
            phrases: laufen_phrases(),
            ..entry_of("run-laufen", Side::English, "laufen", "to run")
        },
        Entry {
            irregular: "{ran; run}",
            grammar: INTRANSITIVE,
            forms: &[
                ("rennend; schnell laufend", "running"),
                ("gerannt; schnell gelaufen", "run"),
                ("er/sie rennt", "he/she runs"),
                ("ich/er/sie rannte", "I/he/she ran"),
            ],
            ..entry_of(
                "run-rennen",
                Side::English,
                "rennen; schnell laufen",
                "to run",
            )
        },
        Entry {
            german_comment: "(Geschäft)",
            grammar: TRANSITIVE,
            phrases: &[
                ("eine Drogerie betreiben", "to run a drugstore"),
                ("einen kleinen Laden betreiben", "to run a corner shop"),
            ],
            ..entry_of("run-betreiben", Side::English, "betreiben", "to run")
        },
        Entry {
            grammar: MASCULINE,
            forms: &[
                ("Läufe", "runs"),
                ("Hauptlauf", "main run"),
                ("Vorlauf [sport]", "forerun"),
            ],
            phrases: &[
                ("einen 5-km-Lauf machen", "to go for a 5-km run"),
                (
                    "Sie ist auf ihre Kosten gekommen.",
                    "She’s had a (good) run for her money.",
                ),
            ],
            ..entry_of("run-lauf", Side::English, "Lauf", "run")
        },
        Entry {
            grammar: Some(("feminine", "feminine noun")),
            ..entry_of(
                "run-folge",
                Side::English,
                "Folge; Reihe; Serie; Sequenz",
                "run",
            )
        },
        Entry {
            grammar: TRANSITIVE,
            labels: &[("techn.", SUBJECT), ("ugs.", REGISTER)],
            phrases: &[(
                "die Produktion mit 50 % fahren",
                "to run production at 50 %",
            )],
            ..entry_of("run-fahren", Side::English, "fahren", "to run")
        },
        Entry {
            grammar: FEMININE,
            labels: &[("sport", SUBJECT)],
            forms: &[("Runden", "laps")],
            ..entry_of("runde-lap", Side::German, "Runde", "lap")
        },
        Entry {
            grammar: FEMININE,
            labels: &[("sport", SUBJECT)],
            ..entry_of("runde-round", Side::German, "Runde; Durchgang", "round")
        },
        Entry {
            grammar: FEMININE,
            forms: &[("Runen", "runes")],
            ..entry_of("rune", Side::German, "Rune", "rune")
        },
        Entry {
            grammar: FEMININE,
            forms: &[("Runzeln", "wrinkles")],
            ..entry_of("runzel", Side::German, "Runzel", "wrinkle; line")
        },
    ]
}

fn laufen_forms() -> &'static [(&'static str, &'static str)] {
    &[
        ("laufend", "running"),
        ("gelaufen", "run"),
        ("er/sie läuft", "he/she runs"),
        ("ich/er/sie lief", "I/he/she ran"),
    ]
}

fn laufen_phrases() -> &'static [(&'static str, &'static str)] {
    &[
        ("zum Bus laufen; zum Bus rennen", "to run for the bus"),
        ("Er lief wie der Blitz.", "He ran like lightning."),
    ]
}

// =========================================================
// Pieces shared by the layouts
// =========================================================

/// The UTF-16 offsets of the first place `word` stands in `title`,
/// ignoring case, for the row's highlights. An umlaut in the title
/// matches its plain vowel, as the gadget's fold lets `werwolf` find
/// `Werwölfe`.
fn highlights(title: &str, word: &str) -> Vec<u32> {
    let wanted: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let chars: Vec<char> = title.chars().collect();
    if wanted.is_empty() || wanted.len() > chars.len() {
        return Vec::new();
    }
    let lowered = |c: &char| match c.to_lowercase().next() {
        Some('ä') => Some('a'),
        Some('ö') => Some('o'),
        Some('ü') => Some('u'),
        other => other,
    };
    let Some(start) = (0..=chars.len() - wanted.len()).find(|&at| {
        chars[at..at + wanted.len()]
            .iter()
            .zip(&wanted)
            .all(|(c, w)| lowered(c) == Some(*w))
    }) else {
        return Vec::new();
    };
    let mut offset: u32 = chars[..start].iter().map(|c| c.len_utf16() as u32).sum();
    let mut marked = Vec::new();
    for c in &chars[start..start + wanted.len()] {
        for _ in 0..c.len_utf16() {
            marked.push(offset);
            offset += 1;
        }
    }
    marked
}

/// What a result row does, as `result_row` in the gadget sets it: Enter
/// copies the other side, Cmd+Enter the pair, and Open Settings is in every
/// row.
fn copy_actions(entry: &Entry) -> Actions<String> {
    Actions::new()
        .primary("Copy Translation", format!("copy {}", entry.translation()))
        .secondary(
            "Copy Pair",
            format!("copy {} = {}", entry.title(), entry.translation()),
        )
        .open_settings(KitAction::labeled(
            "Open Settings",
            "open settings".to_owned(),
        ))
}

fn badges_of(entry: &Entry, long: bool) -> Vec<Tree> {
    let mut badges = Vec::new();
    if let Some((short, full)) = entry.grammar {
        badges.push(badge(line(if long { full } else { short }), Scale::Neutral));
    }
    for (label, scale) in entry.labels {
        badges.push(badge(line(label), *scale));
    }
    badges
}

fn accessories_of(entry: &Entry) -> Vec<Accessory> {
    let mut accessories = Vec::new();
    if let Some((short, _)) = entry.grammar {
        accessories.push(Accessory::Badge {
            label: line(short),
            scale: Scale::Neutral,
        });
    }
    for (label, scale) in entry.labels {
        accessories.push(Accessory::Badge {
            label: line(label),
            scale: *scale,
        });
    }
    accessories
}

fn flex_row(gap: f32, align: Align, wrap: bool, children: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align,
            gap: Space::Points(gap),
            wrap,
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

fn padded(x: f32, y: f32) -> Edges<Space> {
    Edges {
        top: Space::Points(y),
        right: Space::Points(x),
        bottom: Space::Points(y),
        left: Space::Points(x),
    }
}

/// A box of half a pair row: both halves share the width evenly, so the
/// two languages stand in columns that line up from row to row.
fn half(children: Vec<Tree>) -> Tree {
    let mut cell = stack(4.0, children);
    cell.sizing = Sizing {
        grow: 1.0,
        basis: Size::Points(0.0),
        min: Dimensions {
            width: Size::Points(0.0),
            height: Size::Auto,
        },
        ..Sizing::default()
    };
    Tree::from(cell)
}

fn pair_row(german: Vec<Tree>, english: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: Space::Points(16.0),
            padding: padded(12.0, 8.0),
            ..Layout::default()
        },
        children: vec![half(german), half(english)],
        ..DivProps::default()
    })
}

fn pair_texts(german: &str, english: &str) -> Tree {
    pair_row(
        vec![text(german, TextSize::Md, Weight::Regular, Color::Text)],
        vec![text(
            english,
            TextSize::Md,
            Weight::Regular,
            Color::TextSecondary,
        )],
    )
}

fn language_heads() -> Tree {
    let head = |name: &str| text(name, TextSize::Xs, Weight::Medium, Color::TextSecondary);
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            gap: Space::Points(16.0),
            padding: Edges {
                left: Space::Points(13.0),
                right: Space::Points(13.0),
                ..Edges::default()
            },
            ..Layout::default()
        },
        children: vec![half(vec![head("German")]), half(vec![head("English")])],
        ..DivProps::default()
    })
}

/// Where the data comes from and under which licence, the last and
/// quietest line of the detail.
fn source_line() -> Tree {
    inset(
        DETAIL_PADDING,
        8.0,
        text(
            "Ding 2026-12-03 · GPL 2 or later",
            TextSize::Xs,
            Weight::Regular,
            Color::TextMuted,
        ),
    )
}

// =========================================================
// States without results
// =========================================================

fn open_settings() -> (Key, Actions<String>) {
    (
        "open-settings".into(),
        Actions::new().primary("Open Settings", "open settings".to_owned()),
    )
}

/// `not_installed` of the gadget's view.
fn not_installed() -> Tree {
    empty_state(EmptyState {
        icon: Some(hero("language")),
        description: Some(line("Install the Ding word list in Settings.")),
        actions: Some(open_settings()),
        ..EmptyState::new(line("No dictionary installed"))
    })
}

/// The card `jobs::progress_card` of the SDK builds for a running job: the
/// kit's progress bar filled to `done` of `total`, and the line of the
/// job's detail.
fn progress_card(done: u64, total: u64, detail: &str) -> Tree {
    kit_column(Column {
        gap: 8.0,
        ..Column::new(vec![
            torchsnap_ui_kit::components::progress(None, Some(done as f32 / total as f32)),
            torchsnap_ui_kit::components::status_line(line(detail)),
        ])
    })
}

/// `importing` of the gadget's view: the title over the card of the job.
fn importing() -> Tree {
    let mut body = stack(
        10.0,
        vec![
            Tree::from(IconProps {
                icon: hero("language"),
                size: IconSize::Lg,
                color: Color::Text,
                color_in: Default::default(),
                label: None,
            }),
            text(
                "Importing the dictionary",
                TextSize::Base,
                Weight::Semibold,
                Color::Text,
            ),
            progress_card(120_000, 205_088, "120,000 of 205,088 headwords"),
        ],
    );
    body.layout.align = Align::Center;
    body.layout.padding = padded(40.0, 24.0);
    Tree::from(body)
}

/// `downloading` of the gadget's view: one request that reports no bytes,
/// so the bar slides.
fn downloading() -> Tree {
    let mut body = stack(
        10.0,
        vec![
            Tree::from(IconProps {
                icon: hero("language"),
                size: IconSize::Lg,
                color: Color::Text,
                color_in: Default::default(),
                label: None,
            }),
            text(
                "Downloading the word list",
                TextSize::Base,
                Weight::Semibold,
                Color::Text,
            ),
            torchsnap_ui_kit::components::progress(None, None),
        ],
    );
    body.layout.align = Align::Center;
    body.layout.padding = padded(40.0, 24.0);
    Tree::from(body)
}

/// `import_failed` of the gadget's view: the reason the status recorded.
fn import_failed() -> Tree {
    empty_state(EmptyState {
        icon: Some(hero("exclamation-triangle")),
        description: Some(line(
            "The word list is incomplete: the header promises 205088 entries and the file holds 120311",
        )),
        actions: Some(open_settings()),
        ..EmptyState::new(line("The import failed"))
    })
}

/// Where the installed data comes from, as the quiet last line of a state:
/// `data_status` of the gadget's view.
const DATA_STATUS: &str = "Ding · 2026-12-03 · 414,846 entries";

/// `quiet_state` of the gadget's view: a state that says what to do, with
/// the installed data as a quiet last line.
fn quiet_state(icon: &str, title: &str, description: &str, status: &str) -> Tree {
    let glyph = Tree::from(IconProps {
        icon: hero(icon),
        size: IconSize::Lg,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let mut icon_box = DivProps {
        layout: Layout {
            justify: Justify::Center,
            ..Layout::default()
        },
        children: vec![glyph],
        ..DivProps::default()
    };
    icon_box.sizing.size = Dimensions {
        width: Size::Points(36.0),
        height: Size::Points(36.0),
    };
    let centred = |content: &str, size, color| {
        Tree::from(TextProps {
            text: Block::sanitized(content),
            size,
            color,
            align: torchsnap_ui_kit::tokens::TextAlign::Center,
            ..TextProps::default()
        })
    };
    let mut body = stack(
        8.0,
        vec![
            Tree::from(icon_box),
            text(title, TextSize::Base, Weight::Semibold, Color::Text),
            centred(description, TextSize::Sm, Color::TextSecondary),
            inset(0.0, 6.0, centred(status, TextSize::Xs, Color::TextMuted)),
        ],
    );
    body.layout.align = Align::Center;
    body.layout.padding = padded(20.0, 24.0);
    Tree::from(body)
}

/// `hint` of the gadget's view.
fn hint() -> Tree {
    quiet_state(
        "language",
        "Type a German or English word",
        "Try laufen, Schloss or run.",
        DATA_STATUS,
    )
}

/// `no_hit` of the gadget's view.
fn no_hit() -> Tree {
    quiet_state(
        "magnifying-glass",
        "No entry for \"qxzvt\"",
        "German and English were searched.",
        DATA_STATUS,
    )
}

// =========================================================
// The results
// =========================================================

/// `result_row` of the gadget's view: the matched term as the title, its
/// translation as the subtitle, the grammar badge and the matched side at
/// the end.
fn result_row(entry: &Entry, word: &str) -> Tree {
    let title = entry.title();
    let mut accessories = accessories_of(entry);
    accessories.truncate(1);
    accessories.push(Accessory::Text(line(entry.side.marker())));
    list_entry(ListEntry {
        subtitle: Some(Subtitle::Text(line(&entry.translation()))),
        accessories,
        title_highlights: highlights(&title, word),
        actions: copy_actions(entry),
        ..ListEntry::new(entry.key, line(&title))
    })
}

/// `results_with_detail` of the gadget's view: the list of the hits beside
/// the detail of the first, which the launcher selects when the view opens.
/// A scene that has more hits than the view shows ends the list in the row
/// the gadget adds then. The root asks for the launcher's whole view area,
/// as the gadget's does.
fn results(scene: DictScene) -> Tree {
    let entries = entries_of(scene);
    let word = scene.word();
    let mut rows: Vec<Tree> = entries
        .iter()
        .map(|entry| result_row(entry, word))
        .collect();
    if matches!(scene, DictScene::MoreHits) {
        rows.push(list_entry(ListEntry::new(
            "more",
            line("1,000+ entries, type more"),
        )));
    }
    let detail = detail_tree(&entries[0]);
    let mut view = list_with_detail(ListWithDetail {
        share: Share::TwoFifths,
        ..ListWithDetail::new(List::new("hits", line("Entries"), rows), Some(detail))
    });
    if let Tree::Div(root) = &mut view {
        root.sizing.min.height = Size::Fraction(1.0);
    }
    view
}

/// `marks` of the gadget's view: the badges in their long form, the
/// comments and the irregular forms.
fn marks_of(entry: &Entry) -> Vec<Tree> {
    let mut marks = badges_of(entry, true);
    for comment in [entry.matched_comment(), entry.other_comment()] {
        if !comment.is_empty() {
            marks.push(text(
                comment,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ));
        }
    }
    if !entry.irregular.is_empty() {
        marks.push(Tree::from(TextProps {
            text: Block::sanitized(entry.irregular),
            size: TextSize::Sm,
            family: Family::Mono,
            color: Color::TextSecondary,
            ..TextProps::default()
        }));
    }
    marks
}

/// `header` of the gadget's view: the headword, its translation one step
/// smaller in the accent colour, and the marks.
fn header_of(entry: &Entry) -> Tree {
    let accent = Color::Accent(Step::of(11));
    Tree::from(stack(
        4.0,
        vec![
            text(
                entry.matched_head(),
                TextSize::ThreeXl,
                Weight::Semibold,
                Color::Text,
            ),
            text(
                entry.other_head(),
                TextSize::TwoXl,
                Weight::Semibold,
                accent,
            ),
            flex_row(6.0, Align::Center, true, marks_of(entry)),
        ],
    ))
}

/// A part that ends in a sentence mark is an example, as `detail_text` of
/// the gadget's display module tells.
fn is_example(german: &str) -> bool {
    german.ends_with(['.', '!', '?'])
}

/// `detail_tree` of the gadget's view: the header, the pairs in groups
/// under their language heads, and the source line under the scrolling
/// detail.
fn detail_tree(entry: &Entry) -> Tree {
    let mut parts = vec![header_of(entry)];
    let grouped = |title: &str, pairs: Vec<&(&str, &str)>| {
        group(
            Some(line(title)),
            pairs.iter().map(|(g, e)| pair_texts(g, e)).collect(),
        )
    };
    let (examples, phrases): (Vec<_>, Vec<_>) = entry
        .phrases
        .iter()
        .partition(|(german, _)| is_example(german));
    let forms: Vec<_> = entry.forms.iter().collect();
    if !forms.is_empty() || !phrases.is_empty() || !examples.is_empty() {
        parts.push(language_heads());
    }
    for (title, pairs) in [
        ("Forms", forms),
        ("Phrases", phrases),
        ("Examples", examples),
    ] {
        if !pairs.is_empty() {
            parts.push(grouped(title, pairs));
        }
    }
    let content = kit_column(Column {
        gap: 12.0,
        padding: Edges {
            top: DETAIL_PADDING,
            right: DETAIL_PADDING,
            bottom: 4.0,
            left: DETAIL_PADDING,
        },
        ..Column::new(parts)
    });
    kit_column(Column {
        fill: true,
        ..Column::new(vec![
            scroll_area(format!("detail-{}", entry.key), vec![content]).scrolled_by_search_field(),
            source_line(),
        ])
    })
}

/// The hits of `s`, few enough that the row after them, which says there
/// are more, is on screen.
fn many() -> Vec<Entry> {
    let word = |key, german, english, grammar| Entry {
        grammar,
        ..entry_of(key, Side::German, german, english)
    };
    vec![
        word("s-sache", "Sache", "thing", FEMININE),
        word("s-sagen", "sagen", "to say", TRANSITIVE),
        word("s-salz", "Salz", "salt", NEUTER),
        word("s-sand", "Sand", "sand", MASCULINE),
        word("s-sauber", "sauber", "clean", ADJECTIVE),
        word("s-schaf", "Schaf", "sheep", NEUTER),
    ]
}

#[cfg(test)]
#[path = "dictionary_tests.rs"]
mod tests;
