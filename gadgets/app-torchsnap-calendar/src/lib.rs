// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calendar Gadget (WASM)
//
// Typing "cal " opens a month calendar. A band at the top writes
// today out with its ISO week and its day of the year; under it
// the month's weeks, Monday first, in square cells with the ISO
// week numbers in front. Today is a ring, its week a band and its
// weekday's name in the header accented and underlined.
//
// The text after the prefix picks the month: "3" is March of
// this year, "2027-02" a month of any year, "+1" and "-12" count
// months from today's. Anything else shows today's month. The
// view has no keys, no buttons and no actions.
//
// Today is the host's local date (`time::local_now`), read when
// the view opens; the component's own clock knows no time zone.
// The `language` setting picks German or English names.
// =========================================================

use jiff::civil::{Date, Weekday, date};
use jiff::tz::Offset;
use jiff::{Span, Timestamp};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{DivProps, Layout, Sizing, TextProps};
use torchsnap_gadget_sdk::ui::tokens::{
    Align, Axis, BorderSides, Color, Justify, Radius, Scale, Step, Style, TextSize, Weight,
};
use torchsnap_gadget_sdk::ui::{Dimensions, Edges, Size, Space};

struct Calendar;

define_gadget!(Calendar, views: [MonthView]);

impl Gadget for Calendar {
    // The calendar runs no action.
    type Msg = Never;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Never>), String> {
        Ok((Calendar, Cmd::none()))
    }
}

// =========================================================
// The month a query names
// =========================================================

/// The first and the last month the calendar shows. The grid of December
/// 9999 would end in the year 10000, which `Date` does not reach.
const FIRST_MONTH: Date = date(1, 1, 1);
const LAST_MONTH: Date = date(9999, 11, 1);

/// The first day of the month `query` names. A month before
/// [`FIRST_MONTH`] or after [`LAST_MONTH`] counts as not named.
fn month_of(query: &str, today: Date) -> Date {
    let query = query.trim();
    let this_month = today.first_of_month();
    let months = |count: &str| Span::new().try_months(count.parse::<u32>().ok()?).ok();
    let named = if let Some(count) = query.strip_prefix('+') {
        months(count).and_then(|count| this_month.checked_add(count).ok())
    } else if let Some(count) = query.strip_prefix('-') {
        months(count).and_then(|count| this_month.checked_sub(count).ok())
    } else if let Some((year, month)) = query.split_once('-') {
        year.parse()
            .ok()
            .zip(month.parse().ok())
            .and_then(|(year, month)| Date::new(year, month, 1).ok())
    } else {
        let month = query.parse().ok();
        month.and_then(|month| Date::new(today.year(), month, 1).ok())
    };
    named
        .filter(|first| (FIRST_MONTH..=LAST_MONTH).contains(first))
        .unwrap_or(this_month)
}

/// The weeks that hold a day of the month starting at `first`, Monday
/// first, filled up with the days of the neighbouring months. A month
/// takes four to six of them.
fn weeks_of(first: Date) -> Vec<[Date; 7]> {
    let lead = column_of(first);
    let weeks = (lead + usize::from(first.days_in_month().unsigned_abs())).div_ceil(7);
    let monday = (0..lead).try_fold(first, |day, _| day.yesterday().ok());
    let mut days = std::iter::successors(monday, |day| day.tomorrow().ok());
    let mut next_day = || {
        days.next()
            .expect("the weeks up to LAST_MONTH end before the year 10000")
    };
    (0..weeks)
        .map(|_| std::array::from_fn(|_| next_day()))
        .collect()
}

/// The place of `date` in a week that starts on Monday.
fn column_of(date: Date) -> usize {
    usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())
}

// =========================================================
// Texts
// =========================================================

