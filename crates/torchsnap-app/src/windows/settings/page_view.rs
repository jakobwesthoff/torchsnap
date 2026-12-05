// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SettingsPage` renderer (ADR 77, architecture section 8.4).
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
use std::time::Duration;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, ElementId, Entity,
    Focusable as _, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Task, WeakEntity, Window, div, px,
};
use serde_json::{Value, json};
use torchsnap_core::settings::page::{ActionStyle, ChoiceOption, Item, SettingsPage};
use torchsnap_core::wasm::manifest::GadgetId;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::{
    Button, ConfirmButton, SegmentOption, SegmentedControl, Select, SelectOption, Slider,
};
use torchsnap_ui::focus_ring::{Placement, focus_ring};
use torchsnap_ui::layout::SwitchRow;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::row_note::RowNote;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::text::text_field::{TextField, TextFieldEvent};
use torchsnap_ui::theme::{self, Theme};

use crate::app_state::AppState;
use crate::models::opener_jobs::OpenerJobs;
use crate::ports::PortError;
use crate::ports::gadgets::GadgetsPort;
pub use crate::ports::gadgets::StatsTree;

mod values;
mod view_item;

pub use view_item::bindings as view_bindings;

#[cfg(test)]
mod tests;

/// A label and its value, as the facts of a stats tree show them: what a
/// test scripts and reads back.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatLine {
    pub label: String,
    pub value: String,
}

/// The stats tree that shows `lines` as facts, one a row, as a host page
/// builds it.
#[cfg(any(test, feature = "test-support"))]
pub fn stats_tree(lines: &[StatLine]) -> StatsTree {
    use torchsnap_ui_kit::components::{Fact, FactValue, FactsLayout, facts};
    use torchsnap_ui_kit::text::Line;
    let facts_of = lines
        .iter()
        .map(|line| Fact {
            label: Line::sanitized(&line.label),
            value: FactValue::Text(Line::sanitized(&line.value)),
        })
        .collect();
    facts(facts_of, FactsLayout::Rows)
}

/// The owner of a stats tree: it only shows. Its markdown is parsed from
/// the source, and its links open nothing, since a settings page has no
/// session that could open one.
struct StatsOwner;

