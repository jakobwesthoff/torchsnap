// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The developer console window (LG1 design section 8, ADR 0037).
//!
//! A column: two toolbar rows of fixed height, then the list, which takes
//! the rest. A row shows its whole line, and a record with details expands
//! under it on demand. The window exists only while collection is on and
//! closes when it stops.

mod keys;
pub mod model;
mod rows;

use std::sync::Arc;
use std::time::Duration;
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, AppContext as _, ClipboardItem, Context, ElementId, Entity, FocusHandle, Focusable,
    Global, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled,
    Subscription, Window, WindowOptions, actions, div, px,
};
use torchsnap_base::console::{Level, Record, Source, View};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::actions::{FocusCycling as _, keep_focus};
use torchsnap_ui::controls::select::{Select, SelectOption};
use torchsnap_ui::controls::{Button, FieldFrame, FilterPill};
use torchsnap_ui::focus_ring::{Placement, RingGroup, focus_ring};
use torchsnap_ui::layout::{HintBar, HintItem};
use torchsnap_ui::prelude::*;
use torchsnap_ui::scroll::columns::widest;
use torchsnap_ui::scroll::{
    ColumnHeader, ColumnLayout, ColumnSpec, Resize, VirtualList, VirtualListEvent,
};
use torchsnap_ui::text::text_field::{TextField, TextFieldEvent};
use torchsnap_ui::theme;

pub use self::keys::bindings;
use self::model::{ConsoleEvent, ConsoleModel, RecordSelectionMove};
pub use self::rows::ClockZone;
use crate::app_state;
use crate::models::gadgets::GadgetsModel;
use crate::ports::console::ConsolePort;
use crate::shell::chrome::{auxiliary_options, window_chrome};
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};
use crate::tokens::AppColors;

/// The key context of the window's root.
pub const CONTEXT: &str = "Console";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (900.0, 600.0);
pub const MINIMUM_SIZE: (f32, f32) = (700.0, 400.0);

/// The key context of the record list, which is one tab stop. The arrow
/// keys move a selection inside it and letters act on the selected row.
pub const LIST_CONTEXT: &str = "ConsoleList";

actions!(
    console,
    [
        /// Empties the buffer for everyone and the list.
        Clear,
        /// Moves focus to the text filter.
        FocusFilter,
        /// Selects the record above the selected one.
        SelectPrevious,
        /// Selects the record below the selected one.
        SelectNext,
        /// Selects the record a page above.
        SelectPagePrevious,
        /// Selects the record a page below.
        SelectPageNext,
        /// Selects the first record.
        SelectFirst,
        /// Selects the last record.
        SelectLast,
        /// Shows only the source of the selected record.
        FilterBySource,
        /// Shows only the operation of the selected record.
        FilterByOperation,
        /// Shows only a thread of the selected record: its first, and on
        /// each further press the next one.
        FilterByThread,
        /// Shows every source, operation and thread again.
        ClearNarrowing,
        /// Shows or hides the details of the selected record's row.
        ToggleDetails,
        /// Copies the selected record's line.
        CopyRecord,
        /// Returns the Source column to the width of its content.
        FitSourceColumn,
    ]
);

/// The height a row has before it is measured. Rows run from one line to
/// a few, and the list's scroll range is made of this value for every
/// row it has not measured yet (F5's stress findings), so it sits near
/// the mean: two lines of 16 px and the row padding.
const ESTIMATED_ROW_HEIGHT: f32 = 40.0;

const TOOLBAR_HEIGHT: f32 = 40.0;
/// The space between the controls of a toolbar row. A focus ring reaches
/// less far, so no control's fill covers a neighbour's ring.
const TOOLBAR_GAP: f32 = 8.0;

/// The row of column titles above the list.
const HEADER_HEIGHT: f32 = 28.0;

/// The largest share of the window's width the source column may take.
const MAX_SOURCE_SHARE: f32 = 0.4;

/// The value of the "All sources" option in the source select.
const ALL_SOURCES: &str = "*all";

