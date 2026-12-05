// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher view: search row, result list, footer and mascot on one
//! card, the card in a transparent window with room for its shadow and the
//! mascot.
//!
//! Behaviour follows the React launcher (`src/launcher/Launcher.tsx` and
//! its hooks); the measurements follow its Tailwind classes, noted next to
//! each block here and in the components (`crate::shared::launcher_parts`) the view
//! is built from. The view's `render` only reads: the window height and
//! icon decodes follow the content from an observer, and the frame signal
//! for the control channel comes from a next-frame callback.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyContext, MouseButton, ScrollEvent,
    Subscription, Task, Window, div, prelude::*, px, size,
};

use torchsnap_core::control::snapshot::{LauncherSnapshot, SnapshotEntry};

use torchsnap_ui::assets::HeroIconAssets;

use crate::app_state::AppState;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::launcher::{
    ActionSlot, EntryIcon, LauncherPort, PostAction, SearchHandle, SearchMessage, SourcedEntry,
};
use crate::shared::launcher_parts::icons::{self, IconCache, IconState};
use crate::shared::launcher_parts::mascot::{self, MascotDirs};
use crate::shared::launcher_parts::mascot_info_overlay::MascotInfoOverlay;
use crate::shared::launcher_parts::slots::{self, FooterState};
use crate::shared::launcher_parts::{
    Card, LauncherFooter, LauncherMascot, ResultIcon, ResultRow, SearchRow,
};
use crate::shell::registry::{self, LauncherControl};
use results::{ListState, PAGE_SIZE, ResultSet};
use search_input::{SearchInput, SearchInputEvent};
use torchsnap_ui::theme::{self, Palette};

mod actions;
mod mascot_data;
mod mascot_lifecycle;
pub mod placement;
pub mod results;
#[cfg(test)]
mod screenshots;
pub mod search_input;
pub mod session;
mod window;