impl torchsnap_ui::primitive::TreeOwner<String> for StatsOwner {
    fn run(
        &self,
        _: &str,
        _: torchsnap_ui_kit::Slot,
        _: &torchsnap_ui_kit::Action<String>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn dismiss(&self, _: &str, _: &String, _: &mut Window, _: &mut App) {}

    fn actionable_state(&self, _: &str) -> torchsnap_ui::primitive::ActionableState {
        torchsnap_ui::primitive::ActionableState::default()
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    // A settings page loads no pictures for a stats tree, so each one it
    // holds stays away.
    fn image(
        &self,
        _: &str,
        _: &torchsnap_ui_kit::primitives::ImageSource,
    ) -> torchsnap_ui::primitive::Picture {
        torchsnap_ui::primitive::Picture::Failed
    }

    fn icon_image(&self, _: &torchsnap_ui_kit::Icon, _: f32) -> torchsnap_ui::primitive::Picture {
        torchsnap_ui::primitive::Picture::Failed
    }

    fn document(
        &self,
        _: &str,
        source: &torchsnap_ui_kit::text::Block,
    ) -> Option<std::sync::Arc<torchsnap_markdown::Document>> {
        Some(std::sync::Arc::new(torchsnap_markdown::parse(source)))
    }

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn pointed(&self, _: &str, _: gpui::Point<gpui::Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> torchsnap_ui::controls::time_label::Now {
        use torchsnap_ui::controls::time_label::TimeSource as _;
        torchsnap_ui::controls::time_label::SystemClock.now()
    }
}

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

/// How long a message an action returned stays fully visible.
pub const MESSAGE_SHOWN_DURATION: Duration = Duration::from_secs(6);

/// How long the message takes to fade out after that.
pub const MESSAGE_FADE_DURATION: Duration = Duration::from_millis(300);

/// The most options a choice shows as segments. More go into a select.
const MAX_SEGMENTS: usize = 4;

/// How much of a page shows while its source is not enabled.
const GREYED_OPACITY: f32 = 0.5;

/// The corner radius of a text field's frame, which its focus ring follows.
/// The width of the controls that have none of their own.
const CONTROL_WIDTH: f32 = 220.0;
const SLIDER_WIDTH: f32 = 260.0;

/// The caption of an action's button when its item sets none. The row
/// carries the action's own label, so the button names what pressing it
/// does.
const ACTION_CAPTION: &str = "Run";

/// What the button of an action says. The caption is also the name
/// assistive technology reads, since `Button` and `ConfirmButton` name
/// themselves by their label.
fn action_caption(button: Option<&str>) -> &str {
    button.unwrap_or(ACTION_CAPTION)
}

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

/// A text or number item's field and what is known about its draft.
struct Field {
    entity: Entity<TextField>,
    /// The text the field was last given from the stored value, or last
    /// had accepted. A field whose text differs holds a draft.
    synced: String,
    /// Why the draft was not written.
    problem: Option<String>,
}

#[derive(Default)]
struct StatsBlock {
    /// The tree of the last good load.
    tree: Option<Arc<StatsTree>>,
    error: Option<String>,
    loading: bool,
    /// A load was started at some point, so a page shown while its
    /// gadget is off loads once the gadget is on.
    requested: bool,
    task: Option<Task<()>>,
}

#[derive(Default)]
struct ActionState {
    running: bool,
    error: Option<String>,
    message: Option<Message>,
    task: Option<Task<()>>,
    fade: Option<Task<()>>,
}

struct Message {
    text: String,
    fading: bool,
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

    // =========================================================
    // Drafts
    // =========================================================

    fn item(&self, pos: Pos) -> Option<&Item> {
        self.page.sections.get(pos.0)?.items.get(pos.1)
    }

    /// Writes the draft of `pos` if it holds one that is valid. An
    /// invalid draft stays in the field with its note.
    fn commit_field(&mut self, pos: Pos, cx: &mut App) {
        let Some(item) = self.item(pos).cloned() else {
            return;
        };
        let Some(field) = self.fields.get_mut(&pos) else {
            return;
        };
        let draft = field.entity.read(cx).text().to_owned();
        if draft == field.synced && field.problem.is_none() {
            return;
        }
        let parsed = match &item {
            Item::Text { key, .. } => Ok((key, Value::String(draft.clone()))),
            Item::Number {
                key,
                min,
                max,
                integer,
                ..
            } => values::parse_number(&draft, *integer, *min, *max).map(|value| (key, value)),
            _ => return,
        };
        match parsed {
            Ok((key, value)) => {
                field.synced = draft;
                field.problem = None;
                self.source.set_value(key, value, cx);
            }
            Err(note) => field.problem = Some(note),
        }
    }

    fn commit_all(&mut self, cx: &mut App) {
        let positions: Vec<Pos> = self.fields.keys().copied().collect();
        for pos in positions {
            self.commit_field(pos, cx);
        }
    }

    fn on_field_event(&mut self, pos: Pos, event: TextFieldEvent, cx: &mut Context<Self>) {
        match event {
            TextFieldEvent::Submitted | TextFieldEvent::Blurred => self.commit_field(pos, cx),
            TextFieldEvent::Changed => {
                if let Some(field) = self.fields.get_mut(&pos) {
                    field.problem = None;
                }
            }
        }
        cx.notify();
    }

    /// Puts the stored value back into the field. Reports whether there
    /// was a draft or a note to throw away.
    fn restore_field(&mut self, pos: Pos, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = self.item(pos).cloned() else {
            return false;
        };
        let stored = stored_text(&*self.source, &item, cx);
        let Some(field) = self.fields.get_mut(&pos) else {
            return false;
        };
        let dirty = field.entity.read(cx).text() != field.synced || field.problem.is_some();
        field.synced = stored.clone();
        field.problem = None;
        field
            .entity
            .update(cx, |field, cx| field.set_text(&stored, window, cx));
        dirty
    }

    /// Shows a changed stored value in every field that holds no draft.
    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let positions: Vec<Pos> = self.fields.keys().copied().collect();
        for pos in positions {
            let Some(item) = self.item(pos).cloned() else {
                continue;
            };
            let stored = stored_text(&*self.source, &item, cx);
            let Some(field) = self.fields.get_mut(&pos) else {
                continue;
            };
            let holds_draft = field.entity.read(cx).text() != field.synced;
            if holds_draft || stored == field.synced {
                continue;
            }
            field.synced = stored.clone();
            field.problem = None;
            field
                .entity
                .update(cx, |field, cx| field.set_text(&stored, window, cx));
        }
    }

    // =========================================================
    // Stats and actions
    // =========================================================

    fn load_stats(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let Some(Item::Stats { source, .. }) = self.item(pos) else {
            return;
        };
        let loading = self.source.stats(&source.clone(), cx);
        let block = self.stats.entry(pos).or_default();
        block.loading = true;
        block.requested = true;
        // A load that is still running is replaced and so dropped: the
        // newest answer is the one that shows.
        block.task = Some(cx.spawn(async move |this, cx| {
            let result = loading.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.stats_loaded(pos, result, cx)),
            );
        }));
        cx.notify();
    }

