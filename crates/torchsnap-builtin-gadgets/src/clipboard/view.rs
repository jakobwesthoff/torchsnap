// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The clipboard history as a launcher view
//
// The history opens from the catalog entry and from the
// shortcut. It lists the whole history, newest first, beside a
// detail of the selected entry; the view hands the list every
// entry and the host cuts it to the excerpt it shows before the
// tree goes out. Every open session reloads when the watcher
// stores a copy, an entry is pasted to the front or removed, or
// the settings page clears the history.
//
// The gadget builds the view's host once, when it is made: the
// host reads `Gadget::ui` before the first `enable`, so the
// views share the gadget's state cell and find it empty while
// the gadget is off.
// =========================================================

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;

use anyhow::{Context as _, Result};
use clipboard_rs::{Clipboard, ClipboardContent, ClipboardContext};
use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::ui::{self, Fact, FactValue, primitives};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, Sub, View};
use torchsnap_ui_kit::{Action, Actions, Icon};

use crate::platform::clipboard::ClipboardPlatform;
use torchsnap_gadget_services::host_api::views::ViewHost;

use super::formats::captured_to_clipboard_contents;
use super::preview::{Preview, PreviewJob, Previews};
use super::schema::{
    ClipboardHistoryEntry, ClipboardListEntry, FormatData, MAX_DISPLAY_TEXT_CHARS,
};
use super::storage::SharedState;

/// The gadget's state while it runs: `enable()` fills it, `disable()`
/// empties it.
pub(super) type StateCell = Arc<Mutex<Option<Arc<SharedState>>>>;

/// Puts contents on the system clipboard. Tests record them instead.
pub(super) type Writer = Arc<dyn Fn(Vec<ClipboardContent>) + Send + Sync>;

/// The most file facts a files detail lists; it counts the rest below
/// them.
const MAX_FILE_FACTS: usize = 64;

/// How many ready previews the views keep for an entry selected again.
const MAX_READY_PREVIEWS: usize = 4;

/// The previews of the history's sessions: the decodes a detail waits for,
/// by ticket, and the last few ready previews, by entry.
#[derive(Default)]
pub(super) struct PreviewBook {
    waiting: Mutex<HashMap<u64, Decoding>>,
    ready: Mutex<VecDeque<(String, Preview)>>,
    next_ticket: AtomicU64,
}

/// Where the decode a detail waits for stands.
enum Decoding {
    Running,
    /// `None` when no preview could be made.
    Done(Option<Preview>),
}

impl PreviewBook {
    /// A ticket for a detail that starts to wait for a preview.
    fn wait(&self) -> u64 {
        let ticket = self.next_ticket.fetch_add(1, Ordering::Relaxed);
        self.waiting().insert(ticket, Decoding::Running);
        ticket
    }

    /// Record the outcome of `ticket`. `false` when its detail gave up
    /// waiting, which then hears nothing.
    fn settle(&self, ticket: u64, preview: Option<Preview>) -> bool {
        match self.waiting().get_mut(&ticket) {
            Some(decoding) => {
                *decoding = Decoding::Done(preview);
                true
            }
            None => false,
        }
    }

    /// The outcome of `ticket` once its decode ended; the ticket is done
    /// with then.
    fn take(&self, ticket: u64) -> Option<Option<Preview>> {
        let mut waiting = self.waiting();
        match waiting.remove(&ticket) {
            Some(Decoding::Done(preview)) => Some(preview),
            Some(Decoding::Running) => {
                waiting.insert(ticket, Decoding::Running);
                None
            }
            None => None,
        }
    }

    fn abandon(&self, ticket: u64) {
        self.waiting().remove(&ticket);
    }

    fn ready(&self, id: &str) -> Option<Preview> {
        self.ready_previews()
            .iter()
            .find(|(ready, _)| ready == id)
            .map(|(_, preview)| preview.clone())
    }

    pub(super) fn keep(&self, id: &str, preview: Preview) {
        let mut ready = self.ready_previews();
        ready.retain(|(kept, _)| kept != id);
        ready.push_front((id.to_owned(), preview));
        ready.truncate(MAX_READY_PREVIEWS);
    }

    /// Drop the preview of a removed entry.
    pub(super) fn forget(&self, id: &str) {
        self.ready_previews().retain(|(kept, _)| kept != id);
    }