/// The console's port, set by [`init`] for the windows [`build`] makes.
///
/// [`build`]: WindowSpec::build
#[derive(Clone)]
struct ConsolePortGlobal(Arc<dyn ConsolePort>);

impl Global for ConsolePortGlobal {}

/// Registers the window. The window opens only while the port collects.
/// Its keys come with the app's key table.
pub fn init(port: Arc<dyn ConsolePort>, cx: &mut App) {
    cx.set_global(ConsolePortGlobal(port));
    registry::register::<ConsoleWindow>(cx);
}

pub struct ConsoleWindow {
    model: Entity<ConsoleModel>,
    list: Entity<VirtualList>,
    /// Draws the ring of the copy button of a row over the neighbouring
    /// rows. The list's rows register in it each time they are built.
    ring_group: RingGroup,
    /// The widths of the columns of the rows, measured from their content.
    columns: Entity<ColumnLayout>,
    /// The revision of `columns` the list's rows were last laid out for.
    applied_revision: u64,
    filter: Entity<TextField>,
    focus: FocusHandle,
    /// The record list's tab stop.
    list_focus: FocusHandle,
    /// Rows that arrived below the viewport while the user read further
    /// up.
    pending: usize,
    /// Whether "Copy all" shows its confirmation.
    copied_all: bool,
    copied_reset: Option<gpui::Task<()>>,
    /// How many times a record was copied from the keyboard, while its
    /// confirmation shows. The number is part of the confirmation node's
    /// id, so a second copy is announced again.
    copied_record: Option<u64>,
    copies: u64,
    copied_record_reset: Option<gpui::Task<()>>,
    /// The copy of a record with details that waits for its text.
    copy_pending: Option<gpui::Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ConsoleWindow {
    fn with_port(
        port: Arc<dyn ConsolePort>,
        gadgets: Entity<GadgetsModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = cx.new(|cx| ConsoleModel::new(port, gadgets, cx));
        let rows_model = model.clone();
        let zone = cx.try_global::<ClockZone>().copied().unwrap_or_default();
        let columns = cx.new(|_| {
            ColumnLayout::new([
                ColumnSpec::new("time", "Time", Resize::Fixed),
                ColumnSpec::new("level", "Level", Resize::Fixed),
                ColumnSpec::new("source", "Source", Resize::Drag).lead(rows::SOURCE_LEAD),
                ColumnSpec::new("host", "", Resize::Fixed),
                ColumnSpec::new("message", "Message", Resize::Fill),
            ])
        });
        let rows_columns = columns.clone();
        let ring_group = RingGroup::new();
        let rows_ring_group = ring_group.clone();
        let list = cx.new(|_| {
            VirtualList::variable(
                "console-rows",
                0,
                px(ESTIMATED_ROW_HEIGHT),
                move |ix, _, cx| {
                    rows::row(&rows_model, &rows_columns, zone, ix, &rows_ring_group, cx)
                },
            )
            .follow_tail()
        });
        let filter = cx.new(|cx| {
            let mut field = TextField::new("console-filter", "Filter records", window, cx);
            field.set_placeholder("Filter records", cx);
            field
        });

        let focus = cx.focus_handle();
        let subscriptions = vec![
            // The operation and thread chips and the "new" button come and
            // go. When the one that has focus goes, focus returns to the
            // window so that its keys keep working.
            keep_focus(&focus, window, cx),
            cx.subscribe_in(&model, window, Self::on_model_event),
            cx.observe(&columns, |_, _, cx| cx.notify()),
            cx.observe(&model, |this, _, cx| {
                this.list.update(cx, |_, cx| cx.notify());
                cx.notify();
            }),
            cx.subscribe(&list, |this, _, event, cx| {
                match event {
                    VirtualListEvent::RowsBelow { pending } => this.pending = *pending,
                    VirtualListEvent::TailReached => this.pending = 0,
                }
                cx.notify();
            }),
            cx.subscribe(&filter, |this, field, event, cx| {
                if *event == TextFieldEvent::Changed {
                    let text = field.read(cx).text().to_owned();
                    this.model.update(cx, |model, cx| model.set_text(&text, cx));
                }
            }),
        ];

        if !model.read(cx).is_open() {
            // Collection stopped between the check that let the window
            // open and its build.
            cx.defer(|cx| registry::force_close(WindowId::Console, cx));
        }
        Self {
            model,
            list,
            ring_group,
            columns,
            applied_revision: 0,
            filter,
            focus,
            list_focus: cx.focus_handle().tab_stop(true),
            pending: 0,
            copied_all: false,
            copied_reset: None,
            copied_record: None,
            copies: 0,
            copied_record_reset: None,
            copy_pending: None,
            _subscriptions: subscriptions,
        }
    }

    fn on_model_event(
        &mut self,
        _: &Entity<ConsoleModel>,
        event: &ConsoleEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            ConsoleEvent::Rows {
                removed_front,
                appended,
            } => self.list.update(cx, |list, cx| {
                list.rows_removed_from_start(removed_front, cx);
                list.rows_appended(appended, cx);
            }),
            ConsoleEvent::Reset => {
                let count = self.model.read(cx).row_count();
                self.pending = 0;
                self.list.update(cx, |list, cx| list.reset(count, cx));
            }
            ConsoleEvent::Ended => {
                // Closing from inside the window's own update would
                // borrow the window twice.
                cx.defer(|cx| registry::force_close(WindowId::Console, cx));
            }
            ConsoleEvent::DetailsChanged => {
                self.list.update(cx, |list, cx| list.rows_changed(cx));
            }
            ConsoleEvent::CopyRequested(seq) => {
                if let Some(record) = self.model.read(cx).record(seq) {
                    self.copy_record(record, cx);
                }
            }
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.clear(cx));
    }

    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.filter.focus_handle(cx), cx);
    }

    /// Moves the selection and scrolls its row into view. Scrolling stops
    /// the list from following the tail when the row lies above it.
    ///
    /// A selection that the user scrolled out of view is brought back
    /// first and does not move: the key press that finds it gone would
    /// otherwise select a neighbour the user cannot see. Home and End name
    /// their target and always jump. A page is as many rows as are in
    /// view, at least one.
    fn select(&mut self, step: RecordSelectionMove, cx: &mut Context<Self>) {
        let steps_from_the_selection =
            !matches!(step, RecordSelectionMove::First | RecordSelectionMove::Last);
        if steps_from_the_selection
            && let Some(selected) = self.model.read(cx).selected_index()
            && self.list.read(cx).row_is_in_view(selected) == Some(false)
        {
            self.list
                .update(cx, |list, cx| list.scroll_to_row(selected, cx));
            return;
        }
        let page = self
            .list
            .read(cx)
            .rows_in_view()
            .map_or(model::PAGE_ROWS, |rows| rows.max(1));
        let row = self
            .model
            .update(cx, |model, cx| model.select(step, page, cx));
        if let Some(row) = row {
            self.list.update(cx, |list, cx| list.scroll_to_row(row, cx));
        }
    }

    /// Applies a filter chosen from the selected record, then keeps that
    /// record in view.
    fn filter_by_selection(
        &mut self,
        filter: impl FnOnce(&mut ConsoleModel, &Record, &mut Context<ConsoleModel>),
        cx: &mut Context<Self>,
    ) {
        let Some(record) = self.model.read(cx).selected_record() else {
            return;
        };
        self.model
            .update(cx, |model, cx| filter(model, &record, cx));
        self.scroll_selection_into_view_after_reset(cx);
    }

    /// Scrolls the selected row into view once the list has handled the
    /// model's `Reset`. The model announces new rows only after the running
    /// handler returns, and the list then jumps to its end, so a scroll
    /// issued by the handler itself would be undone.
    fn scroll_selection_into_view_after_reset(&mut self, cx: &mut Context<Self>) {
        let window = cx.entity();
        cx.defer(move |cx| {
            window.update(cx, |this, cx| {
                if let Some(row) = this.model.read(cx).selected_index() {
                    this.list.update(cx, |list, cx| list.scroll_to_row(row, cx));
                }
            });
        });
    }

    /// Escape in the list. The selected record stays selected, since
    /// widening the list never hides it, and scrolls back into view.
    /// Without a narrowing the key goes on to whatever else binds it.
    fn clear_narrowing(&mut self, cx: &mut Context<Self>) {
        if !self.model.update(cx, |model, cx| model.clear_narrowing(cx)) {
            cx.propagate();
            return;
        }
        self.scroll_selection_into_view_after_reset(cx);
    }

    /// Enter in the list. A button inside the list, such as the selected
    /// row's copy button, takes Enter as its own click, so the key goes on
    /// to it unless the list itself has focus.
    fn toggle_selected_details(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.list_focus.is_focused(window) {
            cx.propagate();
            return;
        }
        if let Some(seq) = self.model.read(cx).selected() {
            self.model
                .update(cx, |model, cx| model.toggle_details(seq, cx));
        }
    }

    fn copy_selected(&mut self, cx: &mut Context<Self>) {
        let Some(record) = self.model.read(cx).selected_record() else {
            return;
        };
        self.copy_record(record, cx);
    }

    /// Puts a record on the clipboard: its line and its details. A detail
    /// such as a stack is resolved by the console port off the main thread,
    /// which is slow the first time, so a record with details waits for it
    /// before it writes the clipboard. A copy that starts while another waits
    /// replaces it. A record without details is copied at once.
    fn copy_record(&mut self, record: Arc<Record>, cx: &mut Context<Self>) {
        if record.details.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(View::copy_line(&record)));
            self.confirm_record_copy(cx);
            return;
        }
        let text = self.model.read(cx).copy_text(record);
        self.copy_pending = Some(cx.spawn(async move |this, cx| {
            let text = text.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                this.copy_pending = None;
                this.confirm_record_copy(cx);
            }));
        }));
    }

    /// Shows the confirmation of a record copy for a moment.
    fn confirm_record_copy(&mut self, cx: &mut Context<Self>) {
        self.copies += 1;
        self.copied_record = Some(self.copies);
        self.copied_record_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.copied_record = None;
                cx.notify();
            }));
        }));
        cx.notify();
    }

    fn copy_all(&mut self, cx: &mut Context<Self>) {
        let text = self.model.read(cx).copy_all();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_all = true;
        // Replacing the task cancels the previous timer.
        self.copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.copied_all = false;
                cx.notify();
            }));
        }));
        cx.notify();
    }
}