    fn stats_loaded(
        &mut self,
        pos: Pos,
        result: Result<StatsTree, PortError>,
        cx: &mut Context<Self>,
    ) {
        let block = self.stats.entry(pos).or_default();
        block.loading = false;
        block.task = None;
        match result {
            Ok(tree) => {
                block.tree = Some(Arc::new(tree));
                block.error = None;
            }
            // The tree of the last good load stays above the failure.
            Err(error) => block.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn stats_positions(&self) -> Vec<Pos> {
        let mut positions = Vec::new();
        for (s, section) in self.page.sections.iter().enumerate() {
            for (i, item) in section.items.iter().enumerate() {
                if matches!(item, Item::Stats { .. }) {
                    positions.push((s, i));
                }
            }
        }
        positions
    }

    /// Starts the first load of every stats block that never had one. A
    /// disabled gadget cannot answer, so its blocks wait until it is on.
    fn load_missing_stats(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            return;
        }
        for pos in self.stats_positions() {
            if !self.stats.get(&pos).is_some_and(|block| block.requested) {
                self.load_stats(pos, cx);
            }
        }
    }

    fn reload_stats(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            return;
        }
        for pos in self.stats_positions() {
            self.load_stats(pos, cx);
        }
    }

    fn run_action(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let Some(Item::Action { action, .. }) = self.item(pos) else {
            return;
        };
        if self.actions.get(&pos).is_some_and(|state| state.running) {
            return;
        }
        let running = self.source.run(&action.clone(), cx);
        let state = self.actions.entry(pos).or_default();
        state.running = true;
        state.error = None;
        state.message = None;
        state.fade = None;
        state.task = Some(cx.spawn(async move |this, cx| {
            let result = running.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.action_finished(pos, result, cx)),
            );
        }));
        cx.notify();
    }

    fn action_finished(
        &mut self,
        pos: Pos,
        result: Result<ActionOutcome, PortError>,
        cx: &mut Context<Self>,
    ) {
        let state = self.actions.entry(pos).or_default();
        state.running = false;
        state.task = None;
        match result {
            Ok(ActionOutcome {
                message: Some(text),
            }) => {
                state.message = Some(Message {
                    text,
                    fading: false,
                });
                self.fade_message_later(pos, cx);
            }
            Ok(ActionOutcome { message: None }) => {}
            Err(error) => state.error = Some(error.to_string()),
        }
        // What an action changed shows in the stats whether it worked or
        // failed halfway.
        self.reload_stats(cx);
        cx.notify();
    }

    fn fade_message_later(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let fade = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE_SHOWN_DURATION).await;
            let fading = this
                .update(cx, |this, cx| {
                    let reduce_motion = Theme::of(cx).reduce_motion;
                    let state = this.actions.entry(pos).or_default();
                    if reduce_motion {
                        state.message = None;
                    } else if let Some(message) = &mut state.message {
                        message.fading = true;
                    }
                    cx.notify();
                    !reduce_motion
                })
                .unwrap_or(false);
            if !fading {
                return;
            }
            cx.background_executor().timer(MESSAGE_FADE_DURATION).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.actions.entry(pos).or_default().message = None;
                cx.notify();
            }));
        });
        self.actions.entry(pos).or_default().fade = Some(fade);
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

