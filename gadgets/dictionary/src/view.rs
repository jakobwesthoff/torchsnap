// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher view behind `dict `.
//!
//! One screen per state of the dictionary: not installed, importing,
//! failed, an empty query, no hit, and the results. The results are a list
//! of the hits, one row for each part of an entry that matched, beside the
//! detail of the selected entry.
//!
//! The view keeps no rows. The search puts at most 1,000 hits into the
//! model, and the list builds only the rows the launcher asks for, reading
//! their entries from the database in one query for each range.

use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, IconProps, Layout, Sizing, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{
    Align, Axis, Color, Family, IconSize, Justify, Scale, Step, TextAlign, TextSize, Weight,
};
use torchsnap_gadget_sdk::ui::{Block, Dimensions, Edges, Size, Space};

use crate::Dictionary;
use crate::display::{
    BadgeScale, DetailText, Entry, PairText, Query, RowText, Side, copy_texts, detail_text,
    row_text,
};
use crate::parser::collapse_whitespace;
use crate::search::{Hit, MAX_HITS, SEARCH_LIMIT, search};
use crate::sql::{Sql, SqlValue};
use crate::status::{Installed, Progress, Status, read_status};

// =========================================================
// The model
// =========================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ViewMsg {
    /// Copy this text and close the launcher.
    Copy(String),
    OpenSettings,
    /// The import moved on, or ended: read the status again.
    StatusChanged,
}

/// What the search found for the query on screen.
struct Results {
    query: Query,
    hits: Arc<[Hit]>,
    /// The search found more hits than the view shows.
    overflow: bool,
}

/// The entry shown beside the list.
struct Shown {
    key: String,
    text: DetailText,
}

pub struct DictView {
    query: String,
    status: Status,
    results: Option<Results>,
    shown: Option<Shown>,
}

impl View for DictView {
    const NAME: &'static str = "dictionary";
    const TITLE: Option<&'static str> = Some("Dictionary");
    const PREFIX: Option<&'static str> = Some("dict ");

    type Context = Dictionary;
    type Msg = ViewMsg;