impl Focusable for ConsoleWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WindowSpec for ConsoleWindow {
    const ID: WindowId = WindowId::Console;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Console).then_some(())
    }

    fn unavailable(cx: &App) -> Option<String> {
        let port = cx.try_global::<ConsolePortGlobal>()?;
        (!port.0.enabled()).then(|| "the developer console is off".to_owned())
    }

    fn options((): &Self::Params, cx: &App) -> WindowOptions {
        auxiliary_options(Self::ID, WINDOW_SIZE, MINIMUM_SIZE, None, cx)
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ConsolePortGlobal(port) = cx.global::<ConsolePortGlobal>().clone();
        // The models exist from start step 14 on, before any window can
        // open.
        let gadgets = app_state::models(cx).gadgets;
        Self::with_port(port, gadgets, window, cx)
    }

    fn reopen(&mut self, (): Self::Params, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let model = self.model.read(cx);
        let view = model.view();
        serde_json::json!({
            "shown": view.shown_count(),
            "total": view.total_count(),
            "missed": view.missed(),
            "open": model.is_open(),
            "text": view.text(),
        })
    }
}

// =========================================================
// Rendering
// =========================================================

const LEVELS: [(Level, &str); 5] = [
    (Level::Error, "Error"),
    (Level::Warn, "Warn"),
    (Level::Info, "Info"),
    (Level::Debug, "Debug"),
    (Level::Trace, "Trace"),
];

