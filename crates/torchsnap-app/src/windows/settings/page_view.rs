// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SettingsPage` renderer (ADR 15).
//!
//! [`PageView`] draws one page against a [`PageSource`] and owns the
//! behaviour every page shares: which items are enabled, when a value is
//! written, how stats load and what an action shows while it runs and
//! after. Host pages and gadget pages differ only in their source.
//!
//! The view owns every task it starts (stats loads, actions, the fade of
//! a message), so leaving the page cancels them.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Hsla, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Task, Window, div, px,
};
use serde_json::{Value, json};
use torchsnap_base::settings::page::{ChoiceOption, Item, SettingsPage};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::{
    LinkButton, SegmentOption, SegmentedControl, Select, SelectOption, Slider,
};
use torchsnap_ui::layout::SwitchRow;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::row_note::RowNote;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::text::text_field::TextField;
use torchsnap_ui::theme::{self};

use crate::app_state::AppState;
use crate::models::opener_jobs::OpenerJobs;
use crate::ports::PortError;
use crate::ports::gadgets::GadgetsPort;
pub use crate::ports::gadgets::StatsTree;

mod actions;
mod fields;
mod stats;
mod values;
mod view_item;

#[cfg(test)]
use actions::action_caption;
use actions::{ActionState, Message};
use fields::{Field, stored_text};
use stats::StatsBlock;

pub use actions::{MESSAGE_FADE_DURATION, MESSAGE_SHOWN_DURATION};
#[cfg(any(test, feature = "test-support"))]
pub use stats::StatLine;
pub use stats::stats_tree;

pub use view_item::keys as view_keys;

#[cfg(test)]
mod tests;

/// What a finished action reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionOutcome {
    /// Shown under the action's row for a few seconds.
    pub message: Option<String>,
}

/// Where a page's values come from and where its stats and actions go.
pub trait PageSource {
    /// The stored value of a page key.
    fn value(&self, key: &str, cx: &App) -> Option<Value>;

    /// The default of a page key, for a stored value that is missing or
    /// of the wrong type.
    fn default_value(&self, _key: &str, _cx: &App) -> Option<Value> {
        None
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App);

    /// The tree the stats item `source` shows: display only.
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>>;

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>>;

    /// The port a `view` item opens its session through. Host pages have
    /// no gadget views, so theirs is `None`.
    fn views(&self, _cx: &App) -> Option<(GadgetId, Arc<dyn GadgetsPort>)> {
        None
    }

    /// False greys the whole page, as for a disabled gadget.
    fn enabled(&self, cx: &App) -> bool;

    /// Calls `on_change` whenever a value, or whether the page is
    /// enabled, may have changed. Dropping the subscription stops it.
    fn observe(&self, cx: &mut App, on_change: Box<dyn FnMut(&mut App)>) -> Subscription;
}

/// The most options a choice shows as segments. More go into a select.
const MAX_SEGMENTS: usize = 4;

/// How much of a page shows while its source is not enabled.
const GREYED_OPACITY: f32 = 0.5;

/// The width of the controls that have none of their own.
const CONTROL_WIDTH: f32 = 220.0;
const SLIDER_WIDTH: f32 = 260.0;

/// Opens a note's link.
pub type LinkOpener = Rc<dyn Fn(&str, &mut App)>;

/// Draws a `shortcut` item, which the page cannot: it records keys and
/// registers the shortcut with the host.
pub type ShortcutRenderer = Rc<dyn Fn(&Item, &mut Window, &mut App) -> AnyElement>;

/// An item's place: section and item index.
type Pos = (usize, usize);

pub struct PageView {
    id: SharedString,
    page: Rc<SettingsPage>,
    source: Rc<dyn PageSource>,
    shortcut: Option<ShortcutRenderer>,
    open_link: LinkOpener,
    fields: HashMap<Pos, Field>,
    stats: HashMap<Pos, StatsBlock>,
    actions: HashMap<Pos, ActionState>,
    /// The sessions of the page's `view` items.
    views: HashMap<Pos, view_item::ViewBlock>,
    _subscriptions: Vec<Subscription>,
}