    fn open(_: &Dictionary, request: OpenRequest) -> Result<(Self, Cmd<ViewMsg>), String> {
        let mut view = DictView {
            query: String::new(),
            status: Status::default(),
            results: None,
            shown: None,
        };
        view.read_status();
        view.set_query(&request.query);
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &Dictionary, event: Event<ViewMsg>) -> Cmd<ViewMsg> {
        match event {
            Event::Query(query) => {
                self.set_query(&query);
                Cmd::none()
            }
            Event::Selected { key, .. } => {
                self.show(key.as_deref());
                Cmd::none()
            }
            Event::Msg(ViewMsg::Copy(text)) => match clipboard::write_text(&text) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            Event::Msg(ViewMsg::OpenSettings) => Cmd::open_settings(),
            Event::Msg(ViewMsg::StatusChanged) => {
                self.read_status();
                let query = self.query.clone();
                self.set_query(&query);
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<ViewMsg> {
        if let Some(progress) = &self.status.progress {
            return importing(progress);
        }
        let Some(installed) = &self.status.installed else {
            return match &self.status.failure {
                Some(reason) => import_failed(reason),
                None => not_installed(),
            };
        };
        if self.query.is_empty() {
            return hint(installed, self.status.failure.as_deref());
        }
        match &self.results {
            Some(results) if !results.hits.is_empty() => {
                results_with_detail(results, self.shown.as_ref(), installed)
            }
            _ => no_hit(&self.query, installed),
        }
    }

    fn subscriptions(&self) -> Sub<ViewMsg> {
        Sub::selection()
    }
}

impl DictView {
    fn read_status(&mut self) {
        match read_status(&sql_storage::connection()) {
            Ok(status) => self.status = status,
            Err(error) => {
                warn!("the dictionary status could not be read: {error}");
                self.status = Status::default();
            }
        }
    }

    /// Takes the text after the prefix and searches it.
    fn set_query(&mut self, typed: &str) {
        self.query = collapse_whitespace(typed);
        self.results = None;
        self.shown = None;
        if self.query.is_empty()
            || self.status.installed.is_none()
            || self.status.progress.is_some()
        {
            return;
        }
        let db = sql_storage::connection();
        let found = match search(&db, &self.query, SEARCH_LIMIT) {
            Ok(found) => found,
            Err(error) => {
                warn!("the dictionary search failed: {error}");
                return;
            }
        };
        let Some(query) = Query::new(&self.query) else {
            return;
        };
        let mut hits = found.hits;
        let overflow = hits.len() > MAX_HITS;
        hits.truncate(MAX_HITS);
        let first = hits.first().map(hit_key);
        self.results = Some(Results {
            query,
            hits: hits.into(),
            overflow,
        });
        // The host selects the first row, and its detail is on screen from
        // the first tree on.
        self.show(first.as_deref());
    }

    /// Loads the detail of the row `key`. A key that is no hit, such as the
    /// row that says there are more, keeps the detail as it is.
    fn show(&mut self, key: Option<&str>) {
        let (Some(results), Some(key)) = (&self.results, key) else {
            return;
        };
        if self.shown.as_ref().is_some_and(|shown| shown.key == key) {
            return;
        }
        let Some(hit) = results.hits.iter().find(|hit| hit_key(hit) == key) else {
            return;
        };
        let Ok(mut entries) = load_entries(&sql_storage::connection(), &[hit.entry_id]) else {
            return;
        };
        let Some(entry) = entries.pop() else {
            return;
        };
        let text = detail_text(
            &entry,
            usize::try_from(hit.part).unwrap_or(0),
            Side::of_language(hit.language),
        );
        self.shown = Some(Shown {
            key: key.to_owned(),
            text,
        });
    }
}

/// The key of the row of a hit.
fn hit_key(hit: &Hit) -> String {
    format!("{}-{}", hit.entry_id, hit.part)
}

/// The entries of `ids`, as the database holds them, parsed.
fn load_entries(db: &impl Sql, ids: &[i64]) -> Result<Vec<Entry>, crate::sql::SqlError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let params: Vec<SqlValue> = ids.iter().map(|id| SqlValue::Integer(*id)).collect();
    let rows = db.query(
        &format!("SELECT id, line, de, en FROM entry WHERE id IN ({placeholders})"),
        &params,
    )?;
    Ok(rows
        .iter()
        .filter_map(|row| match (&row[0], &row[1], &row[2], &row[3]) {
            (
                SqlValue::Integer(id),
                SqlValue::Integer(line),
                SqlValue::Text(german),
                SqlValue::Text(english),
            ) => Entry::parse(*id, *line, german, english),
            _ => None,
        })
        .collect())
}

// =========================================================
// Building blocks
// =========================================================

fn accent() -> Color {
    Color::Accent(Step::of(11))
}

fn text(content: &str, size: TextSize, weight: Weight, color: Color) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(TextProps {
        text: Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

fn centred_text(content: &str, size: TextSize, color: Color) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(TextProps {
        text: Block::sanitized(content),
        size,
        color,
        align: TextAlign::Center,
        ..TextProps::default()
    })
}

fn padding(x: f32, y: f32) -> Edges<Space> {
    Edges {
        top: Space::Points(y),
        right: Space::Points(x),
        bottom: Space::Points(y),
        left: Space::Points(x),
    }
}

fn stack(gap: f32, children: Vec<ui::Primitive<ViewMsg>>) -> DivProps<ui::Primitive<ViewMsg>> {
    DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    }
}

fn flex_row(gap: f32, children: Vec<ui::Primitive<ViewMsg>>) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(gap),
            wrap: true,
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

fn inset(x: f32, y: f32, child: ui::Primitive<ViewMsg>) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(DivProps {
        layout: Layout {
            padding: padding(x, y),
            ..Layout::default()
        },
        children: vec![child],
        ..DivProps::default()
    })
}

fn icon(name: &str, size: IconSize) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(IconProps {
        icon: Icon::HeroIcon(name.to_owned()),
        size,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    })
}

fn scale_of(scale: BadgeScale) -> Scale {
    match scale {
        BadgeScale::Neutral => Scale::Neutral,
        BadgeScale::Subject => Scale::Info,
        BadgeScale::Register => Scale::Warning,
    }
}

// =========================================================
// States without results
// =========================================================

