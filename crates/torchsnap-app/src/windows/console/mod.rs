// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The developer console window (LG1 design section 8, ADR 0084).
//!
//! A column: two toolbar rows of fixed height, then the list, which takes
//! the rest. Rows are flat and always fully shown. The window exists only
//! while collection is on and closes when it stops.

pub mod model;
mod rows;

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, Global,
    InteractiveElement, IntoElement, KeyBinding, ParentElement, Render, SharedString, Styled,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, px, size,
};
use torchsnap_core::console::{Level, Source, View};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::actions::{FocusNext, FocusPrev, focus_bindings, move_focus};
use torchsnap_ui::controls::select::{Select, SelectOption};
use torchsnap_ui::controls::{Button, ButtonSize, ButtonVariant, FilterPill};
use torchsnap_ui::scroll::{VirtualList, VirtualListEvent};
use torchsnap_ui::text::text_field::{self, TextField, TextFieldEvent};
use torchsnap_ui::theme;

use self::model::{ConsoleEvent, ConsoleModel};
use crate::ports::console::ConsolePort;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

/// The key context of the window's root.
pub const CONTEXT: &str = "Console";

actions!(
    console,
    [
        /// Empties the buffer for everyone and the list.
        Clear,
        /// Moves focus to the text filter.
        FocusFilter,
    ]
);

/// The height a row has before it is measured. Rows run from one line to
/// a few, and the list's scroll range is made of this value for every
/// row it has not measured yet (F5's stress findings), so it sits near
/// the mean: two lines of 16 px and the row padding.
const ESTIMATED_ROW_HEIGHT: f32 = 40.0;

const TOOLBAR_HEIGHT: f32 = 40.0;

/// The value of the "All sources" option in the source select.
const ALL_SOURCES: &str = "*all";

/// The console's port, set by [`init`] for the windows [`build`] makes.
///
/// [`build`]: WindowSpec::build
#[derive(Clone)]
struct ConsolePortGlobal(Arc<dyn ConsolePort>);

impl Global for ConsolePortGlobal {}

/// The window's own bindings, without the text field's.
fn bindings() -> Vec<KeyBinding> {
    let mut bindings = focus_bindings(CONTEXT);
    bindings.extend([
        KeyBinding::new("cmd-k", Clear, Some(CONTEXT)),
        KeyBinding::new("cmd-f", FocusFilter, Some(CONTEXT)),
    ]);
    bindings
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(text_field::bindings());
    cx.bind_keys(bindings());
}

/// Registers the window and its keys. The window opens only while the
/// port collects.
pub fn init(port: Arc<dyn ConsolePort>, cx: &mut App) {
    cx.set_global(ConsolePortGlobal(port));
    registry::register::<ConsoleWindow>(cx);
    bind_keys(cx);
}

pub struct ConsoleWindow {
    model: Entity<ConsoleModel>,
    list: Entity<VirtualList>,
    filter: Entity<TextField>,
    focus: FocusHandle,
    /// Rows that arrived below the viewport while the user read further
    /// up.
    pending: usize,
    /// Whether "Copy all" shows its confirmation.
    copied_all: bool,
    copied_reset: Option<gpui::Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ConsoleWindow {
    fn with_port(port: Arc<dyn ConsolePort>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|cx| ConsoleModel::new(port, cx));
        let rows_model = model.clone();
        let list = cx.new(|_| {
            VirtualList::variable(
                "console-rows",
                0,
                px(ESTIMATED_ROW_HEIGHT),
                move |ix, _, cx| rows::row(&rows_model, ix, cx),
            )
            .follow_tail()
        });
        let filter = cx.new(|cx| {
            let mut field = TextField::new("console-filter", "Filter records", window, cx);
            field.set_placeholder("Filter records", cx);
            field
        });

        let subscriptions = vec![
            cx.subscribe_in(&model, window, Self::on_model_event),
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
            filter,
            focus: cx.focus_handle(),
            pending: 0,
            copied_all: false,
            copied_reset: None,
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
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.clear(cx));
    }

    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.filter.focus_handle(cx), cx);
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
            this.update(cx, |this, cx| {
                this.copied_all = false;
                cx.notify();
            })
            .ok();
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
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Developer Tools".into()),
                ..TitlebarOptions::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(900.), px(600.)),
                cx,
            ))),
            window_min_size: Some(size(px(700.), px(400.))),
            ..WindowOptions::default()
        }
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ConsolePortGlobal(port) = cx.global::<ConsolePortGlobal>().clone();
        Self::with_port(port, window, cx)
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

impl Render for ConsoleWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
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
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| this.copy_all(cx)).ok();
                })
        };
        let clear = {
            let this = this.clone();
            Button::new("console-clear", "Clear")
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| this.clear(cx)).ok();
                })
        };

        let first_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(12.))
            .children(pills)
            .child(div().flex_1())
            .child(copy_all)
            .child(clear);

        let operation_chip = view.operation().map(|op| {
            let model = model.clone();
            Button::new("console-operation", format!("operation #{op}  \u{d7}"))
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Small)
                .on_click(move |_, cx| {
                    model.update(cx, |model, cx| model.set_operation(None, cx));
                })
        });

        let second_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(12.))
            .child(self.sources_select(cx))
            .child(div().flex_1().min_w_0().child(self.filter.clone()))
            .children(operation_chip)
            .child(
                counter_accessible(view)
                    .apply(div().id("console-counter"))
                    .debug_selector(|| "console-counter".into())
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(palette.text_tertiary)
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
                .text_size(px(13.))
                .text_color(palette.text_tertiary)
                .child(SharedString::from(text))
        });

        let new_pill = (self.pending > 0).then(|| {
            let list = self.list.clone();
            div()
                .absolute()
                .bottom(px(12.))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    Button::new("console-new-rows", format!("{} new", grouped(self.pending)))
                        .aria_label(new_rows_label(self.pending))
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Small)
                        .on_click(move |_, cx| {
                            list.update(cx, |list, cx| list.jump_to_tail(cx));
                        }),
                )
        });

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Clear, _, cx| this.clear(cx)))
            .on_action(cx.listener(|this, _: &FocusFilter, window, cx| {
                this.focus_filter(window, cx);
            }))
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| move_focus(true, window, cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, window, cx| move_focus(false, window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.surface)
            .text_color(palette.text_primary)
            .child(first_row)
            .child(second_row)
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
                            .child(self.list.clone()),
                    )
                    .children(empty)
                    .children(new_pill),
            )
    }
}

impl ConsoleWindow {
    /// The source select: "All sources" and one row per source that has
    /// a record. A checked row means the source is shown.
    fn sources_select(&self, cx: &App) -> Select {
        let view = self.model.read(cx).view();
        let sources = view.sources();
        let all_shown = sources.iter().all(|source| view.source_shown(source));

        let mut options = vec![SelectOption::new(ALL_SOURCES, "All sources")];
        options.extend(
            sources
                .iter()
                .map(|source| SelectOption::new(source_value(source), source.label().to_owned())),
        );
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

        let model = self.model.clone();
        Select::multi("console-sources", "Sources", options, selected)
            .placeholder("No sources")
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
mod tests;