struct Texts {
    months: [&'static str; 12],
    weekdays: [&'static str; 7],
    weekdays_short: [&'static str; 7],
    /// The short word for an ISO week, as in "KW 50".
    week: &'static str,
    /// The word in front of the day of the year, as in "Tag 343".
    day: &'static str,
    /// What follows the day in a written date: "9. Dezember", "9 December".
    day_suffix: &'static str,
}

const GERMAN: Texts = Texts {
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    weekdays: [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ],
    weekdays_short: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    week: "KW",
    day: "Tag",
    day_suffix: ".",
};

const ENGLISH: Texts = Texts {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    weekdays: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    weekdays_short: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    week: "CW",
    day: "Day",
    day_suffix: "",
};

impl Texts {
    fn month(&self, date: Date) -> &'static str {
        self.months[usize::from(date.month().unsigned_abs()) - 1]
    }

    /// "Mittwoch, 9. Dezember 2026" or "Wednesday, 9 December 2026".
    fn written(&self, date: Date) -> String {
        format!(
            "{}, {}{} {} {}",
            self.weekdays[column_of(date)],
            date.day(),
            self.day_suffix,
            self.month(date),
            date.year()
        )
    }
}

// =========================================================
// The view
// =========================================================

/// One session: the day that counts as today, the first day of the
/// month the grid shows, and the texts.
struct MonthView {
    today: Date,
    month: Date,
    texts: &'static Texts,
}

impl View for MonthView {
    const NAME: &'static str = "month";
    const TITLE: Option<&'static str> = Some("Calendar");
    const PREFIX: Option<&'static str> = Some("cal ");

    type Context = Calendar;
    type Msg = Never;

    fn open(_: &Calendar, request: OpenRequest) -> Result<(Self, Cmd<Never>), String> {
        let now = time::local_now();
        // `expect` on one of jiff's results, and its `+` and `-`, would link
        // the text of every jiff error, a third of this gadget's WASM file.
        let (Ok(instant), Ok(offset)) = (
            Timestamp::from_second(now.unix_seconds),
            Offset::from_seconds(now.utc_offset_seconds),
        ) else {
            panic!("the host's clock lies within jiff's years and offsets");
        };
        let today = offset.to_datetime(instant).date();
        let texts = match settings::get_or("language", String::new()).as_str() {
            "de" => &GERMAN,
            _ => &ENGLISH,
        };
        let view = MonthView {
            today,
            month: month_of(&request.query, today),
            texts,
        };
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &Calendar, event: Event<Never>) -> Cmd<Never> {
        if let Event::Query(query) = event {
            self.month = month_of(&query, self.today);
        }
        Cmd::none()
    }

    fn view(&self) -> Node {
        let mut month = flex(Axis::Vertical, 0.0, vec![self.grid()]);
        month.layout.padding = padding(16.0, 10.0);
        Node::from(column(vec![self.banner(), Node::from(month)]))
    }
}

// =========================================================
// Small shapes the view is built from
// =========================================================

type Node = ui::Primitive<Never>;

fn text(content: &str, size: TextSize, weight: Weight, color: Color) -> Node {
    Node::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        weight,
        color,
        max_lines: Some(1),
        ..TextProps::default()
    })
}