fn open_settings() -> (ui::Key, Actions<ViewMsg>) {
    (
        "open-settings".to_owned(),
        Actions::new().primary("Open Settings", ViewMsg::OpenSettings),
    )
}

fn not_installed() -> ui::Primitive<ViewMsg> {
    ui::empty_state(ui::EmptyState {
        icon: Some(Icon::HeroIcon("language".to_owned())),
        description: Some("Install the Ding word list in Settings.".into()),
        actions: Some(open_settings()),
        ..ui::EmptyState::new("No dictionary installed")
    })
}

fn import_failed(reason: &str) -> ui::Primitive<ViewMsg> {
    ui::empty_state(ui::EmptyState {
        icon: Some(Icon::HeroIcon("exclamation-triangle".to_owned())),
        description: Some(reason.into()),
        actions: Some(open_settings()),
        ..ui::EmptyState::new("The import failed")
    })
}

/// The import of the word list, with the progress its task recorded.
fn importing(progress: &Progress) -> ui::Primitive<ViewMsg> {
    let bar = ui::progress(None, progress.fraction());
    let mut children = vec![
        icon("language", IconSize::Lg),
        text(
            "Importing the dictionary",
            TextSize::Base,
            Weight::Semibold,
            Color::Text,
        ),
        bar,
    ];
    if let Some(line) = progress.line() {
        children.push(centred_text(&line, TextSize::Sm, Color::TextSecondary));
    }
    let mut body = stack(10.0, children);
    body.layout.align = Align::Center;
    body.layout.padding = padding(40.0, 24.0);
    ui::Primitive::from(body)
}

/// A state that says what to do, with the installed data as the quiet last
/// line, which an `empty_state` has no place for.
fn quiet_state(
    icon_name: &str,
    title: &str,
    description: &str,
    status: &str,
) -> ui::Primitive<ViewMsg> {
    let mut icon_box = DivProps {
        layout: Layout {
            justify: Justify::Center,
            ..Layout::default()
        },
        children: vec![icon(icon_name, IconSize::Lg)],
        ..DivProps::default()
    };
    icon_box.sizing.size = Dimensions {
        width: Size::Points(36.0),
        height: Size::Points(36.0),
    };
    let mut body = stack(
        8.0,
        vec![
            ui::Primitive::from(icon_box),
            text(title, TextSize::Base, Weight::Semibold, Color::Text),
            centred_text(description, TextSize::Sm, Color::TextSecondary),
            inset(
                0.0,
                6.0,
                centred_text(status, TextSize::Xs, Color::TextMuted),
            ),
        ],
    );
    body.layout.align = Align::Center;
    body.layout.padding = padding(20.0, 24.0);
    ui::Primitive::from(body)
}

/// "Ding · 2026-12-03 · 414,846 entries".
fn data_status(installed: &Installed) -> String {
    format!(
        "Ding · {} · {} entries",
        installed.version_label(),
        crate::status::thousands(installed.entries)
    )
}

fn hint(installed: &Installed, failure: Option<&str>) -> ui::Primitive<ViewMsg> {
    let status = match failure {
        Some(reason) => format!(
            "{} · The last import failed: {reason}",
            data_status(installed)
        ),
        None => data_status(installed),
    };
    quiet_state(
        "language",
        "Type a German or English word",
        "Try laufen, Schloss or run.",
        &status,
    )
}

fn no_hit(query: &str, installed: &Installed) -> ui::Primitive<ViewMsg> {
    quiet_state(
        "magnifying-glass",
        &format!("No entry for \"{query}\""),
        "German and English were searched.",
        &data_status(installed),
    )
}

// =========================================================
// The results
// =========================================================