use actions::LAUNCHER_CONTEXT;
pub use actions::bindings;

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
    /// The alt text of the mascot, shown over the card after a double
    /// click on it.
    mascot_info: Entity<MascotInfoOverlay>,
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
                cx.defer(session::dismiss);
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
            mascot_info: cx.new(|_| MascotInfoOverlay::new()),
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
        // screen. Registering the callback also wakes the platform's frame
        // source, so a window that turned dirty while ordered out still
        // draws after the show.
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
        let handle = session::session(cx).port.search(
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
        let backend = session::session(cx).port.clone();
        cx.spawn(async move |this, cx| {
            let (source, id) = (entry.source.clone(), entry.id.clone());
            let outcome = cx
                .background_spawn(async move { backend.execute(&source, &id, slot) })
                .await;
            match outcome {
                Ok(PostAction::Dismiss) => cx.update(session::dismiss),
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
        let delta = event.delta.pixel_delta(px(ResultRow::HEIGHT)).y;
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
            return SearchRow::HEIGHT;
        }
        let rows = self.list.visible(self.results.len()).len() as f32;
        let footer = if self.has_footer() {
            LauncherFooter::HEIGHT
        } else {
            0.0
        };
        SearchRow::HEIGHT + 1.0 + rows * ResultRow::HEIGHT + footer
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

        let mascot = session::prepared_mascot(cx);
        let mascot_placement = mascot
            .as_ref()
            .map(|prepared| mascot::place(prepared.mode, prepared.info.as_ref(), CARD_WIDTH));

        let search_row = SearchRow::new(self.input.clone())
            .pill_anchor_from_right(mascot_placement.and_then(|p| p.anchor_from_right));
        let content = (!self.results.is_empty()).then(|| self.render_content(&palette, cx));

        let card = Card::new("card")
            .w(px(CARD_WIDTH))
            // Clicks inside the card never reach the dismiss handler.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.mascot_info.clone())
            .child(search_row)
            .children(content);

        let mascot_element = mascot.zip(mascot_placement).map(|(prepared, placement)| {
            let overlay = self.mascot_info.clone();
            let alt = prepared.info.map(|info| info.alt).unwrap_or_default();
            LauncherMascot::new(prepared.image, placement, move |_, cx| {
                if !alt.is_empty() {
                    overlay.update(cx, |overlay, cx| overlay.show(alt.clone(), cx));
                }
            })
        });

        div()
            .id("launcher-window")
            .key_context(self.key_context())
            .track_focus(&self.focus_handle)
            .map(|root| Self::on_actions(root, cx))
            // A click on the transparent area around the card dismisses.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.defer(session::dismiss))
            .size_full()
            .font_family(torchsnap_ui::assets::FONT_FAMILY)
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
    /// Divider, the visible rows, the footer.
    fn render_content(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let count = self.results.len();
        let visible: Range<usize> = self.list.visible(count);
        let selected = self.list.selected();

        let rows: Vec<ResultRow> = visible
            .map(|index| {
                let entry = &self.results.entries()[index];
                let clicked = entry.clone();
                ResultRow::new(("row", index), entry.title.clone())
                    .title_matches(entry.title_positions.clone())
                    .when_some(entry.subtitle.clone(), ResultRow::subtitle)
                    .subtitle_matches(entry.subtitle_positions.clone())
                    .icon(self.result_icon(entry.icon.as_ref(), cx))
                    .selected(index == selected)
                    // Hover selects only after the mouse moved (see
                    // `ResultRow::on_mouse_move`).
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.list.selected() != index {
                            this.list.select(index, this.results.len());
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_entry(clicked.clone(), ActionSlot::Primary, cx);
                    }))
            })
            .collect();

        let footer = match &self.action_error {
            Some(error) => Some(LauncherFooter::error(error.clone())),
            None => {
                let state = self.footer_state();
                (!state.is_empty()).then(|| LauncherFooter::hints(state))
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

    fn result_icon(&self, icon: Option<&EntryIcon>, cx: &App) -> ResultIcon {
        match icon {
            None => ResultIcon::fallback(),
            Some(EntryIcon::HeroIcon(name)) => ResultIcon::hero(
                torchsnap_ui::assets::hero_icon_path(&session::session(cx).hero_icons, name),
            ),
            Some(EntryIcon::Emoji(emoji)) => ResultIcon::emoji(emoji.clone()),
            // An icon nobody asked for yet is requested by the next
            // `request_visible_icons`; until then it shows as loading.
            Some(asset @ EntryIcon::AssetIcon(_)) => match self.icons.peek(asset) {
                Some(IconState::Ready(image)) => ResultIcon::image(image.clone()),
                Some(IconState::Failed) => ResultIcon::fallback(),
                Some(IconState::Loading) | None => ResultIcon::pending(),
            },
        }
    }

    /// Marks the visible rows' asset icons as used, which keeps them in the
    /// cache, and starts a decode for each one not asked for yet, at the
    /// window's pixel size. Starts tasks only and never notifies.
    fn request_visible_icons(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pixel_size = (ResultIcon::SIZE * window.scale_factor()).round() as u32;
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
        let backend = session::session(cx).port.clone();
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
                if let Some(handle) = session::launcher_window(cx) {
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

// =========================================================
// Registration
// =========================================================

/// Sets up the launcher over `port`: its session with the first mascot,
/// its opener and the controls the control channel and the host use, and
/// its key bindings.
///
/// Environment, for screenshots and benchmarks without a key press:
/// `TORCHSNAP_GPUI_SHOW=1` shows the launcher once the first mascot is
/// decoded, `TORCHSNAP_GPUI_QUERY=<text>` types `<text>` into it.
pub fn init(
    port: Arc<dyn LauncherPort>,
    launcher_session: Entity<LauncherSession>,
    settings: Entity<SettingsModel>,
    cx: &mut App,
) {
    cx.set_global(session::LauncherWindow::new(
        port,
        Arc::new(HeroIconAssets::new()),
        launcher_session,
        settings,
    ));
    mascot_lifecycle::init(
        MascotDirs::from_resources(cx.global::<AppState>().platform.resources.as_ref()),
        cx,
    );
    registry::register::<Launcher>(cx);
    registry::register_launcher_control(
        LauncherControl {
            show: session::show,
            hide: session::hide,
            toggle: session::toggle,
            dismiss: session::dismiss,
            set_query: session::set_query,
            status: session::status,
            snapshot: session::snapshot,
        },
        cx,
    );
    if std::env::var_os("TORCHSNAP_GPUI_SHOW").is_some() {
        show_on_start(cx);
    }
}

fn show_on_start(cx: &mut App) {
    let query = std::env::var("TORCHSNAP_GPUI_QUERY").ok();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(300))
            .await;
        cx.update(|cx| {
            session::show(cx);
            if let (Some(query), Some(handle)) = (query, session::launcher_window(cx)) {
                handle
                    .update(cx, |launcher, window, cx| {
                        launcher.set_query(&query, window, cx)
                    })
                    .ok();
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Mutex;

    use crate::shell::spec::OpenRequest;
    use gpui::{TestAppContext, VisualTestContext, WindowHandle};

    use super::*;

    use super::session::LauncherWindow;
    use crate::ports::launcher::{Action, IconBytes, LauncherPort, SearchSink};
    use crate::shared::launcher_parts::slots::ALL_SLOTS;

    /// Answers every search at once with the entries whose title contains
    /// the query, and records what `execute` was asked to run.
    struct TestBackend {
        entries: Vec<SourcedEntry>,
        executed: Mutex<Vec<(String, ActionSlot)>>,
    }

    impl LauncherPort for TestBackend {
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

    /// A launcher in a test window, on a `LauncherSession` with `backend`.
    fn launcher(
        backend: Arc<TestBackend>,
        cx: &mut TestAppContext,
    ) -> (Entity<Launcher>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(LauncherWindow::new(
                backend,
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            ));
        });
        cx.add_window_view(Launcher::new)
    }

    /// A settings model over an empty fake store: every key at its
    /// default.
    pub(super) fn test_settings(cx: &mut App) -> Entity<SettingsModel> {
        use crate::test_support::settings::{FakeSettings, settings_model};
        settings_model(FakeSettings::new([]), cx)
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

    // ---- window life ----

    /// The launcher opened through the registry over the recording fake
    /// platform. The test platform has no key window of its own, so the
    /// launcher is made active as `show_without_activation` makes it.
    fn open_launcher(
        backend: Arc<TestBackend>,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<Launcher>, torchsnap_platform::fake::Fake) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            cx.bind_keys(bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(LauncherWindow::new(
                backend,
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            ));
            registry::register::<Launcher>(cx);
            registry::open(OpenRequest::Launcher, cx).expect("the launcher opens");
        });
        let handle = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
        cx.update(|cx| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .expect("the window exists");
        });
        cx.run_until_parked();
        (handle, fake)
    }

    #[gpui::test]
    fn opening_the_launcher_never_activates_the_app(cx: &mut TestAppContext) {
        let before = crate::shell::present::activations();
        let (_, fake) = open_launcher(backend(Vec::new()), cx);
        assert_eq!(crate::shell::present::activations(), before);
        let calls = fake.calls();
        assert!(calls.contains(&"NativeWindow::prepare_panel".to_owned()));
        assert!(calls.contains(&"NativeWindow::show_without_activation".to_owned()));
        assert!(!calls.iter().any(|call| call.contains("deactivate_app")));
    }

    #[gpui::test]
    fn losing_key_status_closes_the_launcher_through_the_registry(cx: &mut TestAppContext) {
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        assert!(cx.update(|cx| session::is_visible(cx)));

        // Another window taking key status takes it from the launcher.
        let other = cx.add_empty_window();
        other.update(|window, _| window.activate_window());
        cx.run_until_parked();

        assert!(!cx.update(|cx| session::is_visible(cx)));
        assert!(cx.update(|cx| session::launcher_window(cx)).is_none());
    }

    #[gpui::test]
    fn a_mouse_down_outside_the_card_dismisses_and_resets(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        let launcher = handle.root(&mut window).expect("the root view");
        type_query(&launcher, "alpha", &mut window);

        // The shadow padding to the left of the card is part of the window.
        window.simulate_mouse_down(
            gpui::point(px(10.), px(CARD_TOP_OFFSET + 10.)),
            MouseButton::Left,
            gpui::Modifiers::none(),
        );
        window.run_until_parked();

        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_mouse_down_inside_the_card_keeps_the_launcher_open(cx: &mut TestAppContext) {
        let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        window.simulate_mouse_down(
            gpui::point(px(SHADOW_PADDING + 40.), px(CARD_TOP_OFFSET + 20.)),
            MouseButton::Left,
            gpui::Modifiers::none(),
        );
        window.run_until_parked();
        assert!(cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn dismissing_twice_removes_the_window_once(cx: &mut TestAppContext) {
        // 01KMPJRSRETM2SDVM71YKND2K3: a dismiss that runs for a window
        // that is already gone finds nothing to remove and does not draw a
        // second mascot.
        let (_, _fake) = open_launcher(backend(Vec::new()), cx);
        cx.update(|cx| {
            session::dismiss(cx);
            session::dismiss(cx);
        });
        cx.run_until_parked();
        assert!(
            cx.windows()
                .iter()
                .all(|window| window.downcast::<Launcher>().is_none())
        );
        assert!(!cx.update(|cx| session::is_visible(cx)));
    }

    #[gpui::test]
    fn a_query_that_waited_for_the_window_is_in_the_new_window(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = test_settings(cx);
            cx.set_global(LauncherWindow::new(
                backend(Vec::new()),
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            ));
            registry::register::<Launcher>(cx);
            session::set_query("waiting".into(), cx);
            session::show(cx);
        });
        cx.run_until_parked();
        let query = cx.update(|cx| {
            let handle = session::launcher_window(cx).expect("open");
            handle.read(cx).expect("open").query.clone()
        });
        assert_eq!(query, "waiting");
    }

    // ---- key table ----

    #[gpui::test]
    fn every_launcher_binding_has_a_handler(cx: &mut TestAppContext) {
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        launcher.update_in(cx, |launcher, window, cx| {
            let focus = launcher.input.focus_handle(cx);
            for binding in bindings() {
                assert!(
                    window.is_action_available_in(binding.action(), &focus),
                    "{} has no handler in the launcher",
                    binding.action().name()
                );
            }
        });
    }

    #[test]
    fn the_five_readline_keys_are_bound_in_the_input() {
        let keys: Vec<(String, String)> = bindings()
            .iter()
            .filter(|binding| binding.keystrokes()[0].inner().modifiers.control)
            .map(|binding| {
                (
                    binding.keystrokes()[0].inner().unparse(),
                    binding.action().name().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            keys,
            [
                ("ctrl-a", "search_input::Home"),
                ("ctrl-e", "search_input::End"),
                ("ctrl-u", "search_input::DeleteToStart"),
                ("ctrl-k", "search_input::DeleteToEnd"),
                ("ctrl-w", "search_input::DeleteWordBackward"),
            ]
            .map(|(key, action)| (key.to_owned(), action.to_owned()))
        );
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

    // ---- mascot info overlay ----

    fn show_a_mascot_with_alt(alt: &str, cx: &mut VisualTestContext) {
        let path = mascot::image_path(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../public/images/mascot"),
            "original",
            192,
        );
        let prepared = crate::models::launcher_session::PreparedMascot {
            mode: mascot::MascotMode::Center,
            variant: "original".into(),
            info: Some(mascot::MascotInfo {
                alt: alt.into(),
                character: "original".into(),
                group: "Core".into(),
                nsfw: false,
                occasions: Vec::new(),
                ground_anchor: None,
                box_left: None,
            }),
            image: mascot::decode(&path, false).expect("the export has the file"),
            file_size: 192,
            random: true,
        };
        cx.update(|_, cx| {
            let session = cx.global::<LauncherWindow>().session.clone();
            session.update(cx, |session, cx| {
                session.replace_mascot(Some(prepared), cx);
            });
        });
        cx.run_until_parked();
    }

    fn double_click_on_the_mascot(click_count: usize, cx: &mut VisualTestContext) {
        // Bottom centre anchored: the image's middle is 96 px above the
        // feet line, which is 10.1 px below the card's top edge.
        let position = gpui::point(
            px(SHADOW_PADDING + CARD_WIDTH / 2.0),
            px(CARD_TOP_OFFSET + 10.1 - 96.0),
        );
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers: gpui::Modifiers::none(),
            click_count,
            first_mouse: false,
        });
    }

    #[gpui::test]
    fn a_double_click_on_the_mascot_opens_the_info_overlay(cx: &mut TestAppContext) {
        use crate::shared::launcher_parts::mascot_info_overlay::Phase;
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        show_a_mascot_with_alt("Snappy waves.", cx);
        let phase = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
            launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase())
        };
        assert_eq!(phase(&launcher, cx), Phase::Hidden);
        double_click_on_the_mascot(1, cx);
        assert_eq!(
            phase(&launcher, cx),
            Phase::Hidden,
            "one click is not enough"
        );
        double_click_on_the_mascot(2, cx);
        assert_eq!(phase(&launcher, cx), Phase::Shown);
    }

    #[gpui::test]
    fn a_mascot_without_alt_text_opens_no_overlay(cx: &mut TestAppContext) {
        use crate::shared::launcher_parts::mascot_info_overlay::Phase;
        let (launcher, cx) = launcher(backend(Vec::new()), cx);
        show_a_mascot_with_alt("", cx);
        double_click_on_the_mascot(2, cx);
        let phase = launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase());
        assert_eq!(phase, Phase::Hidden);
    }
}