impl PageView {
    /// The view of `page` over `source`. `id` tells the page's elements
    /// from those of other pages, so it names the page's owner (a gadget
    /// id or `host`).
    pub fn new(
        id: impl Into<SharedString>,
        page: SettingsPage,
        source: Rc<dyn PageSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let page = Rc::new(page);
        let mut subscriptions = Vec::new();

        // Text and number items edit a draft in a field of their own, so
        // each gets one up front.
        let mut fields = HashMap::new();
        for (s, section) in page.sections.iter().enumerate() {
            for (i, item) in section.items.iter().enumerate() {
                let pos = (s, i);
                let (label, placeholder, secret) = match item {
                    Item::Text {
                        label,
                        placeholder,
                        secret,
                        ..
                    } => (label, placeholder.clone(), *secret),
                    Item::Number { label, .. } => (label, None, false),
                    _ => continue,
                };
                let initial = stored_text(&*source, item, cx);
                let field_id = SharedString::from(format!("{id}-{s}-{i}-field"));
                let entity = cx.new(|cx| {
                    let mut field = TextField::new(field_id, label.clone(), window, cx);
                    if let Some(placeholder) = placeholder {
                        field.set_placeholder(placeholder, cx);
                    }
                    field.set_masked(secret, cx);
                    field.set_text(&initial, window, cx);
                    field
                });
                subscriptions.push(cx.subscribe(&entity, move |this, _, event, cx| {
                    this.on_field_event(pos, *event, cx);
                }));
                fields.insert(
                    pos,
                    Field {
                        entity,
                        synced: initial,
                        problem: None,
                    },
                );
            }
        }

        let this = cx.weak_entity();
        subscriptions.push(source.observe(
            cx,
            Box::new(move |cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                    this.load_missing_stats(cx);
                    this.sync_views(cx);
                    cx.notify();
                }));
            }),
        ));
        // A draft that was typed but never committed is written when the
        // page goes away.
        subscriptions.push(cx.on_release(|this, cx| {
            this.commit_all(cx);
            // The page is left: its views' sessions end with it.
            this.close_views();
        }));

        let mut view = Self {
            id,
            page,
            source,
            shortcut: None,
            open_link: Rc::new(open_in_system),
            fields,
            stats: HashMap::new(),
            actions: HashMap::new(),
            views: HashMap::new(),
            _subscriptions: subscriptions,
        };
        view.load_missing_stats(cx);
        view.sync_views(cx);
        view
    }

    /// Draws `shortcut` items through `renderer`. Without one they show
    /// their stored accelerator as text.
    #[must_use]
    pub fn with_shortcut_renderer(mut self, renderer: ShortcutRenderer) -> Self {
        self.shortcut = Some(renderer);
        self
    }

    /// Opens links through `opener` instead of the system's.
    #[must_use]
    pub fn with_link_opener(mut self, opener: LinkOpener) -> Self {
        self.open_link = opener;
        self
    }

    fn item(&self, pos: Pos) -> Option<&Item> {
        self.page.sections.get(pos.0)?.items.get(pos.1)
    }

    // =========================================================
    // Reading values
    // =========================================================

    /// The stored value of `key` if `fits` accepts it, otherwise the
    /// default if that fits.
    fn effective(&self, key: &str, fits: fn(&Value) -> bool, cx: &App) -> Option<Value> {
        effective(&*self.source, key, fits, cx)
    }

    fn conditions_hold(&self, item: &Item, cx: &App) -> bool {
        let conditions = item.enabled_when();
        let current: HashMap<&str, Value> = conditions
            .iter()
            .filter_map(|condition| {
                let key = condition.key.as_str();
                self.effective(key, |_| true, cx).map(|value| (key, value))
            })
            .collect();
        values::all_hold(conditions, |key| current.get(key))
    }
}

/// The stored value of `key` if `fits` accepts it, otherwise the default
/// if that fits.
fn effective(
    source: &dyn PageSource,
    key: &str,
    fits: fn(&Value) -> bool,
    cx: &App,
) -> Option<Value> {
    source
        .value(key, cx)
        .filter(fits)
        .or_else(|| source.default_value(key, cx).filter(fits))
}

fn is_bool(value: &Value) -> bool {
    value.is_boolean()
}

fn is_number(value: &Value) -> bool {
    value.is_number()
}

fn is_string(value: &Value) -> bool {
    value.is_string()
}

/// The system's way of opening a link: the opener of the platform, on
/// core's blocking pool because it waits for the system to start the
/// handler.
fn open_in_system(url: &str, cx: &mut App) {
    let opener = cx.global::<AppState>().platform.opener.clone();
    OpenerJobs::new(opener, cx).open_url(url, cx).detach();
}