/// The row of a hit, which the list builds when the launcher asks for it.
fn result_row(entry: &Entry, hit: &Hit, query: &Query) -> ui::Primitive<ViewMsg> {
    let part = usize::try_from(hit.part).unwrap_or(0);
    let side = Side::of_language(hit.language);
    let row = row_text(entry, part, side, hit.variant, query);
    let (title, title_highlights) = line_with_marks(&row.title, row.title_match.as_ref());
    let (subtitle, subtitle_highlights) =
        line_with_marks(&row.subtitle, row.subtitle_match.as_ref());
    let accessories = accessories_of(&row);

    let copy = copy_texts(entry, part, side);
    let mut actions = if copy.translation.is_empty() {
        Actions::new().primary("Copy Pair", ViewMsg::Copy(copy.pair.clone()))
    } else {
        Actions::new()
            .primary("Copy Translation", ViewMsg::Copy(copy.translation))
            .secondary("Copy Pair", ViewMsg::Copy(copy.pair))
    };
    actions = actions.open_settings(Action::labeled("Open Settings", ViewMsg::OpenSettings));

    ui::list_entry(ui::ListEntry {
        size: ui::EntrySize::Double,
        subtitle: Some(ui::Subtitle::Text(subtitle)),
        accessories,
        actions,
        title_highlights,
        subtitle_highlights,
        ..ui::ListEntry::new(hit_key(hit), title)
    })
}

fn accessories_of(row: &RowText) -> Vec<ui::Accessory> {
    let mut accessories = Vec::new();
    if let Some(badge) = &row.badge {
        accessories.push(ui::Accessory::Badge {
            label: badge.label.as_str().into(),
            scale: scale_of(badge.scale),
        });
    }
    accessories.push(ui::Accessory::Text(row.side.marker().into()));
    accessories
}

/// `text` as the line the kit keeps of it, and the offsets of `range`
/// inside that line. The kit cuts a line at 256 graphemes, so a match past
/// the cut is not marked.
fn line_with_marks(text: &str, range: Option<&Range<usize>>) -> (ui::Line, Vec<u32>) {
    let line: ui::Line = text.into();
    let kept = line.as_str();
    let marks = match range {
        Some(range) if text.starts_with(kept) && range.end <= kept.len() => {
            ui::highlight::range(kept, range.clone())
        }
        _ => Vec::new(),
    };
    (line, marks)
}

/// The rows of `range`: the hits' entries are read in one query.
fn rows_of(
    hits: &[Hit],
    overflow: bool,
    query: &Query,
    range: Range<usize>,
) -> Vec<ui::Primitive<ViewMsg>> {
    let in_hits = range.start.min(hits.len())..range.end.min(hits.len());
    let ids: Vec<i64> = hits[in_hits.clone()]
        .iter()
        .map(|hit| hit.entry_id)
        .collect();
    let entries = match load_entries(&sql_storage::connection(), &ids) {
        Ok(entries) => entries,
        Err(error) => {
            warn!("the dictionary entries could not be read: {error}");
            Vec::new()
        }
    };
    let mut rows = Vec::new();
    for hit in &hits[in_hits] {
        match entries.iter().find(|entry| entry.id == hit.entry_id) {
            Some(entry) => rows.push(result_row(entry, hit, query)),
            // The row stands for a hit whose entry is gone, which only a
            // import that replaced the data in between causes.
            None => rows.push(ui::list_entry(ui::ListEntry::new(hit_key(hit), "…"))),
        }
    }
    if overflow && range.end > hits.len() {
        rows.push(ui::list_entry(ui::ListEntry {
            size: ui::EntrySize::Double,
            ..ui::ListEntry::new(
                "more",
                format!(
                    "{}+ entries, type more",
                    crate::status::thousands(MAX_HITS as u64)
                ),
            )
        }));
    }
    rows
}

fn results_with_detail(
    results: &Results,
    shown: Option<&Shown>,
    installed: &Installed,
) -> ui::Primitive<ViewMsg> {
    let (hits, query, overflow) = (
        Arc::clone(&results.hits),
        results.query.clone(),
        results.overflow,
    );
    let total = hits.len() + usize::from(overflow);
    let rows = ui::RowSource::new(total, move |range| rows_of(&hits, overflow, &query, range));
    let list = ui::List {
        size: ui::EntrySize::Double,
        ..ui::List::new("hits", "Entries", rows)
    };
    let detail = shown.map(|shown| detail_tree(&shown.key, &shown.text, installed));
    ui::list_with_detail(ui::ListWithDetail {
        share: ui::Share::TwoFifths,
        ..ui::ListWithDetail::new(list, detail)
    })
}

// =========================================================
// The detail
// =========================================================