    /// Drop every ready preview, when the history is cleared or the gadget
    /// turned off.
    pub(super) fn forget_all(&self) {
        self.ready_previews().clear();
    }

    #[cfg(test)]
    pub(super) fn waiting_count(&self) -> usize {
        self.waiting().len()
    }

    #[cfg(test)]
    pub(super) fn has_ready(&self, id: &str) -> bool {
        self.ready(id).is_some()
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Decoding>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ready_previews(&self) -> std::sync::MutexGuard<'_, VecDeque<(String, Preview)>> {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the history view shares with the clipboard gadget.
pub struct ClipboardViews {
    state: StateCell,
    bring_to_front: Arc<AtomicBool>,
    /// Gives a paste the marker that keeps the watcher from recording it.
    platform: Arc<dyn ClipboardPlatform>,
    write: Writer,
    previews: Previews,
    book: Arc<PreviewBook>,
    /// The host that holds these views, for `notify_all`.
    host: Weak<ViewHost<HistoryView>>,
}

impl ClipboardViews {
    /// The host of the history view over the gadget's state cell.
    pub(super) fn host(
        state: StateCell,
        bring_to_front: Arc<AtomicBool>,
        platform: Arc<dyn ClipboardPlatform>,
        write: Writer,
        previews: Previews,
        book: Arc<PreviewBook>,
    ) -> Arc<ViewHost<HistoryView>> {
        Arc::new_cyclic(|host| {
            ViewHost::new(Arc::new(ClipboardViews {
                state,
                bring_to_front,
                platform,
                write,
                previews,
                book,
                host: host.clone(),
            }))
        })
    }

    fn state(&self) -> Result<Arc<SharedState>> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .context("clipboard gadget is not enabled")
    }

    /// Tell every open history that the entries changed.
    fn changed(&self) {
        if let Some(host) = self.host.upgrade() {
            host.notify_all(&HistoryMsg::HistoryChanged);
        }
    }

    /// The preview of `entry`'s stored image: a ready one at once, else
    /// one the pool decodes while the detail waits. An entry without an
    /// image has none.
    fn preview(&self, entry: &ClipboardHistoryEntry) -> PreviewState {
        let Some(FormatData::Asset { path }) = entry.formats.get("image") else {
            return PreviewState::None;
        };
        if let Some(preview) = self.book.ready(&entry.id) {
            return PreviewState::Ready(preview);
        }
        let ticket = self.book.wait();
        let book = Arc::clone(&self.book);
        let host = self.host.clone();
        let id = entry.id.clone();
        let job = self.previews.start(PathBuf::from(path), move |preview| {
            if let Some(preview) = &preview {
                book.keep(&id, preview.clone());
            }
            if book.settle(ticket, preview)
                && let Some(host) = host.upgrade()
            {
                host.notify_all(&HistoryMsg::PreviewReady(ticket));
            }
        });
        match job {
            Some(job) => PreviewState::Pending(Pending {
                ticket,
                book: Arc::clone(&self.book),
                _job: job,
            }),
            None => {
                self.book.abandon(ticket);
                PreviewState::Unavailable
            }
        }
    }

    /// Put the entry `id` back on the clipboard. With "Bring to front on
    /// paste" the entry moves to the top of the history: the ownership
    /// marker keeps the watcher from recording the paste, so its own
    /// dedup would never bump the entry.
    fn paste(&self, id: &str) -> Result<()> {
        let state = self.state()?;
        let captured = state.load_captured_formats(id)?;
        if self.bring_to_front.load(Ordering::Relaxed) {
            state.touch_entry(id).context("touch pasted entry")?;
            self.changed();
        }
        let mut contents = captured_to_clipboard_contents(&captured);
        if contents.is_empty() {
            return Ok(());
        }
        if let Some(marker_type) = self.platform.ownership_marker_type() {
            contents.push(ClipboardContent::Other(marker_type.to_owned(), Vec::new()));
        }
        (self.write)(contents);
        Ok(())
    }
}

/// Writes to the system clipboard on a thread of its own, so the view's
/// call returns before the pasteboard has taken a large entry.
pub(super) fn system_writer() -> Writer {
    Arc::new(|contents| {
        thread::spawn(move || {
            let ctx = match ClipboardContext::new() {
                Ok(ctx) => ctx,
                Err(e) => {
                    log::warn!("clipboard: create context for paste: {e}");
                    return;
                }
            };
            if let Err(e) = ctx.set(contents) {
                log::warn!("clipboard: write to clipboard: {e}");
            }
        });
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HistoryMsg {
    /// The watcher stored a copy, an entry was pasted to the front or
    /// removed, or the settings page cleared the history.
    HistoryChanged,
    /// The decode of a detail's preview with this ticket ended.
    PreviewReady(u64),
    Paste(String),
    Delete(String),
}

pub struct HistoryView {
    filter: Option<String>,
    /// Shared with the list's row source, which builds the rows of the
    /// excerpt from it.
    entries: Arc<[ClipboardListEntry]>,
    /// Why the history could not be read, shown in place of the list.
    failed: Option<String>,
    detail: Option<Detail>,
}

/// The selected entry, loaded when the selection rests on it.
struct Detail {
    entry: ClipboardHistoryEntry,
    preview: PreviewState,
}

impl Detail {
    /// Whether the detail is an image entry whose picture is still being
    /// made. It has nothing to show yet, so the view sends no detail and
    /// the pane shows the detail placeholder. A files entry has its icon to
    /// show meanwhile, and so does not wait.
    fn awaits_image(&self) -> bool {
        self.entry.primary_format == "image" && matches!(self.preview, PreviewState::Pending(_))
    }
}

/// The preview of the detail's stored image.
enum PreviewState {
    /// The entry carries no image.
    None,
    Pending(Pending),
    Ready(Preview),
    /// The image could not be previewed.
    Unavailable,
}

/// A preview the detail waits for. Dropping it, when the selection moves
/// on or the session closes, gives the preview up and cancels its decode.
struct Pending {
    ticket: u64,
    book: Arc<PreviewBook>,
    _job: PreviewJob,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.book.abandon(self.ticket);
    }
}

impl HistoryView {
    fn reload(&mut self, views: &ClipboardViews) {
        let history = views
            .state()
            .and_then(|state| state.search_history(self.filter.as_deref()));
        match history {
            Ok(entries) => {
                self.entries = entries.into();
                self.failed = None;
            }
            Err(error) => {
                self.entries = Arc::default();
                self.failed = Some(format!("{error:#}"));
            }
        }
    }

    fn select(&mut self, views: &ClipboardViews, key: Option<String>) -> Cmd<HistoryMsg> {
        self.detail = None;
        let Some(id) = key else {
            return Cmd::none();
        };
        match views.state().and_then(|state| state.load_full_entry(&id)) {
            Ok(entry) => {
                self.detail = entry.map(|entry| Detail {
                    preview: views.preview(&entry),
                    entry,
                });
                Cmd::none()
            }
            Err(error) => Cmd::show_message(format!("Loading the entry failed: {error:#}")),
        }
    }

    fn empty_state(&self) -> ui::Primitive<HistoryMsg> {
        let history_icon = Icon::HeroIcon("clipboard-document-list".into());
        let (icon, title, description) = match (&self.failed, &self.filter) {
            (Some(error), _) => (
                Icon::HeroIcon("exclamation-triangle".into()),
                "Search failed",
                Some(error.as_str()),
            ),
            (None, Some(_)) => (history_icon, "No matches found", None),
            (None, None) => (
                history_icon,
                "Clipboard history is empty",
                Some("Copied text, images and files show up here"),
            ),
        };
        ui::empty_state(ui::EmptyState {
            icon: Some(icon),
            description: description.map(ui::Line::sanitized),
            ..ui::EmptyState::new(ui::Line::sanitized(title))
        })
    }
}

/// A query of only whitespace filters nothing.
fn filter_of(query: String) -> Option<String> {
    Some(query).filter(|text| !text.trim().is_empty())
}

impl View for HistoryView {
    const NAME: &'static str = "history";
    type Context = ClipboardViews;
    type Msg = HistoryMsg;

    fn open(
        views: &ClipboardViews,
        request: OpenRequest,
    ) -> Result<(Self, Cmd<HistoryMsg>), String> {
        // A view of a gadget that is off has nothing to list, so it does
        // not open; the host shows the reason with the gadget's name.
        views.state().map_err(|error| format!("{error:#}"))?;
        let mut view = HistoryView {
            filter: filter_of(request.query),
            entries: Arc::default(),
            failed: None,
            detail: None,
        };
        view.reload(views);
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, views: &ClipboardViews, event: Event<HistoryMsg>) -> Cmd<HistoryMsg> {
        match event {
            Event::Query(query) => {
                self.filter = filter_of(query);
                self.reload(views);
                Cmd::none()
            }
            Event::Msg(HistoryMsg::HistoryChanged) => {
                self.reload(views);
                Cmd::none()
            }
            // Sent once the selection rests, so holding an arrow key loads
            // one entry, not one per row passed.
            Event::Selected { key, .. } => self.select(views, key),
            Event::Msg(HistoryMsg::PreviewReady(ticket)) => {
                if let Some(detail) = &mut self.detail
                    && let PreviewState::Pending(pending) = &detail.preview
                    && pending.ticket == ticket
                    && let Some(preview) = views.book.take(ticket)
                {
                    detail.preview = match preview {
                        Some(preview) => PreviewState::Ready(preview),
                        None => PreviewState::Unavailable,
                    };
                }
                Cmd::none()
            }
            Event::Msg(HistoryMsg::Paste(id)) => match views.paste(&id) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("Copying the entry failed: {error:#}")),
            },
            // The removed key is gone from the next tree; the host moves the
            // selection and reports it as `Selected`.
            Event::Msg(HistoryMsg::Delete(id)) => {
                match views.state().and_then(|state| state.delete_entry(&id)) {
                    Ok(()) => {
                        views.book.forget(&id);
                        self.reload(views);
                        views.changed();
                        Cmd::none()
                    }
                    Err(error) => {
                        Cmd::show_message(format!("Removing the entry failed: {error:#}"))
                    }
                }
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<HistoryMsg> {
        if self.entries.is_empty() {
            return self.empty_state();
        }
        // The whole history, however long, as a source: the cut asks it for
        // the rows of the excerpt the host shows.
        let entries = Arc::clone(&self.entries);
        let list = ui::List {
            size: ui::EntrySize::Compact,
            ..ui::List::new(
                "history",
                ui::Line::sanitized("Clipboard history"),
                ui::RowSource::new(entries.len(), move |range| {
                    entries[range].iter().map(history_row).collect()
                }),
            )
        };
        let detail = self
            .detail
            .as_ref()
            .filter(|detail| !detail.awaits_image())
            .map(detail_tree);
        let mut view = ui::list_with_detail(ui::ListWithDetail::new(list, detail));
        // The history takes the launcher's whole view area, however few
        // entries it lists (ADR 71).
        if let ui::Primitive::Div(root) = &mut view {
            root.sizing.min.height = ui::Size::Fraction(1.0);
        }
        view
    }

    /// The preview of the detail's entry, under the key its image names.
    fn image(&self, key: &str) -> Option<Arc<[u8]>> {
        let detail = self.detail.as_ref()?;
        match &detail.preview {
            PreviewState::Ready(preview) if key == image_key(&detail.entry) => {
                Some(Arc::clone(&preview.png))
            }
            _ => None,
        }
    }

    fn subscriptions(&self) -> Sub<HistoryMsg> {
        Sub::selection()
    }
}

fn history_row(entry: &ClipboardListEntry) -> ui::Primitive<HistoryMsg> {
    // A text that shows nothing is listed by what it holds, and HTML or
    // RTF without text of its own by its format.
    let title = match (&entry.blank, entry.display_text.is_empty()) {
        (Some(blank), _) => blank.title(),
        (None, true) => format_label(&entry.primary_format),
        (None, false) => entry.display_text.clone(),
    };
    let actions = Actions::new()
        .primary("Copy to Clipboard", HistoryMsg::Paste(entry.id.clone()))
        // Removing one entry asks nothing.
        .delete(Action::labeled(
            "Remove",
            HistoryMsg::Delete(entry.id.clone()),
        ));
    ui::list_entry(ui::ListEntry {
        icon: Some(format_icon(&entry.primary_format)),
        subtitle: unix_seconds(&entry.captured_at)
            .map(|unix_seconds| ui::Subtitle::Time { unix_seconds }),
        size: ui::EntrySize::Compact,
        text: ui::EntryText::Small,
        actions,
        ..ui::ListEntry::new(entry.id.as_str(), ui::Line::sanitized(&title))
    })
}

/// The detail of the selected entry: what it holds in a scroll area that
/// Ctrl+D and Ctrl+U scroll from the search field, and under it, out of
/// the scrolling, its facts. The scroll area is keyed by the entry, so its
/// offset holds from tree to tree and another entry's detail starts at its
/// top.
fn detail_tree(detail: &Detail) -> ui::Primitive<HistoryMsg> {
    let entry = &detail.entry;
    let content = match entry.primary_format.as_str() {
        "image" => vec![image_body(entry, &detail.preview)],
        "files" => files_body(entry, &detail.preview),
        _ if !entry.display_text.is_empty() => vec![text_body(&entry.display_text)],
        // HTML or RTF without text of its own shows its markup.
        format => vec![match entry.formats.get(format) {
            Some(FormatData::String { data }) => text_body(&markup_text(data)),
            _ => muted("No preview"),
        }],
    };
    let fact = |label: &str, value: FactValue| Fact {
        label: ui::Line::sanitized(label),
        value,
    };
    let mut facts = vec![fact(
        "Type",
        FactValue::Text(ui::Line::sanitized(&format_label(&entry.primary_format))),
    )];
    if let Some(unix_seconds) = unix_seconds(&entry.captured_at) {
        facts.push(fact("Copied", FactValue::Time { unix_seconds }));
    }
    if entry.primary_format == "image"
        && let PreviewState::Ready(preview) = &detail.preview
    {
        let size = format!("{} × {}", preview.width, preview.height);
        facts.push(fact("Size", FactValue::Text(ui::Line::sanitized(&size))));
    }
    let padded = ui::column(ui::Column {
        gap: 12.0,
        padding: points(
            ui::DETAIL_PADDING,
            ui::DETAIL_PADDING,
            ui::DETAIL_PADDING,
            0.0,
        ),
        ..ui::Column::new(content)
    });
    let footer = ui::column(ui::Column {
        gap: 12.0,
        padding: points(
            ui::DETAIL_PADDING,
            ui::DETAIL_PADDING,
            12.0,
            ui::DETAIL_PADDING,
        ),
        ..ui::Column::new(vec![
            ui::horizontal_divider(),
            ui::facts(ui::Facts {
                layout: ui::FactsLayout::Cells,
                ..ui::Facts::new(facts)
            }),
        ])
    });
    let mut detail = ui::column(ui::Column::new(vec![
        ui::scroll_area(entry.id.as_str(), vec![padded]).scrolled_by_search_field(),
        footer,
    ]));
    // The detail fills the pane's height, so the facts stand at its
    // bottom. Its least height of 0 lets the pane hold it to that height,
    // so the scroll area gets the overflow instead of the pane cutting it.
    if let ui::Primitive::Div(div) = &mut detail {
        div.sizing.grow = 1.0;
        div.sizing.min.height = ui::Size::Points(0.0);
    }
    detail
}

/// Padding of `left`, `right`, `top` and `bottom` points.
fn points(left: f32, right: f32, top: f32, bottom: f32) -> ui::Edges<f32> {
    ui::Edges {
        top,
        right,
        bottom,
        left,
    }
}

/// The entry's text as wrapped code.
fn text_body(text: &str) -> ui::Primitive<HistoryMsg> {
    ui::code(ui::Code {
        wrap: true,
        ..ui::Code::new("text", ui::Block::sanitized(text))
    })
}

/// A secondary line of text, such as what stands in for a missing preview.
fn muted(text: &str) -> ui::Primitive<HistoryMsg> {
    ui::Primitive::from(primitives::TextProps {
        text: ui::Block::sanitized(text),
        color: ui::tokens::Color::TextSecondary,
        ..primitives::TextProps::default()
    })
}

/// Markup cut to the length display text is kept at, which is also the
/// most block text the host takes without a repair.
fn markup_text(markup: &str) -> String {
    markup.chars().take(MAX_DISPLAY_TEXT_CHARS).collect()
}

/// The key the entry's preview is sent under, which the host keeps while
/// a tree names it.
fn image_key(entry: &ClipboardHistoryEntry) -> String {
    format!("clip-{}", entry.id)
}

/// The entry's preview by its key; `View::image` gives the bytes.
fn preview_image(entry: &ClipboardHistoryEntry, alt: &str) -> ui::Primitive<HistoryMsg> {
    ui::Primitive::from(primitives::ImageProps {
        source: primitives::ImageSource::Key(image_key(entry)),
        alt: primitives::Alt::Text(ui::Line::sanitized(alt)),
        fit: ui::tokens::ImageFit::Contain,
    })
}

fn image_body(entry: &ClipboardHistoryEntry, preview: &PreviewState) -> ui::Primitive<HistoryMsg> {
    match preview {
        PreviewState::Ready(preview) => full_width(
            preview_image(entry, "Copied image"),
            preview.width,
            preview.height,
        ),
        // A pending preview sends no detail at all, see `Detail::awaits_image`.
        PreviewState::None | PreviewState::Pending(_) | PreviewState::Unavailable => {
            muted("No preview")
        }
    }
}

/// `image` of `width` by `height` pixels across the content's full width,
/// as high as its aspect asks, which the content's scroll area scrolls
/// when it is taller than the pane. An aspect past the range a box takes
/// is held to it, and the image, contained, shows whole inside.
fn full_width(
    image: ui::Primitive<HistoryMsg>,
    width: u32,
    height: u32,
) -> ui::Primitive<HistoryMsg> {
    let aspect = (width as f32 / height.max(1) as f32).clamp(
        *torchsnap_ui_kit::check::ASPECT.start(),
        *torchsnap_ui_kit::check::ASPECT.end(),
    );
    ui::Primitive::from(primitives::DivProps {
        sizing: primitives::Sizing {
            size: ui::Dimensions {
                width: ui::Size::Fraction(1.0),
                height: ui::Size::Auto,
            },
            shrink: 0.0,
            aspect: Some(aspect),
            ..primitives::Sizing::default()
        },
        children: vec![image],
        ..primitives::DivProps::default()
    })
}

/// The copied files, each by its name and folder, under their count, and
/// the Finder icon when the copy carries one.
fn files_body(
    entry: &ClipboardHistoryEntry,
    preview: &PreviewState,
) -> Vec<ui::Primitive<HistoryMsg>> {
    let paths: Vec<String> = match entry.formats.get("files") {
        Some(FormatData::Json { document }) => {
            serde_json::from_value(document.clone()).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let facts = paths
        .iter()
        .take(MAX_FILE_FACTS)
        .map(|path| {
            let path = Path::new(path);
            let name = path
                .file_name()
                .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
            let folder = path
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned())
                .unwrap_or_default();
            Fact {
                label: ui::Line::sanitized(&name),
                value: FactValue::Text(ui::Line::sanitized(&folder)),
            }
        })
        .collect();
    let icon = match preview {
        PreviewState::Ready(_) => preview_image(entry, "File icon"),
        _ => ui::Primitive::from(primitives::IconProps {
            icon: Icon::HeroIcon("document-duplicate".into()),
            size: ui::tokens::IconSize::Lg,
            color: ui::tokens::Color::Text,
            color_in: Default::default(),
            label: None,
        }),
    };
    let mut body = vec![
        icon,
        muted(&count(paths.len(), "file", "files")),
        ui::facts(ui::Facts::new(facts)),
    ];
    let rest = paths.len().saturating_sub(MAX_FILE_FACTS);
    if rest > 0 {
        body.push(muted(&format!(
            "and {}",
            count(rest, "more file", "more files")
        )));
    }
    body
}

/// `n` and the noun in its number: "1 file", "2 files".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn format_icon(format: &str) -> Icon {
    let name = match format {
        "image" => "photo",
        "files" => "folder",
        "html" => "code-bracket",
        "rtf" => "document",
        _ => "document-text",
    };
    Icon::HeroIcon(name.into())
}

fn format_label(format: &str) -> String {
    match format {
        "text" => "Text".to_owned(),
        "image" => "Image".to_owned(),
        "files" => "Files".to_owned(),
        "html" => "HTML".to_owned(),
        "rtf" => "Rich Text".to_owned(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// The capture time the database stores (`2026-11-01T10:00:00.000Z`) in
/// seconds since the epoch; `None` for a stamp that does not parse.
pub(super) fn unix_seconds(captured_at: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(captured_at)
        .ok()
        .map(|time| time.timestamp())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