// =========================================================
// Drawing
// =========================================================

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields(window, cx);
        let page = self.page.clone();
        let page_enabled = self.source.enabled(cx);

        let mut sections = Vec::new();
        for (s, section) in page.sections.iter().enumerate() {
            let mut card = Section::new(SharedString::from(format!("{}-{s}", self.id)));
            if let Some(title) = &section.title {
                card = card.title(title.clone());
            }
            for (i, item) in section.items.iter().enumerate() {
                card = card.children(self.item_elements((s, i), item, page_enabled, window, cx));
            }
            sections.push(card.into_any_element());
        }

        v_flex()
            .gap(px(16.))
            .opacity(if page_enabled { 1.0 } else { GREYED_OPACITY })
            .children(sections)
    }
}

impl PageView {
    fn element_id(&self, pos: Pos, part: &str) -> SharedString {
        SharedString::from(format!("{}-{}-{}-{part}", self.id, pos.0, pos.1))
    }

    /// The elements one item adds to its section: usually one row, and a
    /// note below it when there is something to say.
    fn item_elements(
        &self,
        pos: Pos,
        item: &Item,
        page_enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let enabled = page_enabled && self.conditions_hold(item, cx);
        let off = !enabled;
        let row_id = self.element_id(pos, "row");
        let source = self.source.clone();
        let weak = cx.weak_entity();

        match item {
            Item::Toggle {
                key,
                label,
                description,
                ..
            } => {
                let on = values::read_toggle(self.effective(key, is_bool, cx).as_ref());
                let write = {
                    let key = key.clone();
                    Rc::new(move |value: bool, cx: &mut App| {
                        source.set_value(&key, json!(value), cx);
                    })
                };
                let mut row =
                    SwitchRow::new(row_id, self.element_id(pos, "switch"), label.clone(), on)
                        .selector(format!("control-{}-{}", pos.0, pos.1))
                        .disabled(off)
                        .on_change(move |value, _, cx| write(value, cx));
                if let Some(description) = description {
                    row = row.description(description.clone());
                }
                vec![row.into_any_element()]
            }

            Item::Slider {
                key,
                label,
                description,
                min,
                max,
                step,
                integer,
                format,
                ..
            } => {
                let value =
                    values::read_slider(self.effective(key, is_number, cx).as_ref(), *min, *max);
                let (key, integer, format) = (key.clone(), *integer, format.clone());
                let slider = Slider::new(
                    self.element_id(pos, "slider"),
                    value,
                    *min,
                    *max,
                    label.clone(),
                )
                .step(*step)
                .format(move |value| format.display(value))
                .disabled(off)
                .on_change(move |value, _, cx| {
                    source.set_value(&key, values::slider_value(*value, integer), cx);
                });
                let slider = div().w(px(SLIDER_WIDTH)).child(slider);
                vec![row(row_id, label, description, control(pos, slider), off).into_any_element()]
            }

            Item::Number {
                label, description, ..
            }
            | Item::Text {
                label, description, ..
            } => {
                let Some(field) = self.fields.get(&pos) else {
                    return Vec::new();
                };
                field
                    .entity
                    .update(cx, |field, cx| field.set_disabled(off, cx));
                let framed = self.field_control(pos, field, off, weak);
                let mut elements = vec![
                    row(row_id, label, description, control(pos, framed), off).into_any_element(),
                ];
                if let Some(problem) = &field.problem {
                    elements.push(note_under(
                        format!("problem-{}-{}", pos.0, pos.1),
                        self.element_id(pos, "problem"),
                        problem.clone(),
                        theme::palette(cx).danger_text,
                    ));
                }
                elements
            }

            Item::Choice {
                key,
                label,
                description,
                options,
                ..
            } => {
                let selected =
                    values::read_choice(self.effective(key, is_string, cx).as_ref(), options)
                        .map(str::to_owned);
                let key = key.clone();
                let write = move |value: &SharedString, cx: &mut App| {
                    source.set_value(&key, json!(value.to_string()), cx);
                };
                let picker = choice_control(
                    self.element_id(pos, "choice"),
                    label,
                    options,
                    selected,
                    off,
                    write,
                );
                vec![row(row_id, label, description, control(pos, picker), off).into_any_element()]
            }

            Item::Shortcut {
                key,
                label,
                description,
            } => {
                let shown = match &self.shortcut {
                    Some(render) => render(item, window, cx),
                    None => {
                        let accelerator =
                            values::read_text(self.effective(key, is_string, cx).as_ref());
                        div()
                            .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
                            .text_color(theme::palette(cx).text_secondary)
                            .child(accelerator)
                            .into_any_element()
                    }
                };
                vec![row(row_id, label, description, control(pos, shown), false).into_any_element()]
            }

            Item::Stats { label, refresh, .. } => {
                self.stats_elements(pos, label.as_deref(), *refresh, enabled, weak, cx)
            }

            Item::View { label, .. } => {
                let mut elements = Vec::new();
                if let Some(label) = label {
                    elements.push(
                        Row::new(self.element_id(pos, "view"), label.clone()).into_any_element(),
                    );
                }
                elements.extend(self.view_elements(pos, window, cx));
                if let Some(message) = self
                    .actions
                    .get(&pos)
                    .and_then(|state| state.message.as_ref())
                {
                    elements.push(self.message_note(
                        pos,
                        message,
                        theme::palette(cx).text_secondary,
                    ));
                }
                elements
            }

            Item::Action {
                label,
                description,
                style,
                button,
                confirm,
                ..
            } => {
                let state = self.actions.get(&pos);
                let running = state.is_some_and(|state| state.running);
                let button = self.action_button(
                    pos,
                    *style,
                    button.as_deref(),
                    confirm.as_deref(),
                    off || running,
                    weak,
                );
                let mut elements = vec![
                    row(row_id, label, description, control(pos, button), off).into_any_element(),
                ];
                let palette = theme::palette(cx);
                if let Some(error) = state.and_then(|state| state.error.clone()) {
                    elements.push(note_under(
                        format!("action-error-{}-{}", pos.0, pos.1),
                        self.element_id(pos, "action-error"),
                        error,
                        palette.danger_text,
                    ));
                }
                if let Some(message) = state.and_then(|state| state.message.as_ref()) {
                    elements.push(self.message_note(pos, message, palette.text_secondary));
                }
                elements
            }

            Item::Note { text, link } => {
                let mut note = v_flex()
                    .items_start()
                    .gap(px(4.))
                    .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
                    .line_height(px(18.))
                    .text_color(theme::palette(cx).text_secondary)
                    .child(a11y_text::text(
                        &ElementId::from(self.element_id(pos, "note")),
                        "text",
                        text.clone(),
                    ));
                if let Some(link) = link {
                    let url = link.url.clone();
                    let open = self.open_link.clone();
                    let link = LinkButton::new(self.element_id(pos, "link"), link.label.clone())
                        .on_click(move |_, cx| open(&url, cx));
                    note = note.child(selected_as(format!("note-link-{}-{}", pos.0, pos.1), link));
                }
                vec![note.into_any_element()]
            }
        }
    }
}