/// `1204` as `1,204`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "317 of 1,521 · 0 missed".
fn counter_text(view: &View) -> String {
    let missed = usize::try_from(view.missed()).unwrap_or(usize::MAX);
    format!(
        "{} of {} \u{b7} {} missed",
        grouped(view.shown_count()),
        grouped(view.total_count()),
        grouped(missed),
    )
}

/// What the list area says while it has no row to show.
fn empty_text(view: &View) -> Option<String> {
    if view.is_empty() {
        return Some("No records yet".to_owned());
    }
    (view.shown_count() == 0).then(|| {
        format!(
            "No record matches the filters ({} hidden)",
            grouped(view.total_count())
        )
    })
}

/// The counter as a status, so a change of the numbers is a change of
/// the label a reader announces.
fn counter_accessible(view: &View) -> Accessible {
    let missed = usize::try_from(view.missed()).unwrap_or(usize::MAX);
    Accessible::labelled(
        Role::Status,
        format!(
            "{} of {} records shown, {} missed",
            grouped(view.shown_count()),
            grouped(view.total_count()),
            grouped(missed),
        ),
    )
}

/// The note over the empty list as a status.
fn empty_accessible(text: &str) -> Accessible {
    Accessible::labelled(Role::Status, text.to_owned())
}

/// The name of the button that jumps to rows below the viewport.
fn new_rows_label(pending: usize) -> String {
    let noun = if pending == 1 { "record" } else { "records" };
    format!("{} new {noun} below, jump to the newest", grouped(pending))
}

