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
    HighlightStyle, ImageSource, KeyContext, MouseButton, ScrollEvent, SharedString, StyledText,
    Subscription, Task, Window, div, img, point, prelude::*, px, rgba, size, svg,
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

mod actions;

pub use actions::bind_keys;
use actions::*;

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
    /// A frame was drawn since the last `prepare_show`. The control
    /// channel's `contentVisible` waits for it.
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

        // The window's height and the visible rows' icons follow the
        // content. Every change of results, selection or footer ends in a
        // notify, and GPUI hands a notify outside a draw to observers, so
        // this one subscription keeps both in step without a call at each
        // mutation, and render only reads.
        let content_changed = cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
            this.sync_window_height(window);
            this.request_visible_icons(window, cx);
        });

        window.focus(&input.focus_handle(cx), cx);

        let mut launcher = Self {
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
            _subscriptions: vec![
                input_changed,
                activation,
                appearance,
                keystrokes,
                content_changed,
            ],
        };
        // No notify precedes the window's first frame.
        launcher.sync_window_height(window);
        launcher
    }

    // ---- show and hide ----

    /// Runs before the window is ordered front: focus the input and size
    /// the window for what the launcher holds, which an `order-out` hide
    /// keeps.
    pub fn prepare_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rendered_since_show = false;
        // GPUI runs next-frame callbacks at the start of the next frame
        // request and draws that frame in the same main-thread turn, and
        // the notify below makes sure it draws. The control channel answers
        // from a later turn, so it sees the flag only once that frame is on
        // screen.
        cx.on_next_frame(window, |this, _, _| this.rendered_since_show = true);
        window.focus(&self.input.focus_handle(cx), cx);
        self.sync_window_height(window);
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
    pub fn window_height(&self) -> f32 {
        CARD_TOP_OFFSET + self.card_height() + SHADOW_PADDING
    }

    /// Resizes the window when the content's height changed. It only asks
    /// the window for a size and never notifies, so the observer that calls
    /// it cannot trigger itself.
    fn sync_window_height(&mut self, window: &mut Window) {
        let height = self.window_height();
        if self.requested_height != Some(height) {
            self.requested_height = Some(height);
            window.resize(size(px(WINDOW_WIDTH), px(height)));
        }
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);

        let mascot = shell::shell(cx).mascot.clone();
        let mascot_placement = mascot
            .as_ref()
            .map(|prepared| mascot::place(prepared.mode, prepared.info.as_ref(), CARD_WIDTH));

        let search_row =
            self.render_search_row(&palette, mascot_placement.and_then(|p| p.anchor_from_right));
        let content = (!self.results.is_empty()).then(|| self.render_content(&palette, cx));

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
            .map(|root| Self::on_actions(root, cx))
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
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let count = self.results.len();
        let visible: Range<usize> = self.list.visible(count);
        let selected = self.list.selected();

        let rows: Vec<AnyElement> = visible
            .clone()
            .map(|index| {
                let entry = self.results.entries()[index].clone();
                let icon = self.render_icon(entry.icon.as_ref(), palette, cx);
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
        &self,
        icon: Option<&EntryIcon>,
        palette: &Palette,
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
            // An icon nobody asked for yet is requested by the next
            // `request_visible_icons`; until then it shows as loading.
            Some(asset @ EntryIcon::AssetIcon(_)) => match self.icons.peek(asset) {
                Some(IconState::Ready(image)) => img(ImageSource::Render(image.clone()))
                    .size(px(ICON_BOX))
                    .into_any_element(),
                Some(IconState::Failed) => hero("command-line", palette.text_muted),
                Some(IconState::Loading) | None => div().into_any_element(),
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

    /// Marks the visible rows' asset icons as used, which keeps them in the
    /// cache, and starts a decode for each one not asked for yet, at the
    /// window's pixel size. Starts tasks only and never notifies.
    fn request_visible_icons(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pixel_size = (ICON_BOX * window.scale_factor()).round() as u32;
        let visible = self.list.visible(self.results.len());
        let assets: Vec<EntryIcon> = self.results.entries()[visible]
            .iter()
            .filter_map(|entry| entry.icon.clone())
            .filter(|icon| matches!(icon, EntryIcon::AssetIcon(_)))
            .collect();
        for asset in assets {
            if self.icons.get(&asset).is_none() {
                self.load_icon(asset, pixel_size, cx);
            }
        }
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Mutex;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::backend::{Action, Backend, IconBytes, SearchSink};
    use crate::icons::HeroIconAssets;
    use crate::shell::{HideMode, Shell};
    use crate::slots::ALL_SLOTS;

    /// Answers every search at once with the entries whose title contains
    /// the query, and records what `execute` was asked to run.
    struct TestBackend {
        entries: Vec<SourcedEntry>,
        executed: Mutex<Vec<(String, ActionSlot)>>,
    }

    impl Backend for TestBackend {
        fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
            let entries = self
                .entries
                .iter()
                .filter(|entry| !query.is_empty() && entry.title.contains(&query))
                .cloned()
                .collect();
            sink(SearchMessage::Results {
                source: "test".into(),
                entries,
            });
            sink(SearchMessage::Done);
            SearchHandle::new(|| {})
        }

        fn execute(
            &self,
            _source: &str,
            entry_id: &str,
            slot: ActionSlot,
        ) -> Result<PostAction, String> {
            self.executed
                .lock()
                .expect("no test thread panics while holding the lock")
                .push((entry_id.to_owned(), slot));
            if entry_id.starts_with("failing") {
                Err("boom".into())
            } else {
                Ok(PostAction::KeepOpen)
            }
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }

        fn setting(&self, _: &str) -> Option<serde_json::Value> {
            None
        }
    }

    /// An entry titled `title` (also its id) that fills `slots`. Scores
    /// fall with the index, so the list keeps the given order.
    fn entry(index: usize, title: &str, slots: &[ActionSlot]) -> SourcedEntry {
        SourcedEntry {
            source: "test".into(),
            id: title.into(),
            title: title.into(),
            subtitle: None,
            icon: None,
            score: 1000 - index as u32,
            title_positions: Vec::new(),
            subtitle_positions: Vec::new(),
            actions: slots.iter().map(|slot| Action::unlabeled(*slot)).collect(),
        }
    }

    fn entries(titles: &[(&str, &[ActionSlot])]) -> Vec<SourcedEntry> {
        titles
            .iter()
            .enumerate()
            .map(|(index, (title, slots))| entry(index, title, slots))
            .collect()
    }

    /// A launcher in a test window, on a `Shell` with `backend`.
    fn launcher(
        backend: Arc<TestBackend>,
        cx: &mut TestAppContext,
    ) -> (Entity<Launcher>, &mut VisualTestContext) {
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        cx.update(|cx| {
            bind_keys(cx);
            cx.set_global(Shell::new(
                backend,
                Arc::new(HeroIconAssets::new(crate_dir.join("assets"))),
                crate_dir.join("../.."),
                HideMode::Close,
            ));
        });
        cx.add_window_view(Launcher::new)
    }

    fn backend(entries: Vec<SourcedEntry>) -> Arc<TestBackend> {
        Arc::new(TestBackend {
            entries,
            executed: Mutex::new(Vec::new()),
        })
    }

    fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.set_query(text, window, cx)
        });
        cx.run_until_parked();
    }

    fn executed(backend: &TestBackend) -> Vec<(String, ActionSlot)> {
        std::mem::take(
            &mut *backend
                .executed
                .lock()
                .expect("no test thread panics while holding the lock"),
        )
    }

    fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> usize {
        launcher.read_with(cx, |launcher, _| launcher.list.selected())
    }

    fn window_height(cx: &mut VisualTestContext) -> f32 {
        cx.update(|window, _| f32::from(window.bounds().size.height))
    }

    fn assert_height(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "window height {actual}, expected {expected}"
        );
    }

    // ---- keys ----

    #[gpui::test]
    fn each_slot_key_runs_its_slot_when_filled(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("app", &ALL_SLOTS)]));
        let (launcher, cx) = launcher(backend.clone(), cx);
        type_query(&launcher, "app", cx);

        let keys = [
            ("enter", ActionSlot::Primary),
            ("cmd-enter", ActionSlot::Secondary),
            ("cmd-c", ActionSlot::Copy),
            ("cmd-shift-r", ActionSlot::Reveal),
            ("cmd-backspace", ActionSlot::Delete),
            ("cmd-,", ActionSlot::OpenSettings),
        ];
        for (key, slot) in keys {
            cx.simulate_keystrokes(key);
            assert_eq!(executed(&backend), [("app".to_owned(), slot)], "{key}");
        }
    }

    #[gpui::test]
    fn slot_keys_do_nothing_for_empty_slots(cx: &mut TestAppContext) {
        let backend = backend(entries(&[("app", &[ActionSlot::Primary])]));
        let (launcher, cx) = launcher(backend.clone(), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("cmd-enter cmd-c cmd-shift-r cmd-,");
        assert!(executed(&backend).is_empty());
        // Without a delete slot Cmd+Backspace edits the query instead.
        cx.simulate_keystrokes("cmd-backspace");
        assert!(executed(&backend).is_empty());
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
    }

    #[gpui::test]
    fn arrow_and_page_keys_move_the_selection(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..20).map(|index| format!("app{index:02}")).collect();
        let list: Vec<(&str, &[ActionSlot])> = titles
            .iter()
            .map(|title| (title.as_str(), &[][..]))
            .collect();
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("down down");
        assert_eq!(selected(&launcher, cx), 2);
        cx.simulate_keystrokes("up");
        assert_eq!(selected(&launcher, cx), 1);
        cx.simulate_keystrokes("pagedown");
        assert_eq!(selected(&launcher, cx), 9);
        cx.simulate_keystrokes("pageup pageup");
        assert_eq!(selected(&launcher, cx), 0);
    }

    #[gpui::test]
    fn escape_clears_the_query_first(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "app", cx);

        cx.simulate_keystrokes("escape");
        launcher.read_with(cx, |launcher, cx| {
            assert_eq!(launcher.query, "");
            assert_eq!(launcher.input.read(cx).text().as_ref(), "");
            assert!(launcher.results.is_empty());
        });
    }

    #[gpui::test]
    fn an_action_error_shows_until_the_next_key(cx: &mut TestAppContext) {
        let backend = backend(entries(&[
            ("failing", &[ActionSlot::Primary]),
            ("other", &[ActionSlot::Primary]),
        ]));
        let (launcher, cx) = launcher(backend, cx);
        type_query(&launcher, "i", cx);

        cx.simulate_keystrokes("enter");
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(
                launcher.action_error.as_deref(),
                Some("failing failed: boom")
            );
        });
        cx.simulate_keystrokes("down");
        launcher.read_with(cx, |launcher, _| assert_eq!(launcher.action_error, None));
    }

    // ---- window height ----

    /// Mascot headroom above the card, the shadow pad below it.
    const EMPTY_WINDOW: f32 = CARD_TOP_OFFSET + 60.0 + 64.0;
    /// The divider under the search row and one 56 px row.
    const DIVIDER: f32 = 1.0;
    const ROW: f32 = 56.0;
    const FOOTER: f32 = 41.0;

    #[gpui::test]
    fn the_window_height_follows_the_results(cx: &mut TestAppContext) {
        let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
        let mut list: Vec<(&str, &[ActionSlot])> = vec![
            ("bare one", &[]),
            ("bare two", &[]),
            ("bare three", &[ActionSlot::Copy]),
        ];
        list.extend(titles.iter().map(|title| (title.as_str(), &[][..])));
        let (launcher, cx) = launcher(backend(entries(&list)), cx);
        cx.run_until_parked();
        assert_height(window_height(cx), EMPTY_WINDOW);

        // Three rows; the selected first entry has no actions, no footer.
        type_query(&launcher, "bare", cx);
        assert_height(window_height(cx), EMPTY_WINDOW + DIVIDER + 3.0 * ROW);

        // Selecting the entry with a copy slot adds the footer.
        cx.simulate_keystrokes("down down");
        assert_height(
            window_height(cx),
            EMPTY_WINDOW + DIVIDER + 3.0 * ROW + FOOTER,
        );

        // Twelve matches show eight rows.
        type_query(&launcher, "many", cx);
        assert_height(window_height(cx), EMPTY_WINDOW + DIVIDER + 8.0 * ROW);

        type_query(&launcher, "", cx);
        assert_height(window_height(cx), EMPTY_WINDOW);
    }

    #[gpui::test]
    fn a_new_window_has_the_empty_height_before_any_change(cx: &mut TestAppContext) {
        let (_launcher, cx) = launcher(backend(Vec::new()), cx);
        assert_height(window_height(cx), EMPTY_WINDOW);
    }

    #[gpui::test]
    fn showing_again_keeps_the_height_of_kept_results(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
        type_query(&launcher, "app", cx);
        let with_results = EMPTY_WINDOW + DIVIDER + ROW;
        assert_height(window_height(cx), with_results);

        // An `order-out` hide keeps the results; the next show sizes for them.
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        cx.run_until_parked();
        assert_height(window_height(cx), with_results);
    }

    #[gpui::test]
    fn the_height_observer_does_not_notify_again(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(entries(&[("app", &[ActionSlot::Copy])])), cx);
        let notifications = Rc::new(Cell::new(0));
        let _counting = cx.update(|_, cx| {
            let notifications = notifications.clone();
            cx.observe(&launcher, move |_, _| {
                notifications.set(notifications.get() + 1)
            })
        });

        // One notify that changes the height (rows and footer appear).
        launcher.update(cx, |launcher, cx| {
            launcher.query = "app".into();
            launcher
                .results
                .apply_batch("test".into(), entries(&[("app", &[ActionSlot::Copy])]));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(notifications.get(), 1);
        assert_height(window_height(cx), EMPTY_WINDOW + DIVIDER + ROW + FOOTER);
    }

    // ---- icons ----

    #[gpui::test]
    fn icons_are_requested_on_a_change_and_not_by_render(cx: &mut TestAppContext) {
        let icon = EntryIcon::AssetIcon(PathBuf::from("app.png"));
        let mut with_icon = entry(0, "app", &[]);
        with_icon.icon = Some(icon.clone());
        let (launcher, cx) = launcher(backend(Vec::new()), cx);

        // A row that arrives without a notify, then a draw: render shows
        // the icon as loading but does not ask for it.
        launcher.update(cx, |launcher, _| {
            launcher.results.apply_batch("test".into(), vec![with_icon]);
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            assert!(launcher.icons.peek(&icon).is_none())
        });

        launcher.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            assert!(launcher.icons.peek(&icon).is_some())
        });
    }

    // ---- frame signal ----

    fn content_visible(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.snapshot(true, window, cx).content_visible
        })
    }

    #[gpui::test]
    fn content_becomes_visible_with_the_first_frame_after_show(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        // The test platform draws on every flush but delivers frames only
        // on request, so a draw alone does not count as a frame.
        cx.run_until_parked();
        assert!(!content_visible(&launcher, cx));

        let delivered = cx.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(delivered, 1);
        assert!(content_visible(&launcher, cx));

        // The next show waits for its own frame.
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        assert!(!content_visible(&launcher, cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(content_visible(&launcher, cx));
    }

    #[gpui::test]
    fn a_hidden_launcher_reports_no_content(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let hidden = launcher.update_in(cx, |launcher, window, cx| {
            launcher.snapshot(false, window, cx).content_visible
        });
        assert!(!hidden);
    }

    // ---- highlights ----

    /// The byte ranges as `(start, end)` pairs.
    fn ranges(text: &str, positions: &[usize]) -> Vec<(usize, usize)> {
        highlight_ranges(text, positions, HighlightStyle::default())
            .into_iter()
            .map(|(range, _)| (range.start, range.end))
            .collect()
    }

    #[test]
    fn adjacent_positions_merge_into_one_range() {
        assert_eq!(ranges("Safari", &[0, 1, 2]), [(0, 3)]);
        assert_eq!(ranges("Safari", &[0, 2]), [(0, 1), (2, 3)]);
    }

    #[test]
    fn positions_are_chars_and_ranges_are_bytes() {
        // `ü` and `ß` take two bytes each.
        assert_eq!(ranges("Grüße", &[2, 3]), [(2, 6)]);
        assert_eq!(ranges("Grüße", &[4]), [(6, 7)]);
    }

    #[test]
    fn unsorted_duplicate_and_out_of_range_positions_are_tolerated() {
        assert_eq!(ranges("Safari", &[3, 1, 1, 2, 40]), [(1, 4)]);
        assert!(ranges("", &[0]).is_empty());
    }
}