/// A row with the item's label and description.
fn row(
    id: SharedString,
    label: &str,
    description: &Option<String>,
    control: impl IntoElement,
    off: bool,
) -> Row {
    let mut row = Row::new(id, label.to_owned())
        .control(control)
        .disabled(off);
    if let Some(description) = description {
        row = row.description(description.clone());
    }
    row
}

/// Wraps `element` so a test can find it by `selector`.
fn selected_as(selector: String, element: impl IntoElement) -> impl IntoElement {
    torchsnap_ui::layout::selectable(selector, element)
}

/// The control of the item at `pos`, findable by tests.
fn control(pos: Pos, element: impl IntoElement) -> impl IntoElement {
    selected_as(format!("control-{}-{}", pos.0, pos.1), element)
}

/// A line of small text under a row: why a draft was refused, what an
/// action or a load reported.
fn note_under(selector: String, owner: SharedString, text: String, color: Hsla) -> AnyElement {
    selected_as(selector, RowNote::new(ElementId::from(owner), text, color)).into_any_element()
}

/// A choice: segments for a few options, a select for more.
fn choice_control(
    id: SharedString,
    label: &str,
    options: &[ChoiceOption],
    selected: Option<String>,
    off: bool,
    write: impl Fn(&SharedString, &mut App) + 'static,
) -> AnyElement {
    let selected = selected.unwrap_or_default();
    if options.len() <= MAX_SEGMENTS {
        let segments = options
            .iter()
            .map(|option| SegmentOption::new(option.value.clone(), option.label.clone()))
            .collect();
        SegmentedControl::new(id, label.to_owned(), segments, selected)
            .disabled(off)
            .on_change(move |value, _, cx| write(value, cx))
            .into_any_element()
    } else {
        let listed = options
            .iter()
            .map(|option| SelectOption::new(option.value.clone(), option.label.clone()))
            .collect();
        Select::new(id, label.to_owned(), listed, Some(selected.into()))
            .width(CONTROL_WIDTH)
            .disabled(off)
            .on_change(move |value, _, cx| write(value, cx))
            .into_any_element()
    }
}

/// The accessors the view tests read.
#[cfg(test)]
impl PageView {}