/// "Ding 2026-12-03 · GPL 2 or later", the quiet line under the detail.
fn source_line(installed: &Installed) -> ui::Primitive<ViewMsg> {
    inset(
        ui::DETAIL_PADDING,
        8.0,
        text(
            &format!(
                "Ding {} · {}",
                installed.version_label(),
                installed.license_label()
            ),
            TextSize::Xs,
            Weight::Regular,
            Color::TextMuted,
        ),
    )
}

/// The marks under the translation: the badges, the comments and the
/// irregular forms of a verb.
fn marks(detail: &DetailText) -> Vec<ui::Primitive<ViewMsg>> {
    let mut marks: Vec<ui::Primitive<ViewMsg>> = detail
        .badges
        .iter()
        .map(|badge| ui::badge(badge.long.as_str(), scale_of(badge.scale)))
        .collect();
    for comment in &detail.comments {
        marks.push(text(
            comment,
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        ));
    }
    if let Some(forms) = &detail.irregular {
        marks.push(ui::Primitive::from(TextProps {
            text: Block::sanitized(forms),
            size: TextSize::Sm,
            family: Family::Mono,
            color: Color::TextSecondary,
            ..TextProps::default()
        }));
    }
    marks
}

fn header(detail: &DetailText) -> ui::Primitive<ViewMsg> {
    ui::Primitive::from(stack(
        4.0,
        vec![
            text(
                &detail.headword,
                TextSize::ThreeXl,
                Weight::Semibold,
                Color::Text,
            ),
            text(
                &detail.translation,
                TextSize::TwoXl,
                Weight::Semibold,
                accent(),
            ),
            flex_row(6.0, marks(detail)),
        ],
    ))
}

/// A box of half a pair row: both halves share the width evenly, so the
/// two languages stand in columns that line up from row to row.
fn half(children: Vec<ui::Primitive<ViewMsg>>) -> ui::Primitive<ViewMsg> {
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
    ui::Primitive::from(cell)
}

fn pair_row(pair: &PairText) -> ui::Primitive<ViewMsg> {
    let weight = if pair.matched {
        Weight::Semibold
    } else {
        Weight::Regular
    };
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: Space::Points(16.0),
            padding: padding(12.0, 8.0),
            ..Layout::default()
        },
        children: vec![
            half(vec![text(&pair.german, TextSize::Md, weight, Color::Text)]),
            half(vec![text(
                &pair.english,
                TextSize::Md,
                weight,
                Color::TextSecondary,
            )]),
        ],
        ..DivProps::default()
    })
}

fn language_heads() -> ui::Primitive<ViewMsg> {
    let head = |name: &str| text(name, TextSize::Xs, Weight::Medium, Color::TextSecondary);
    ui::Primitive::from(DivProps {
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

fn pair_group(title: &str, pairs: &[PairText]) -> Option<ui::Primitive<ViewMsg>> {
    if pairs.is_empty() {
        return None;
    }
    Some(ui::group(
        Some(title.into()),
        pairs.iter().map(pair_row).collect(),
    ))
}

fn detail_tree(key: &str, detail: &DetailText, installed: &Installed) -> ui::Primitive<ViewMsg> {
    let mut parts = vec![header(detail)];
    let groups: Vec<ui::Primitive<ViewMsg>> = [
        pair_group("Forms", &detail.forms),
        pair_group("Phrases", &detail.phrases),
        pair_group("Examples", &detail.examples),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !groups.is_empty() {
        parts.push(language_heads());
        parts.extend(groups);
    }
    if detail.more > 0 {
        parts.push(text(
            &format!("and {} more", crate::status::thousands(detail.more as u64)),
            TextSize::Sm,
            Weight::Regular,
            Color::TextMuted,
        ));
    }
    let content = ui::column(ui::Column {
        gap: 12.0,
        padding: Edges {
            top: ui::DETAIL_PADDING,
            right: ui::DETAIL_PADDING,
            bottom: 4.0,
            left: ui::DETAIL_PADDING,
        },
        ..ui::Column::new(parts)
    });
    let mut pane = ui::column(ui::Column::new(vec![
        ui::scroll_area(format!("detail-{key}"), vec![content]).scrolled_by_search_field(),
        source_line(installed),
    ]));
    if let ui::Primitive::Div(div) = &mut pane {
        div.sizing.grow = 1.0;
        div.sizing.min.height = Size::Points(0.0);
    }
    pane
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