/// A flex `div` along `axis`, its children centred across it.
fn flex(axis: Axis, gap: f32, children: Vec<Node>) -> DivProps<Node> {
    DivProps {
        layout: Layout {
            axis,
            align: Align::Center,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    }
}

/// `children` one above the other, each as wide as the column.
fn column(children: Vec<Node>) -> DivProps<Node> {
    let mut column = flex(Axis::Vertical, 0.0, children);
    column.layout.align = Align::Stretch;
    column
}

/// A box of `width` by `height` points that keeps its size, with
/// `children` in its middle.
fn centred(width: f32, height: f32, children: Vec<Node>) -> DivProps<Node> {
    let mut props = flex(Axis::Vertical, 0.0, children);
    props.layout.justify = Justify::Center;
    props.sizing = Sizing {
        size: Dimensions {
            width: Size::Points(width),
            height: Size::Points(height),
        },
        shrink: 0.0,
        ..Sizing::default()
    };
    props
}

fn padding(x: f32, y: f32) -> Edges<Space> {
    Edges::symmetric(x, y).map(Space::Points)
}

// =========================================================
// The banner and the grid
// =========================================================

/// The side of a day's square cell.
const CELL: f32 = 36.0;
/// The width of the week number column.
const WEEK_WIDTH: f32 = 40.0;
/// The height of the weekday names above the weeks.
const HEADER_HEIGHT: f32 = 24.0;
/// The height of the shown month's name above the grid.
const TITLE_HEIGHT: f32 = 28.0;
/// Sunday's place in a week that starts on Monday.
const SUNDAY: usize = 6;
/// The bar under today's weekday name.
const UNDERLINE_WIDTH: f32 = 14.0;
const UNDERLINE_HEIGHT: f32 = 2.0;

/// A name above the grid's columns in a cell of `width`, with the slot of
/// the bar under it. The bar shows when `underlined`. Every label keeps
/// the slot, so the names of a row stand at one height whichever of them
/// carries the bar.
fn header_label(width: f32, name: &str, weight: Weight, color: Color, underlined: bool) -> Node {
    let mut bar = centred(UNDERLINE_WIDTH, UNDERLINE_HEIGHT, Vec::new());
    if underlined {
        bar.look.base = Style {
            fill: Some(Color::Accent(Step::of(11))),
            radius: Some(Radius::Full),
            ..Style::default()
        };
    }
    let name = text(name, TextSize::Xs, weight, color);
    let mut cell = centred(width, HEADER_HEIGHT, vec![name, Node::from(bar)]);
    cell.layout.gap = Space::Points(3.0);
    Node::from(cell)
}

impl MonthView {
    /// Today written out with its week and its day of the year. It stays
    /// while another month shows.
    fn banner(&self) -> Node {
        let texts = self.texts;
        let today = self.today;
        let mut band = flex(
            Axis::Horizontal,
            8.0,
            vec![
                text(
                    &texts.written(today),
                    TextSize::Lg,
                    Weight::Semibold,
                    Color::Text,
                ),
                ui::spacer(),
                ui::badge(
                    format!("{} {}", texts.week, today.iso_week_date().week()),
                    Scale::Accent,
                ),
                ui::badge(
                    format!("{} {}", texts.day, today.day_of_year()),
                    Scale::Neutral,
                ),
            ],
        );
        band.layout.padding = padding(16.0, 0.0);
        band.sizing.size.height = Size::Points(48.0);
        band.sizing.shrink = 0.0;
        band.look.base = Style {
            fill: Some(Color::SurfaceSubtle),
            border: Some(Color::Divider),
            border_sides: Some(BorderSides {
                bottom: true,
                ..BorderSides::NONE
            }),
            ..Style::default()
        };
        Node::from(band)
    }

    /// The shown month's name and year, the weekday names and the weeks,
    /// as wide as the week numbers and seven cells.
    fn grid(&self) -> Node {
        let mut title = flex(
            Axis::Horizontal,
            6.0,
            vec![
                text(
                    self.texts.month(self.month),
                    TextSize::Base,
                    Weight::Semibold,
                    Color::Text,
                ),
                text(
                    &self.month.year().to_string(),
                    TextSize::Base,
                    Weight::Regular,
                    Color::TextMuted,
                ),
            ],
        );
        title.layout.padding.left = Space::Points(8.0);
        title.sizing.size.height = Size::Points(TITLE_HEIGHT);

        // Today's weekday is marked in the header wherever the band of its
        // week shows, a paged month's grid included.
        let weeks = weeks_of(self.month);
        let todays_column = weeks
            .iter()
            .any(|week| week.contains(&self.today))
            .then(|| column_of(self.today));
        let mut header = vec![header_label(
            WEEK_WIDTH,
            self.texts.week,
            Weight::Regular,
            Color::TextMuted,
            false,
        )];
        for (weekday, name) in self.texts.weekdays_short.into_iter().enumerate() {
            let today = todays_column == Some(weekday);
            let color = if today {
                Color::Accent(Step::of(11))
            } else if weekday == SUNDAY {
                Color::Danger(Step::of(11))
            } else {
                Color::Text
            };
            header.push(header_label(CELL, name, Weight::Semibold, color, today));
        }

        let mut rows = vec![
            Node::from(title),
            Node::from(flex(Axis::Horizontal, 0.0, header)),
        ];
        rows.extend(weeks.into_iter().map(|week| self.week(week)));
        let mut grid = column(rows);
        grid.sizing.size.width = Size::Points(WEEK_WIDTH + 7.0 * CELL);
        grid.sizing.shrink = 0.0;
        Node::from(grid)
    }

    /// A week: its number and its days. The week that holds today is a
    /// band in the selection fill with its number in the accent.
    fn week(&self, week: [Date; 7]) -> Node {
        let current = week.contains(&self.today);
        let (weight, color) = if current {
            (Weight::Semibold, Color::Accent(Step::of(11)))
        } else {
            (Weight::Regular, Color::TextMuted)
        };
        let number = week[0].iso_week_date().week().to_string();
        let mut cells = vec![Node::from(centred(
            WEEK_WIDTH,
            CELL,
            vec![text(&number, TextSize::Sm, weight, color)],
        ))];
        cells.extend(week.into_iter().map(|day| self.day(day, current)));
        let mut row = flex(Axis::Horizontal, 0.0, cells);
        if current {
            row.look.base = Style {
                fill: Some(Color::Selection),
                radius: Some(Radius::Lg),
                ..Style::default()
            };
        }
        Node::from(row)
    }

    /// A day's square cell. Today is an accent ring on a faint accent
    /// fill, a Sunday red, and a day of a neighbouring month so faint
    /// that the month's own days stand out as a shape. `on_band` says that
    /// the cell lies on the band of today's week.
    fn day(&self, day: Date, on_band: bool) -> Node {
        let today = day == self.today;
        let in_month = day.month() == self.month.month();
        // In the dark theme the band has almost the brightness of step 6, so
        // a number in that shade could not be seen on it.
        let faint = Color::Neutral(Step::of(if on_band { 8 } else { 6 }));
        let color = match (today, in_month, day.weekday() == Weekday::Sunday) {
            (true, ..) => Color::Accent(Step::of(11)),
            (_, false, _) => faint,
            (_, _, true) => Color::Danger(Step::of(11)),
            _ => Color::Text,
        };
        let weight = if today {
            Weight::Semibold
        } else {
            Weight::Regular
        };
        let number = text(&day.day().to_string(), TextSize::Base, weight, color);
        let mut mark = centred(CELL - 4.0, CELL - 4.0, vec![number]);
        if today {
            mark.look.base = Style {
                fill: Some(Color::Accent(Step::of(3))),
                border: Some(Color::Accent(Step::of(9))),
                border_width: Some(2.0),
                radius: Some(Radius::Full),
                ..Style::default()
            };
        }
        Node::from(centred(CELL, CELL, vec![Node::from(mark)]))
    }
}

#[cfg(test)]
mod tests;
