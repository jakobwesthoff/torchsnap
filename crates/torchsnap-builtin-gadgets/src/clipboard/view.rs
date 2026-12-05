// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The clipboard history as a launcher view
//
// The history opens from the catalog entry and from the
// shortcut. It lists the whole history, newest first, beside a
// detail of the selected entry; the host windows the list, so
// the view hands it every entry and the host builds only the
// rows it shows. Every open session reloads when the watcher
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
use torchsnap_gadget_ui::ui::{self, Accessory, Alt, FactValue, ImageRef};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, Sub, View};
use torchsnap_ui_kit::{Action, Icon};

use crate::platform::clipboard::ClipboardPlatform;
use torchsnap_host_api::views::ViewHost;

use super::formats::captured_to_clipboard_contents;
use super::preview::{Preview, PreviewJob, Previews};
use super::schema::{
    ClipboardHistoryEntry, ClipboardListEntry, DISPLAY_TEXT_MAX_CHARS, FormatData,
};
use super::storage::SharedState;

/// The gadget's state while it runs: `enable()` fills it, `disable()`
/// empties it.
pub(super) type StateCell = Arc<Mutex<Option<Arc<SharedState>>>>;

/// Puts contents on the system clipboard. Tests record them instead.
pub(super) type Writer = Arc<dyn Fn(Vec<ClipboardContent>) + Send + Sync>;

/// The most file facts a files detail lists; the host keeps no more facts
/// in one node.
const MAX_FILE_FACTS: usize = 64;

