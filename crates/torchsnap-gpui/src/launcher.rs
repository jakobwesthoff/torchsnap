// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher view: search row, result list, footer and mascot on one
//! card, the card in a transparent window with room for its shadow and the
//! mascot.
//!
//! Behaviour follows the React launcher (`src/launcher/Launcher.tsx` and
//! its hooks); the measurements follow its Tailwind classes, noted next to
//! each block.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, BoxShadow, Context, Entity, FocusHandle, Focusable, FontWeight,
    HighlightStyle, ImageSource, KeyBinding, KeyContext, MouseButton, ScrollEvent, SharedString,
    StyledText, Subscription, Task, Window, actions, div, img, point, prelude::*, px, rgba, size,
    svg,
};

use torchsnap_core::control::snapshot::{LauncherSnapshot, SnapshotEntry};

use crate::backend::{
    ActionSlot, EntryIcon, PostAction, SearchHandle, SearchMessage, SourcedEntry,
};
use crate::icons::{self, IconCache, IconState};
use crate::mascot;
use crate::results::{ListState, PAGE_SIZE, ResultSet};
use crate::search_input::{SearchInput, SearchInputEvent};
use crate::shell;
use crate::slots::{self, FooterState, KeyCombo};
use crate::theme::{self, Palette};

// =========================================================
// Geometry (analysis section 4.3, `src/launcher/layout.ts`)
// =========================================================

/// `w-[680px]`.
pub const CARD_WIDTH: f32 = 680.0;
/// Room beside and below the card for its shadow.
const SHADOW_PADDING: f32 = 64.0;
pub const WINDOW_WIDTH: f32 = CARD_WIDTH + 2.0 * SHADOW_PADDING;
/// Headroom above the card for the 192 px mascot whose feet reach 10.1 px
/// into the card.
pub const CARD_TOP_OFFSET: f32 = 192.0 - 10.1;
/// `px-5 py-4` around an 18/28 input.
const SEARCH_ROW_HEIGHT: f32 = 16.0 + 28.0 + 16.0;
/// `py-2.5` around a 36 px icon box.
const ROW_HEIGHT: f32 = 10.0 + 36.0 + 10.0;
/// `border-t py-2.5` around 20 px key caps.
const FOOTER_HEIGHT: f32 = 1.0 + 10.0 + 20.0 + 10.0;
const ICON_BOX: f32 = 36.0;

/// The icon cache holds about four screens of rows.
const ICON_CACHE_CAPACITY: usize = 4 * PAGE_SIZE;

// =========================================================
// Actions and key bindings (`useKeyboardNavigation.ts`, `actionSlots.ts`)
// =========================================================

actions!(
    launcher,
    [
        SelectNext,
        SelectPrevious,
        PageDown,
        PageUp,
        RunPrimary,
        RunSecondary,
        RunCopy,
        RunReveal,
        RunDelete,
        RunOpenSettings,
        Cancel,
        TrapTab,
    ]
);

const LAUNCHER_CONTEXT: &str = "Launcher";

/// Binds the launcher's keys. Slot keys other than Enter require the
/// selected entry to fill the slot (its context key), so an empty slot
/// leaves its key to the search input.
pub fn bind_keys(cx: &mut App) {
    crate::search_input::bind_keys(cx);
    let ctx = Some(LAUNCHER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("up", SelectPrevious, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("enter", RunPrimary, ctx),
        KeyBinding::new(
            "cmd-enter",
            RunSecondary,
            Some("Launcher && slot_secondary"),
        ),
        KeyBinding::new("cmd-c", RunCopy, Some("Launcher && slot_copy")),
        KeyBinding::new("cmd-shift-r", RunReveal, Some("Launcher && slot_reveal")),
        KeyBinding::new("cmd-backspace", RunDelete, Some("Launcher && slot_delete")),
        KeyBinding::new(
            "cmd-,",
            RunOpenSettings,
            Some("Launcher && slot_open_settings"),
        ),
        KeyBinding::new("escape", Cancel, ctx),
        // Focus trap: Tab does nothing, so focus never leaves the input.
        KeyBinding::new("tab", TrapTab, ctx),
        KeyBinding::new("shift-tab", TrapTab, ctx),
    ]);
}