/// A hint of the key table as the bar draws it. The table position names
/// the hint's node, so it stays put while others come and go.
fn hint_item(hint: &keys::Hint) -> HintItem {
    HintItem::keys(hint.combos.clone(), hint.label).slot(hint.index)
}

/// The list the rows belong to, which gives their options a context.
fn records_accessible() -> Accessible {
    Accessible::labelled(Role::ListBox, "Log records")
}

fn source_value(source: &Source) -> String {
    match source {
        Source::Torchsnap => "torchsnap".to_owned(),
        Source::Gadget(id) => format!("gadget:{id}"),
    }
}

/// What the closed source select says about the sources it shows, so
/// that a list with every source in it does not read like an active
/// filter. The rows of the open list stay one per source.
fn sources_summary(shown: &[Source], total: usize) -> SharedString {
    match shown {
        [only] if total > 1 => only.label().to_owned().into(),
        _ if shown.len() == total => "All sources".into(),
        _ => format!("{} sources", shown.len()).into(),
    }
}

impl Render for ConsoleWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The rows register their rings again while the list is laid out.
        self.ring_group.new_frame();
        self.measure_columns(window, cx);
        let palette = theme::palette(cx);
        let app_colors = AppColors::of(cx);
        let this = cx.weak_entity();
        let model = self.model.clone();
        let view = self.model.read(cx).view();

        let pills = LEVELS.map(|(level, label)| {
            let model = model.clone();
            FilterPill::new(
                ("console-level", level.index()),
                label,
                view.level_shown(level),
            )
            .tint(rows::level_color(&app_colors, level))
            .count(view.level_count(level))
            .on_change(move |shown, _, cx| {
                let shown = *shown;
                model.update(cx, |model, cx| model.set_level_shown(level, shown, cx));
            })
        });

        let copy_label = if self.copied_all {
            "Copied"
        } else {
            "Copy all"
        };
        let copy_all = {
            let this = this.clone();
            Button::new("console-copy-all", copy_label)
                .kind(ButtonKind::Quiet)
                .small()
                .on_click(move |_, cx| {
                    torchsnap_ui::released::ignore_released(
                        this.update(cx, |this, cx| this.copy_all(cx)),
                    );
                })
        };
        let clear = {
            let this = this.clone();
            Button::new("console-clear", "Clear")
                .kind(ButtonKind::Quiet)
                .small()
                .on_click(move |_, cx| {
                    torchsnap_ui::released::ignore_released(
                        this.update(cx, |this, cx| this.clear(cx)),
                    );
                })
        };

        let first_row = h_flex()
            .flex_none()
            .items_center()
            .gap(px(TOOLBAR_GAP))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(12.))
            .children(pills)
            .child(div().flex_1())
            .child(copy_all)
            .child(clear);

        let operation_chip = view.operation().map(|op| {
            let model = model.clone();
            let list_focus = self.list_focus.clone();
            Button::new("console-operation", format!("operation #{op}  \u{d7}"))
                .kind(ButtonKind::Outline)
                .small()
                .on_click(move |window, cx| {
                    model.update(cx, |model, cx| model.set_operation(None, cx));
                    // The chip goes with the filter it showed, and only the
                    // list carries the keys that move through the records.
                    window.focus(&list_focus, cx);
                })
        });

        let thread_chip = view.thread().map(|thread| {
            let model = model.clone();
            let list_focus = self.list_focus.clone();
            Button::new("console-thread", format!("thread {thread}  \u{d7}"))
                .kind(ButtonKind::Outline)
                .small()
                .on_click(move |window, cx| {
                    model.update(cx, |model, cx| model.set_thread(None, cx));
                    // As with the operation chip: the chip goes with its
                    // filter, and only the list carries the record keys.
                    window.focus(&list_focus, cx);
                })
        });

        let copied_note = self.copied_record.map(|copy| {
            Accessible::labelled(Role::Status, "Record copied to the clipboard")
                .apply(div().id(ElementId::NamedInteger("console-copied".into(), copy)))
                .debug_selector(|| "console-copied".into())
                .flex_none()
                .text_scale_size(TextSize::Sm, &theme::metrics(cx))
                .text_color(palette.text_secondary)
                .child("Copied")
        });

        let second_row = h_flex()
            .flex_none()
            .items_center()
            .gap(px(TOOLBAR_GAP))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(12.))
            .child(self.sources_select(cx))
            .child(FieldFrame::new(self.filter.clone()).grow())
            .children(operation_chip)
            .children(thread_chip)
            .children(copied_note)
            .child(
                counter_accessible(view)
                    .apply(div().id("console-counter"))
                    .debug_selector(|| "console-counter".into())
                    .flex_none()
                    .text_scale_size(TextSize::Sm, &theme::metrics(cx))
                    .text_color(palette.text_muted)
                    .child(SharedString::from(counter_text(view))),
            );

        let empty = empty_text(view).map(|text| {
            empty_accessible(&text)
                .apply(div().id("console-empty"))
                .debug_selector(|| "console-empty".into())
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.text_muted)
                .child(SharedString::from(text))
        });

        let new_pill = (self.pending > 0).then(|| {
            let list = self.list.clone();
            let list_focus = self.list_focus.clone();
            div()
                .debug_selector(|| "console-new-rows".into())
                .absolute()
                .bottom(px(12.))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    Button::new("console-new-rows", format!("{} new", grouped(self.pending)))
                        .aria_label(new_rows_label(self.pending))
                        .kind(ButtonKind::Filled(Scale::Accent))
                        .small()
                        .on_click(move |window, cx| {
                            list.update(cx, |list, cx| list.jump_to_tail(cx));
                            // The button goes with the jump. The list it
                            // served is where focus belongs.
                            window.focus(&list_focus, cx);
                        }),
                )
        });

        theme::window_root(cx)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .focus_cycling(cx)
            .on_action(cx.listener(|this, _: &Clear, _, cx| this.clear(cx)))
            .on_action(cx.listener(|this, _: &FocusFilter, window, cx| {
                this.focus_filter(window, cx);
            }))
            .child(
                window_chrome(WindowId::Console)
                    .title(WindowId::Console.title())
                    .child(
                        v_flex()
                            .size_full()
                            .child(first_row)
                            .child(second_row)
                            .child(
                                div()
                                    .flex_none()
                                    .h(px(HEADER_HEIGHT))
                                    .flex()
                                    .items_center()
                                    .border_t_1()
                                    .border_color(palette.border)
                                    .font_family(theme::Theme::of(cx).fonts.mono)
                                    .text_scale_size(
                                        rows::ROW_TEXT,
                                        &torchsnap_ui::theme::metrics(cx),
                                    )
                                    .child(ColumnHeader::new(self.columns.clone(), rows::INSETS)),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "console-list".into())
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .border_t_1()
                                    .border_color(palette.border)
                                    .child(
                                        records_accessible()
                                            .apply(div().id("console-records").size_full())
                                            .key_context(LIST_CONTEXT)
                                            .track_focus(&self.list_focus)
                                            .on_action(cx.listener(
                                                |this, _: &SelectPrevious, _, cx| {
                                                    this.select(RecordSelectionMove::Previous, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &SelectNext, _, cx| {
                                                    this.select(RecordSelectionMove::Next, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &SelectPagePrevious, _, cx| {
                                                    this.select(
                                                        RecordSelectionMove::PagePrevious,
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &SelectPageNext, _, cx| {
                                                    this.select(RecordSelectionMove::PageNext, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &SelectFirst, _, cx| {
                                                    this.select(RecordSelectionMove::First, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &SelectLast, _, cx| {
                                                    this.select(RecordSelectionMove::Last, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &FilterBySource, _, cx| {
                                                    this.filter_by_selection(
                                                        |model, record, cx| {
                                                            model.only_source(
                                                                &Source::of(record),
                                                                cx,
                                                            )
                                                        },
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &FilterByOperation, _, cx| {
                                                    this.filter_by_selection(
                                                        |model, record, cx| {
                                                            if record.op.is_some() {
                                                                model.set_operation(record.op, cx);
                                                            }
                                                        },
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &FilterByThread, _, cx| {
                                                    this.filter_by_selection(
                                                        |model, record, cx| {
                                                            if let Some(next) =
                                                                model.view().next_thread_of(record)
                                                            {
                                                                model.set_thread(Some(next), cx);
                                                            }
                                                        },
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &ClearNarrowing, _, cx| {
                                                    this.clear_narrowing(cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &ToggleDetails, window, cx| {
                                                    this.toggle_selected_details(window, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &CopyRecord, _, cx| {
                                                    this.copy_selected(cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &FitSourceColumn, _, cx| {
                                                    this.fit_source_column(cx);
                                                },
                                            ))
                                            .child(self.list.clone())
                                            // The list fills its bordered panel, so the ring
                                            // follows the list's own edge.
                                            .child(focus_ring(
                                                &self.list_focus,
                                                0.,
                                                Placement::Inside,
                                                cx,
                                            ))
                                            .child(self.ring_group.ring(cx)),
                                    )
                                    .children(empty)
                                    .children(new_pill),
                            )
                            .child(HintBar::flow(
                                "console-hints",
                                keys::hints(
                                    self.model.read(cx).selected_record().as_deref(),
                                    self.model.read(cx).view().narrowed(),
                                    torchsnap_ui::keys::key_system(cx),
                                )
                                .iter()
                                .map(hint_item)
                                .collect(),
                            )),
                    ),
            )
    }
}

impl ConsoleWindow {
    /// The keyboard counterpart of a double click on the Source column's
    /// header handle. The layout notifies only when a width changed, which
    /// is what makes the window lay the rows out again.
    fn fit_source_column(&mut self, cx: &mut Context<Self>) {
        self.columns.update(cx, |columns, cx| {
            let revision = columns.revision();
            columns.fit("source");
            if columns.revision() != revision {
                cx.notify();
            }
        });
    }

    /// Sizes the columns from what they hold, in the font the rows use: the
    /// widest clock, level and source name, and each column's title. The
    /// rows are laid out again when a width changed, since the message
    /// column's width changes with them.
    fn measure_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mono = gpui::font(theme::Theme::of(cx).fonts.mono);
        let semibold = gpui::Font {
            weight: gpui::FontWeight::SEMIBOLD,
            ..mono.clone()
        };
        let size = torchsnap_ui::theme::metrics(cx).text(rows::ROW_TEXT).size;
        let measure = |font: &gpui::Font, texts: &[SharedString]| widest(window, font, size, texts);
        let text = |text: &str| SharedString::from(text.to_owned());

        // Every digit is as wide as the others in a monospaced face, but not
        // in the fallback of a missing one, so each digit is tried.
        let clocks: Vec<SharedString> = (0..10)
            .map(|d| text(&format!("{d}{d}:{d}{d}:{d}{d}.{d}{d}{d}")))
            .collect();
        let levels: Vec<SharedString> = Level::ALL.iter().map(|l| text(l.label())).collect();
        let sources: Vec<SharedString> = self
            .model
            .read(cx)
            .view()
            .sources()
            .iter()
            .map(|source| text(source.label()))
            .collect();

        let time = measure(&mono, &clocks).max(measure(&mono, &[text("Time")]));
        let level = measure(&semibold, &levels).max(measure(&mono, &[text("Level")]));
        let source = measure(&mono, &sources).max(measure(&mono, &[text("Source")]));
        let host = measure(&mono, &[text("host")]);
        let source_min = measure(&mono, &[text("0000")]);
        let source_max = window.viewport_size().width * MAX_SOURCE_SHARE;

        self.columns.update(cx, |columns, _| {
            columns.set_fits(&[
                ("time", time),
                ("level", level),
                ("source", source),
                ("host", host),
            ]);
            columns.set_limits("source", source_min, source_max);
        });
        let revision = self.columns.read(cx).revision();
        if revision != self.applied_revision {
            self.applied_revision = revision;
            self.list.update(cx, |list, cx| list.rows_changed(cx));
        }
    }

    /// The source select: "All sources" and one row per source that has
    /// a record. A checked row means the source is shown.
    fn sources_select(&self, cx: &App) -> Select {
        let view = self.model.read(cx).view();
        let sources = view.sources();
        let all_shown = sources.iter().all(|source| view.source_shown(source));

        let mut options = vec![SelectOption::new(ALL_SOURCES, "All sources")];
        let palette = theme::palette(cx);
        let app_colors = AppColors::of(cx);
        let model = self.model.read(cx);
        options.extend(sources.iter().map(|source| {
            let dot = rows::source_dot_color(&palette, &app_colors, model.dot_position(source));
            SelectOption::new(source_value(source), source.label().to_owned()).dot(dot)
        }));
        let mut selected: Vec<SharedString> = Vec::new();
        if all_shown {
            selected.push(ALL_SOURCES.into());
        }
        selected.extend(
            sources
                .iter()
                .filter(|source| view.source_shown(source))
                .map(|source| SharedString::from(source_value(source))),
        );

        let shown: Vec<Source> = sources
            .iter()
            .filter(|source| view.source_shown(source))
            .cloned()
            .collect();
        let summary = sources_summary(&shown, sources.len());

        let model = self.model.clone();
        Select::multi("console-sources", "Sources", options, selected)
            .placeholder("No sources")
            .summary(summary)
            .width(180.)
            .on_change_multi(move |values, _, cx| {
                let all_now = values.iter().any(|value| value == ALL_SOURCES);
                model.update(cx, |model, cx| {
                    if all_now != all_shown {
                        model.show_all_sources(cx);
                        return;
                    }
                    for source in model.view().sources() {
                        let shown = values.iter().any(|value| *value == source_value(&source));
                        if shown != model.view().source_shown(&source) {
                            model.set_source_shown(&source, shown, cx);
                        }
                    }
                });
            })
    }
}

#[cfg(test)]
mod screenshots;
#[cfg(test)]
mod tests;