/// The text a text or number item's field starts from and returns to.
fn stored_text(source: &dyn PageSource, item: &Item, cx: &App) -> String {
    match item {
        Item::Text { key, .. } => values::read_text(effective(source, key, is_string, cx).as_ref()),
        Item::Number { key, .. } => {
            values::read_number_text(effective(source, key, is_number, cx).as_ref())
        }
        _ => String::new(),
    }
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
                if field.entity.read(cx).is_disabled() != off {
                    field
                        .entity
                        .update(cx, |field, cx| field.set_disabled(off, cx));
                }
                let framed = self.field_frame(pos, field, off, weak, cx);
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
                        cx,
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
                    elements.push(self.message_note(pos, message, palette.text_secondary, cx));
                }
                elements
            }

            Item::Note { text, link } => {
                let mut note = v_flex()
                    .items_start()
                    .gap(px(4.))
                    .px(px(16.))
                    .py(px(12.))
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
                    let button = Button::new(self.element_id(pos, "link"), link.label.clone())
                        .kind(ButtonKind::Quiet)
                        .small()
                        .on_click(move |_, cx| open(&url, cx));
                    note = note.child(selected_as(
                        format!("note-link-{}-{}", pos.0, pos.1),
                        button,
                    ));
                }
                vec![note.into_any_element()]
            }
        }
    }

    /// The frame a text field has no look for itself: border, fill and
    /// the Escape key that gives the stored value back.
    fn field_frame(
        &self,
        pos: Pos,
        field: &Field,
        off: bool,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let palette = theme::palette(cx);
        let border = if field.problem.is_some() {
            palette.danger
        } else {
            palette.border_input
        };
        // The focus ring follows the frame's corners.
        let frame_radius = torchsnap_ui::theme::metrics(cx).radius_md;
        let mut frame = div()
            .debug_selector(|| "settings-field-frame".into())
            .w(px(CONTROL_WIDTH))
            .h(px(28.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(frame_radius)
            .border_1()
            .border_color(border)
            .bg(palette.surface)
            .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
            .text_color(palette.text);
        if !off {
            frame = frame.on_key_down(move |event, window, cx| {
                if event.keystroke.key != "escape" {
                    return;
                }
                let restored = weak
                    .update(cx, |this, cx| {
                        let restored = this.restore_field(pos, window, cx);
                        cx.notify();
                        restored
                    })
                    .unwrap_or(false);
                // An Escape with nothing to give back is the window's.
                if restored {
                    cx.stop_propagation();
                }
            });
        }
        // A disabled field keeps focus when it was focused as it became
        // disabled, but it takes no keys, so it shows no ring.
        let ring = (!off).then(|| {
            focus_ring(
                &field.entity.focus_handle(cx),
                f32::from(frame_radius),
                Placement::bordered(1.),
                cx,
            )
        });
        frame
            .child(field.entity.clone())
            .children(ring)
            .into_any_element()
    }

    fn stats_elements(
        &self,
        pos: Pos,
        label: Option<&str>,
        refresh: bool,
        enabled: bool,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let default = StatsBlock::default();
        let block = self.stats.get(&pos).unwrap_or(&default);
        let mut elements = Vec::new();

        if label.is_some() || refresh {
            let mut header = Row::new(
                self.element_id(pos, "stats"),
                label.unwrap_or("Statistics").to_owned(),
            );
            if refresh {
                let button = Button::new(self.element_id(pos, "refresh"), "Refresh")
                    .kind(ButtonKind::Outline)
                    .small()
                    .disabled(block.loading || !enabled)
                    .on_click(move |_, cx| {
                        torchsnap_ui::released::ignore_released(
                            weak.update(cx, |this, cx| this.load_stats(pos, cx)),
                        );
                    });
                header =
                    header.control(selected_as(format!("refresh-{}-{}", pos.0, pos.1), button));
            }
            elements.push(header.into_any_element());
        }
        if let Some(tree) = &block.tree {
            let root = format!("stats:{}:{}", pos.0, pos.1);
            elements.push(
                selected_as(
                    format!("stats-{}-{}", pos.0, pos.1),
                    torchsnap_ui::primitive::TreeElement::new(
                        root,
                        Arc::clone(tree),
                        Rc::new(StatsOwner) as Rc<dyn torchsnap_ui::primitive::TreeOwner<String>>,
                    ),
                )
                .into_any_element(),
            );
        }
        if let Some(error) = &block.error {
            elements.push(note_under(
                format!("stats-error-{}-{}", pos.0, pos.1),
                self.element_id(pos, "stats-error"),
                error.clone(),
                theme::palette(cx).danger_text,
            ));
        }
        elements
    }

    fn action_button(
        &self,
        pos: Pos,
        style: ActionStyle,
        button: Option<&str>,
        confirm: Option<&str>,
        off: bool,
        weak: WeakEntity<Self>,
    ) -> AnyElement {
        let caption = action_caption(button).to_owned();
        let id = self.element_id(pos, "action");
        let run = move |_: &mut Window, cx: &mut App| {
            torchsnap_ui::released::ignore_released(
                weak.update(cx, |this, cx| this.run_action(pos, cx)),
            );
        };
        match confirm {
            // The question the item asks is the label of the button that
            // confirms, since the control has no line of text of its own.
            Some(question) => ConfirmButton::new(id, caption, question.to_owned(), "Cancel")
                .small()
                .disabled(off)
                .on_confirm(run)
                .into_any_element(),
            None => Button::new(id, caption)
                .kind(match style {
                    ActionStyle::Normal => ButtonKind::Outline,
                    ActionStyle::Destructive => ButtonKind::Filled(Scale::Danger),
                })
                .small()
                .disabled(off)
                .on_click(run)
                .into_any_element(),
        }
    }

    fn message_note(&self, pos: Pos, message: &Message, color: Hsla, cx: &App) -> AnyElement {
        let note = div()
            .px(px(16.))
            .pb(px(10.))
            .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
            .text_color(color)
            .child(a11y_text::text(
                &ElementId::from(self.element_id(pos, "message")),
                "text",
                message.text.clone(),
            ));
        let selector = format!("action-message-{}-{}", pos.0, pos.1);
        let note = if message.fading {
            note.with_animation(
                self.element_id(pos, "fade"),
                Animation::new(MESSAGE_FADE_DURATION),
                |note, progress| note.opacity(1.0 - progress),
            )
            .into_any_element()
        } else {
            note.into_any_element()
        };
        selected_as(selector, note).into_any_element()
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
impl PageView {
    pub(crate) fn field(&self, pos: Pos) -> Entity<TextField> {
        self.fields[&pos].entity.clone()
    }

    pub(crate) fn problem(&self, pos: Pos) -> Option<String> {
        self.fields.get(&pos)?.problem.clone()
    }

    #[cfg(test)]
    pub(crate) fn stat_tree(&self, pos: Pos) -> Option<Arc<StatsTree>> {
        self.stats.get(&pos)?.tree.clone()
    }

    /// The facts the stats block at `pos` shows: its texts in tree order,
    /// a label and then its value.
    #[cfg(test)]
    pub(crate) fn stat_rows(&self, pos: Pos) -> Vec<StatLine> {
        let Some(tree) = self.stat_tree(pos) else {
            return Vec::new();
        };
        let mut texts = Vec::new();
        tree.walk(&mut |node| {
            if let torchsnap_ui_kit::Primitive::Text(text) = node {
                texts.push(text.text.as_str().to_owned());
            }
        });
        texts
            .chunks(2)
            .map(|pair| StatLine {
                label: pair[0].clone(),
                value: pair.get(1).cloned().unwrap_or_default(),
            })
            .collect()
    }

    pub(crate) fn stats_error(&self, pos: Pos) -> Option<String> {
        self.stats.get(&pos)?.error.clone()
    }

    pub(crate) fn is_loading(&self, pos: Pos) -> bool {
        self.stats.get(&pos).is_some_and(|block| block.loading)
    }

    pub(crate) fn action_error(&self, pos: Pos) -> Option<String> {
        self.actions.get(&pos)?.error.clone()
    }

    pub(crate) fn action_message(&self, pos: Pos) -> Option<String> {
        Some(self.actions.get(&pos)?.message.as_ref()?.text.clone())
    }
}