/// How many ready previews the views keep for an entry selected again.
const READY_PREVIEWS: usize = 4;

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
        ready.truncate(READY_PREVIEWS);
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
    entries: Vec<ClipboardListEntry>,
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
    /// the host draws its loading state. A files entry has its icon to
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
                self.entries = entries;
                self.failed = None;
            }
            Err(error) => {
                self.entries.clear();
                self.failed = Some(format!("{error:#}"));
            }
        }
    }

    fn select(&mut self, views: &ClipboardViews, stop: Option<String>) -> Cmd<HistoryMsg> {
        self.detail = None;
        let Some(id) = stop else {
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

    fn empty_state(&self) -> ui::Empty {
        let history_icon = Icon::HeroIcon("clipboard-document-list".into());
        match (&self.failed, &self.filter) {
            (Some(error), _) => ui::empty("Search failed")
                .description(error.as_str())
                .icon(Icon::HeroIcon("exclamation-triangle".into())),
            (None, Some(_)) => ui::empty("No matches found").icon(history_icon),
            (None, None) => ui::empty("Clipboard history is empty")
                .description("Copied text, images and files show up here")
                .icon(history_icon),
        }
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
            entries: Vec::new(),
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
            Event::Selected { stop } => self.select(views, stop),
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

    fn view(&self) -> ui::Node<HistoryMsg> {
        // The whole history, however long: the host builds and sends only
        // the rows it shows.
        let list = ui::list("Clipboard history")
            .items(&self.entries, |entry| entry.id.as_str(), history_row)
            .empty(self.empty_state());
        let detail = self
            .detail
            .as_ref()
            .filter(|detail| !detail.awaits_image())
            .map(detail_tree);
        ui::with_detail(list, detail).into()
    }

    fn subscriptions(&self) -> Sub<HistoryMsg> {
        Sub::selection()
    }
}

fn history_row(entry: &ClipboardListEntry) -> ui::Item<HistoryMsg> {
    // A text that shows nothing is listed by what it holds, and HTML or
    // RTF without text of its own by its format.
    let title = match (&entry.blank, entry.display_text.is_empty()) {
        (Some(blank), _) => blank.title(),
        (None, true) => format_label(&entry.primary_format),
        (None, false) => entry.display_text.clone(),
    };
    let mut row = ui::item(entry.id.as_str(), title).icon(format_icon(&entry.primary_format));
    if let Some(seconds) = unix_seconds(&entry.captured_at) {
        row = row.accessory(Accessory::time(seconds));
    }
    row.primary("Copy to Clipboard", HistoryMsg::Paste(entry.id.clone()))
        // Removing one entry asks nothing.
        .delete(Action::labeled(
            "Remove",
            HistoryMsg::Delete(entry.id.clone()),
        ))
}

fn detail_tree(detail: &Detail) -> ui::Detail<HistoryMsg> {
    let entry = &detail.entry;
    let body: ui::Node<HistoryMsg> = match entry.primary_format.as_str() {
        "image" => image_body(entry, &detail.preview),
        "files" => files_body(entry, &detail.preview),
        _ if !entry.display_text.is_empty() => {
            ui::code(entry.display_text.as_str()).wrap(true).into()
        }
        // HTML or RTF without text of its own shows its markup.
        format => match entry.formats.get(format) {
            Some(FormatData::String { data }) => ui::code(markup_text(data)).wrap(true).into(),
            _ => ui::text("No preview").muted().into(),
        },
    };
    let mut facts = vec![("Type", FactValue::from(format_label(&entry.primary_format)))];
    if let Some(seconds) = unix_seconds(&entry.captured_at) {
        facts.push(("Copied", ui::time(seconds).relative().into()));
    }
    if entry.primary_format == "image"
        && let PreviewState::Ready(preview) = &detail.preview
    {
        let size = format!("{} × {}", preview.width, preview.height);
        facts.push(("Size", size.into()));
    }
    ui::detail(
        entry.id.as_str(),
        ui::vstack()
            .gap(ui::Gap::Medium)
            .child(body)
            .child(ui::divider())
            .child(ui::facts(facts)),
    )
}

/// Markup cut to the length display text is kept at, which is also the
/// most block text the host takes without a repair.
fn markup_text(markup: &str) -> String {
    markup.chars().take(DISPLAY_TEXT_MAX_CHARS).collect()
}

/// The image under the entry's own key, which the host keeps while a tree
/// names it.
fn preview_image(entry: &ClipboardHistoryEntry, preview: &Preview, alt: &str) -> ui::Image {
    ui::image(
        ImageRef::bytes(format!("clip-{}", entry.id), Arc::clone(&preview.png)),
        Alt::text(alt),
    )
}

fn image_body(entry: &ClipboardHistoryEntry, preview: &PreviewState) -> ui::Node<HistoryMsg> {
    match preview {
        PreviewState::Ready(preview) => {
            ui::scroll("preview", preview_image(entry, preview, "Copied image")).into()
        }
        // A pending preview sends no detail at all, see `Detail::awaits_image`.
        PreviewState::None | PreviewState::Pending(_) | PreviewState::Unavailable => {
            ui::text("No preview").muted().into()
        }
    }
}

/// The copied files, each by its name and folder, under their count, and
/// the Finder icon when the copy carries one.
fn files_body(entry: &ClipboardHistoryEntry, preview: &PreviewState) -> ui::Node<HistoryMsg> {
    let paths: Vec<String> = match entry.formats.get("files") {
        Some(FormatData::Json { document }) => {
            serde_json::from_value(document.clone()).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let facts = paths.iter().take(MAX_FILE_FACTS).map(|path| {
        let path = Path::new(path);
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
        let folder = path
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned())
            .unwrap_or_default();
        (name.into_owned(), FactValue::from(folder))
    });
    let mut body = ui::vstack()
        .gap(ui::Gap::Small)
        .child(match preview {
            PreviewState::Ready(icon) => ui::Node::from(preview_image(entry, icon, "File icon")),
            _ => ui::icon(Icon::HeroIcon("document-duplicate".into())).into(),
        })
        .child(ui::text(count(paths.len(), "file", "files")).muted())
        .child(ui::facts(facts));
    let rest = paths.len().saturating_sub(MAX_FILE_FACTS);
    if rest > 0 {
        body =
            body.child(ui::text(format!("and {}", count(rest, "more file", "more files"))).muted());
    }
    ui::scroll("preview", body).into()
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