// =========================================================
// State
// =========================================================

/// The running search: dropping it drops the pump (stale batches never
/// apply) and the backend handle (the backend stops working on it).
struct ActiveSearch {
    _pump: Task<()>,
    _handle: SearchHandle,
}

pub struct Launcher {
    focus_handle: FocusHandle,
    input: Entity<SearchInput>,
    /// The text the current search runs for.
    query: String,
    results: ResultSet,
    list: ListState,
    /// A search was started and its `Done` has not arrived.
    searching: bool,
    search: Option<ActiveSearch>,
    /// `<title> failed: <message>` of the last failed action (ADR 0062).
    action_error: Option<String>,
    icons: IconCache,
    /// Last height asked of the window, to resize only on change.
    requested_height: Option<f32>,
    /// A frame was rendered since the last show. The control channel's
    /// `contentVisible` waits for it.
    rendered_since_show: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| SearchInput::new("Type to search", window, cx));

        let input_changed = cx.subscribe(&input, |this, input, _: &SearchInputEvent, cx| {
            let text = input.read(cx).text().to_string();
            if text != this.query {
                this.start_search(text, cx);
            }
        });

        // Focus loss hides the launcher, like `tauri://blur` does.
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                cx.defer(shell::dismiss);
            }
        });

        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            theme::set_appearance(window.appearance(), cx);
        });

        // Any key other than a bare modifier clears the footer error. The
        // observer runs after dispatch, so the key that starts a failing
        // action clears the old error before the new one arrives.
        let keystrokes = cx.observe_keystrokes(|this, _, _, cx| {
            if this.action_error.take().is_some() {
                cx.notify();
            }
        });

        window.focus(&input.focus_handle(cx), cx);

        Self {
            focus_handle: cx.focus_handle(),
            input,
            query: String::new(),
            results: ResultSet::default(),
            list: ListState::default(),
            searching: false,
            search: None,
            action_error: None,
            icons: IconCache::new(ICON_CACHE_CAPACITY),
            requested_height: None,
            rendered_since_show: false,
            _subscriptions: vec![input_changed, activation, appearance, keystrokes],
        }
    }

    // ---- show and hide ----

    /// Runs before the window is ordered front: focus the input.
    pub fn prepare_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rendered_since_show = false;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// The reset on dismiss: query, selection and error. The query is set
    /// through the input, which starts the (empty) search.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.clear(window, cx));
        self.start_search(String::new(), cx);
        self.action_error = None;
        cx.notify();
    }

    /// Sets the query as if typed (control channel `query`).
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_text(text, window, cx));
    }

    /// The control channel's view of the launcher, in the Tauri
    /// frontend's terms (`src/launcher/snapshot.ts`). Gadget views do not
    /// exist here, so their fields stay empty.
    pub fn snapshot(&self, visible: bool, window: &Window, cx: &App) -> LauncherSnapshot {
        let results: Vec<SnapshotEntry> = self
            .results
            .entries()
            .iter()
            .map(|entry| SnapshotEntry {
                source: entry.source.clone(),
                id: entry.id.clone(),
                title: entry.title.clone(),
                subtitle: entry.subtitle.clone(),
            })
            .collect();
        let selected = self.list.selected();
        LauncherSnapshot {
            query: self.input.read(cx).text().to_string(),
            searching: self.searching,
            selected_index: (selected < results.len()).then_some(selected),
            results,
            inline_view: None,
            inline_view_selected: false,
            gadget_view: None,
            content_visible: visible && self.rendered_since_show,
            input_focused: visible
                && window.is_window_active()
                && self.input.focus_handle(cx).is_focused(window),
        }
    }

    // ---- search ----

    fn start_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query.clone();
        self.list.reset();
        self.action_error = None;
        self.searching = true;
        // An empty query clears at once. Otherwise the old rows stay until
        // the new search's first batch replaces them, so typing does not
        // flash an empty card.
        if query.is_empty() {
            self.results.clear();
        }

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<SearchMessage>();
        let handle = shell::shell(cx).backend.search(
            query,
            Box::new(move |message| {
                // A send error means the search was superseded.
                sender.unbounded_send(message).ok();
            }),
        );
        let pump = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            let mut first = true;
            while let Some(message) = receiver.next().await {
                let fresh = std::mem::take(&mut first);
                let applied = this.update(cx, |this, cx| {
                    this.apply_message(message, fresh);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        self.search = Some(ActiveSearch {
            _pump: pump,
            _handle: handle,
        });
        cx.notify();
    }

    /// Applies one message of the current search. `fresh` marks the first
    /// one, which replaces the previous query's rows.
    fn apply_message(&mut self, message: SearchMessage, fresh: bool) {
        match message {
            SearchMessage::Results { source, entries } => {
                if fresh {
                    self.results.clear();
                }
                let previous = self.selected_entry().cloned();
                self.results.apply_batch(source, entries);
                self.list
                    .keep_entry_after_merge(previous.as_ref(), self.results.entries());
            }
            SearchMessage::Done => self.searching = false,
        }
    }

    fn selected_entry(&self) -> Option<&SourcedEntry> {
        self.results.entries().get(self.list.selected())
    }

    // ---- keys ----

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-1, cx);
    }

    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(PAGE_SIZE as isize, cx);
    }

    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-(PAGE_SIZE as isize), cx);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.list.move_by(delta, self.results.len());
        cx.notify();
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            cx.defer(shell::dismiss);
        } else {
            self.input.update(cx, |input, cx| input.clear(window, cx));
        }
    }

    fn trap_tab(&mut self, _: &TrapTab, _: &mut Window, _: &mut Context<Self>) {}

    // ---- running actions ----

    fn run_slot(&mut self, slot: ActionSlot, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        self.run_entry(entry.clone(), slot, cx);
    }

    /// Runs `slot` of `entry` on the background executor. Dismiss hides the
    /// launcher; a failure shows in the footer.
    fn run_entry(&mut self, entry: SourcedEntry, slot: ActionSlot, cx: &mut Context<Self>) {
        if !entry.actions.iter().any(|action| action.slot == slot) {
            return;
        }
        self.action_error = None;
        let backend = shell::shell(cx).backend.clone();
        cx.spawn(async move |this, cx| {
            let (source, id) = (entry.source.clone(), entry.id.clone());
            let outcome = cx
                .background_spawn(async move { backend.execute(&source, &id, slot) })
                .await;
            match outcome {
                Ok(PostAction::Dismiss) => cx.update(shell::dismiss),
                Ok(PostAction::KeepOpen) => {}
                Ok(PostAction::Quit) => cx.update(|cx| cx.quit()),
                Err(message) => {
                    this.update(cx, |this, cx| {
                        this.action_error = Some(format!("{} failed: {message}", entry.title));
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    // ---- mouse ----

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A positive y scrolls the content down, which moves the window of
        // rows up the list.
        let delta = event.delta.pixel_delta(px(ROW_HEIGHT)).y;
        if self.list.wheel(-f32::from(delta), self.results.len()) {
            cx.notify();
        }
    }

    // ---- layout ----

    fn footer_state(&self) -> FooterState {
        self.selected_entry()
            .map(|entry| FooterState::for_entry(&entry.actions, &entry.title))
            .unwrap_or_default()
    }

    fn has_footer(&self) -> bool {
        self.action_error.is_some() || !self.footer_state().is_empty()
    }

    fn card_height(&self) -> f32 {
        if self.results.is_empty() {
            return SEARCH_ROW_HEIGHT;
        }
        let rows = self.list.visible(self.results.len()).len() as f32;
        let footer = if self.has_footer() {
            FOOTER_HEIGHT
        } else {
            0.0
        };
        SEARCH_ROW_HEIGHT + 1.0 + rows * ROW_HEIGHT + footer
    }

    /// The window holds the mascot headroom, the card and the shadow pad.
    pub fn window_height(&self, _: &App) -> f32 {
        CARD_TOP_OFFSET + self.card_height() + SHADOW_PADDING
    }

    fn key_context(&self) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(LAUNCHER_CONTEXT);
        if let Some(entry) = self.selected_entry() {
            for action in &entry.actions {
                context.add(slots::slot_context_key(action.slot));
            }
        }
        context
    }
}

// =========================================================
// Rendering
// =========================================================

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        if shell::is_visible(cx) {
            self.rendered_since_show = true;
        }

        let height = self.window_height(cx);
        if self.requested_height != Some(height) {
            self.requested_height = Some(height);
            window.resize(size(px(WINDOW_WIDTH), px(height)));
        }

        let mascot = shell::shell(cx).mascot.clone();
        let mascot_placement = mascot
            .as_ref()
            .map(|prepared| mascot::place(prepared.mode, prepared.info.as_ref(), CARD_WIDTH));

        let search_row =
            self.render_search_row(&palette, mascot_placement.and_then(|p| p.anchor_from_right));
        let content = (!self.results.is_empty()).then(|| self.render_content(&palette, window, cx));

        let card = div()
            .id("card")
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .bg(palette.surface)
            .shadow(card_shadow(&palette))
            .overflow_hidden()
            // Clicks inside the card never reach the dismiss handler.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(search_row)
            .children(content);

        let mascot_element = mascot.zip(mascot_placement).map(|(prepared, placement)| {
            div()
                .absolute()
                .left(px(placement.left))
                .top(px(placement.top))
                .size(px(placement.size))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(img(ImageSource::Render(prepared.image)).size_full())
        });

        div()
            .id("launcher-window")
            .key_context(self.key_context())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::trap_tab))
            .on_action(
                cx.listener(|this, _: &RunPrimary, _, cx| this.run_slot(ActionSlot::Primary, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RunSecondary, _, cx| {
                    this.run_slot(ActionSlot::Secondary, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &RunCopy, _, cx| this.run_slot(ActionSlot::Copy, cx)))
            .on_action(
                cx.listener(|this, _: &RunReveal, _, cx| this.run_slot(ActionSlot::Reveal, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RunDelete, _, cx| this.run_slot(ActionSlot::Delete, cx)),
            )
            .on_action(cx.listener(|this, _: &RunOpenSettings, _, cx| {
                this.run_slot(ActionSlot::OpenSettings, cx)
            }))
            // A click on the transparent area around the card dismisses.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.defer(shell::dismiss))
            .size_full()
            .font_family(crate::FONT_FAMILY)
            .text_color(palette.text_primary)
            .child(
                div()
                    .absolute()
                    .top(px(CARD_TOP_OFFSET))
                    .left(px(SHADOW_PADDING))
                    .w(px(CARD_WIDTH))
                    .child(card)
                    .children(mascot_element),
            )
    }
}

impl Launcher {
    /// `flex items-center gap-3 px-5 py-4`: magnifier, input, Escape pill.
    fn render_search_row(
        &self,
        palette: &Palette,
        anchor_from_right: Option<f32>,
    ) -> impl IntoElement + use<> {
        // In sidekick mode the pill centres under the mascot's anchor: half
        // the pill's width (about 15.2) plus the row's 20 px padding.
        let pill_margin = anchor_from_right.map(|anchor| (anchor - 35.2).max(0.0));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .py(px(16.))
            .child(
                svg()
                    .path("heroicons/magnifying-glass.svg")
                    .size(px(20.))
                    .flex_none()
                    .text_color(palette.accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(18.))
                    .line_height(px(28.))
                    .text_color(palette.text_primary)
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .when_some(pill_margin, |pill, margin| pill.mr(px(margin)))
                    .child(key_pill(&["Esc"], palette)),
            )
    }

    /// Divider, the visible rows, the footer.
    fn render_content(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let count = self.results.len();
        let visible: Range<usize> = self.list.visible(count);
        let selected = self.list.selected();
        let scale = window.scale_factor();

        let rows: Vec<AnyElement> = visible
            .clone()
            .map(|index| {
                let entry = self.results.entries()[index].clone();
                let icon = self.render_icon(entry.icon.as_ref(), palette, scale, cx);
                render_row(index, &entry, index == selected, icon, palette, cx)
            })
            .collect();

        let footer = match &self.action_error {
            Some(error) => Some(render_error_footer(error, palette).into_any_element()),
            None => {
                let state = self.footer_state();
                (!state.is_empty()).then(|| render_footer(&state, palette).into_any_element())
            }
        };

        div()
            .flex()
            .flex_col()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                div()
                    .id("results")
                    .flex()
                    .flex_col()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .children(rows),
            )
            .children(footer)
    }

    /// The 36 px icon box of a row (`ResultRow.tsx` `EntryIconView`).
    fn render_icon(
        &mut self,
        icon: Option<&EntryIcon>,
        palette: &Palette,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hero = |name: &str, color| {
            let path = icons::hero_icon_path(&shell::shell(cx).hero_icons, name);
            svg()
                .path(path)
                .size(px(28.))
                .text_color(color)
                .into_any_element()
        };
        let inner = match icon {
            None => hero("command-line", palette.text_muted),
            Some(EntryIcon::HeroIcon(name)) => hero(name, palette.text_secondary),
            Some(EntryIcon::Emoji(emoji)) => div()
                .text_size(px(24.))
                .line_height(px(24.))
                .child(SharedString::from(emoji.clone()))
                .into_any_element(),
            Some(asset @ EntryIcon::AssetIcon(_)) => match self.icons.get(asset) {
                Some(IconState::Ready(image)) => img(ImageSource::Render(image.clone()))
                    .size(px(ICON_BOX))
                    .into_any_element(),
                Some(IconState::Failed) => hero("command-line", palette.text_muted),
                Some(IconState::Loading) => div().into_any_element(),
                None => {
                    self.load_icon(asset.clone(), (ICON_BOX * scale).round() as u32, cx);
                    div().into_any_element()
                }
            },
        };
        div()
            .size(px(ICON_BOX))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(inner)
            .into_any_element()
    }

    fn load_icon(&mut self, icon: EntryIcon, pixel_size: u32, cx: &mut Context<Self>) {
        self.icons.mark_loading(icon.clone());
        let backend = shell::shell(cx).backend.clone();
        cx.spawn(async move |_, cx| {
            let request = icon.clone();
            let image = cx
                .background_spawn(async move {
                    backend
                        .icon_bytes(&request)
                        .and_then(|bytes| icons::decode_icon(&bytes, pixel_size))
                        .map(Arc::new)
                })
                .await;
            // The icon cache drops evicted textures from the atlas, which
            // needs the window. Updating through the window handle updates
            // the launcher view too; with `close` hiding it may be a newer
            // launcher than the one that asked, and its cache ignores the
            // stray result.
            cx.update(|cx| {
                if let Some(handle) = shell::launcher_window(cx) {
                    handle
                        .update(cx, |launcher, window, cx| {
                            launcher.icons.finish(icon, image, window, cx);
                            cx.notify();
                        })
                        .ok();
                }
            });
        })
        .detach();
    }
}

/// The card's four shadow layers (`CARD_SHADOW` in `layout.ts`), listed in
/// CSS order: the first paints on top.
fn card_shadow(palette: &Palette) -> Vec<BoxShadow> {
    let mut layers = vec![
        BoxShadow::new(px(0.), px(0.), palette.border).spread_radius(px(1.)),
        BoxShadow {
            color: rgba(0xffffff0f).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        },
        BoxShadow::new(px(0.), px(4.), rgba(0x0000001f).into()).blur_radius(px(16.)),
        BoxShadow::new(px(0.), px(16.), rgba(0x00000029).into()).blur_radius(px(48.)),
    ];
    // GPUI paints the list in order, so the bottom layer goes first.
    layers.reverse();
    layers
}

/// One result row (`ResultRow.tsx`): `flex items-center gap-3 pl-3 pr-5
/// py-2.5`, a 2 px left border that turns accent when selected.
fn render_row(
    index: usize,
    entry: &SourcedEntry,
    selected: bool,
    icon: AnyElement,
    palette: &Palette,
    cx: &mut Context<Launcher>,
) -> AnyElement {
    let highlight = HighlightStyle {
        color: Some(palette.accent),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let title = StyledText::new(SharedString::from(entry.title.clone())).with_highlights(
        highlight_ranges(&entry.title, &entry.title_positions, highlight),
    );
    let subtitle = entry.subtitle.as_ref().map(|subtitle| {
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.text_muted)
            .truncate()
            .child(
                StyledText::new(SharedString::from(subtitle.clone())).with_highlights(
                    highlight_ranges(subtitle, &entry.subtitle_positions, highlight),
                ),
            )
    });

    let clicked = entry.clone();
    div()
        .id(("row", index))
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(12.))
        .pr(px(20.))
        .py(px(10.))
        .border_l(px(2.))
        .border_color(if selected {
            palette.accent
        } else {
            gpui::transparent_black()
        })
        .when(selected, |row| row.bg(palette.selection))
        // Hover selects only after the mouse moved: GPUI reports no hover
        // between a key press and the next mouse move, and this listener
        // only runs for moves over the row.
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if this.list.selected() != index {
                this.list.select(index, this.results.len());
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.run_entry(clicked.clone(), ActionSlot::Primary, cx);
        }))
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(palette.text_primary)
                        .truncate()
                        .child(title),
                )
                .children(subtitle),
        )
        .into_any_element()
}

/// `border-t px-5 py-2.5`: primary hint left, the other hints right.
fn render_footer(state: &FooterState, palette: &Palette) -> impl IntoElement {
    let hint = |combo: &KeyCombo, label: &str| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.text_muted)
            .child(key_pill(&combo.caps(), palette))
            .child(SharedString::from(label.to_owned()))
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .children(
            state
                .primary
                .as_ref()
                .map(|primary| hint(&primary.combo, &primary.label)),
        )
        .when(state.primary.is_none(), |footer| footer.child(div()))
        .child(
            div().flex().items_center().gap(px(16.)).children(
                state
                    .hints
                    .iter()
                    .map(|item| hint(&item.combo, &item.label)),
            ),
        )
}

/// One red line in place of the hints, cut to the footer's width.
fn render_error_footer(error: &str, palette: &Palette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .text_size(px(12.))
        .line_height(px(20.))
        .text_color(palette.error)
        .child(
            svg()
                .path("heroicons/exclamation-triangle.svg")
                .size(px(16.))
                .flex_none()
                .text_color(palette.error),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(error.to_owned())),
        )
}

/// Key caps side by side (`KeyBindingPill.tsx`, `KeyCap.tsx`): `h-5 min-w-5
/// px-1 rounded border bg-surface-inset font-mono text-[11px]`.
fn key_pill(caps: &[&'static str], palette: &Palette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .children(caps.iter().map(|cap| {
            div()
                .h(px(20.))
                .min_w(px(20.))
                .px(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(palette.border)
                .bg(palette.surface_inset)
                .shadow(vec![BoxShadow::new(px(0.), px(1.), palette.border)])
                .font_family(crate::MONO_FONT_FAMILY)
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .child(SharedString::from(*cap))
        }))
}

/// Turns matched char positions into the sorted, merged byte ranges
/// `StyledText::with_highlights` expects. Positions past the end are
/// ignored.
pub fn highlight_ranges(
    text: &str,
    char_positions: &[usize],
    style: HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut positions = char_positions.to_vec();
    positions.sort_unstable();
    positions.dedup();
    let byte_offsets: Vec<usize> = text.char_indices().map(|(offset, _)| offset).collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for position in positions {
        let Some(&start) = byte_offsets.get(position) else {
            continue;
        };
        let end = byte_offsets
            .get(position + 1)
            .copied()
            .unwrap_or(text.len());
        match ranges.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => ranges.push(start..end),
        }
    }
    ranges.into_iter().map(|range| (range, style)).collect()
}
