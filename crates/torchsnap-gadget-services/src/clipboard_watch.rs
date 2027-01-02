// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard watch that all gadgets share: one watch of the system, one
//! queue of copies and a note on the gadgets when the watch cannot start.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use torchsnap_base::blob::{Blob, MemoryBlob};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_ui::clipboard::{CopyQueue, encode_paths};
use torchsnap_gadget_ui::limits::{MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES};

use crate::host_api::clipboard::{ClipContent, ClipFormat, ClipboardChange, WatchHandle};
use crate::host_api::gadget_status::{HostNoteKind, HostNotes};
use crate::host_api::host::SystemServices;

/// One watch of the clipboard for all gadgets that want to hear of it. It is
/// open exactly while somebody subscribes.
///
/// `watch` is held while the system is asked to open or close the watch,
/// which can wait for a running callback. `state` is held for moments only,
/// never while the system or a gadget is called, and the callback takes
/// nothing else.
pub struct ClipboardWatchService {
    system: Arc<dyn SystemServices>,
    state: Mutex<State>,
    watch: Mutex<Option<WatchHandle>>,
    /// The longest list of files a copy keeps.
    file_list_bound: u64,
}

#[derive(Default)]
struct State {
    subscribers: BTreeMap<GadgetId, Subscriber>,
    waiting: CopyQueue<GadgetId, Arc<SharedChange>>,
    /// How many subscriptions there have been.
    subscriptions: u64,
}

struct Subscriber {
    /// Which subscription of the gadget this is.
    serial: u64,
    notes: HostNotes,
    changed: Changed,
}

/// Called with the number of each copy a subscriber may take.
type Changed = Arc<dyn Fn(u64) + Send + Sync>;

/// One copy as every gadget that hears of it gets it.
pub struct SharedChange {
    /// Never empty, each format at most once.
    pub contents: Vec<SharedItem>,
    pub transient: bool,
    pub auto_generated: bool,
    pub source_app: Option<String>,
}

/// One format of a copy.
pub struct SharedItem {
    pub format: ClipFormat,
    pub content: Arc<dyn Blob>,
}

/// Dropping it ends the subscription, settles every waiting copy for the
/// gadget and clears the note. The drop waits for nothing.
#[must_use = "dropping the subscription ends it"]
pub struct ClipboardSubscription {
    service: Arc<ClipboardWatchService>,
    gadget: GadgetId,
    serial: u64,
}

impl ClipboardWatchService {
    pub fn new(system: Arc<dyn SystemServices>) -> Arc<Self> {
        Self::with_bounds(system, MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES)
    }

    /// The service with its bounds on what waits together and on one list
    /// of files.
    fn with_bounds(
        system: Arc<dyn SystemServices>,
        waiting_bound: u64,
        file_list_bound: u64,
    ) -> Arc<Self> {
        Arc::new(Self {
            system,
            state: Mutex::new(State {
                waiting: CopyQueue::with_bound(waiting_bound),
                ..State::default()
            }),
            watch: Mutex::default(),
            file_list_bound,
        })
    }

    /// Subscribes `gadget`. A subscription it still has ends here, and the
    /// later drop of that one does nothing.
    /// `changed` gets the number of the copy its event stands for.
    pub fn subscribe(
        self: &Arc<Self>,
        gadget: GadgetId,
        notes: HostNotes,
        changed: Arc<dyn Fn(u64) + Send + Sync>,
    ) -> ClipboardSubscription {
        let (serial, replaced) = {
            let mut state = self.state();
            state.subscriptions += 1;
            let serial = state.subscriptions;
            // Copies that waited for an earlier subscription are not for
            // this one.
            state.waiting.leave(&gadget);
            let subscriber = Subscriber {
                serial,
                notes,
                changed,
            };
            (serial, state.subscribers.insert(gadget.clone(), subscriber))
        };
        // Dropped after the lock, as its `changed` belongs to the caller.
        drop(replaced);
        self.update_watch_soon();
        ClipboardSubscription {
            service: Arc::clone(self),
            gadget,
            serial,
        }
    }

    /// The oldest copy `gadget` still needs.
    pub fn take(&self, gadget: &GadgetId) -> Option<Arc<SharedChange>> {
        self.state().waiting.take(gadget)
    }

    /// `gadget` has had its chance at every copy up to number `through`.
    pub fn settle(&self, gadget: &GadgetId, through: u64) {
        self.state().waiting.settle(gadget, through);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the clipboard state not poisoned")
    }

    /// The watch's callback: queues `change` for every subscriber of this
    /// moment and tells each.
    fn deliver(&self, change: ClipboardChange) {
        // No gadget hears of these, and their contents are empty anyway.
        // An own write is no copy of the user and leaves no record either.
        if change.origin.own_write {
            return;
        }
        let source_app = change.origin.source_app.clone();
        let source_app = source_app.as_deref().unwrap_or("unknown");
        if change.origin.concealed {
            log::debug!(source_app = source_app; "Passed over a clipboard copy marked as secret");
            return;
        }
        // The formats by name only: no record holds what was copied.
        let formats = log::log_enabled!(log::Level::Debug).then(|| {
            let names: Vec<String> = change
                .contents
                .iter()
                .map(|content| format!("{:?}", content.format()))
                .collect();
            names.join(", ")
        });
        let Some(copy) = SharedChange::of(change, self.file_list_bound) else {
            log::debug!("Passed over a clipboard copy: it has no format a gadget can take");
            return;
        };
        let bytes = copy
            .contents
            .iter()
            .map(|item| item.content.size_bytes())
            .sum();
        if let Some(formats) = formats {
            log::debug!(
                formats = formats.as_str(),
                size_bytes = bytes,
                source_app = source_app;
                "Noticed a clipboard copy"
            );
        }

        let (pushed, listeners) = {
            let mut state = self.state();
            let needed_by = state.subscribers.keys().cloned().collect();
            let listeners: Vec<Changed> = state
                .subscribers
                .values()
                .map(|subscriber| Arc::clone(&subscriber.changed))
                .collect();
            (
                state.waiting.push(Arc::new(copy), bytes, needed_by),
                listeners,
            )
        };
        for changed in listeners {
            changed(pushed.number);
        }
        for missed_by in pushed.missed_by {
            let gadgets: Vec<&str> = missed_by.iter().map(GadgetId::as_str).collect();
            log::warn!(
                gadgets = gadgets.join(", ").as_str(); "Dropped a waiting clipboard copy to stay within the bound; missed by: {}",
                gadgets.join(", ")
            );
        }
    }

    /// Runs [`Self::update_watch`] on the blocking pool, as opening and
    /// closing the watch can block.
    fn update_watch_soon(self: &Arc<Self>) {
        let service = Arc::clone(self);
        drop(torchsnap_base::runtime::spawn_blocking(move || {
            service.update_watch();
        }));
    }

    /// Opens the watch if somebody subscribes and none runs, closes it if
    /// nobody does.
    ///
    /// A watch that ends by itself, as on X11 when the connection to the
    /// server is lost for good, leaves its handle here. No new watch is
    /// opened and no note appears until every subscriber has left once or
    /// Torchsnap restarts.
    ///
    /// Whoever changes who subscribes runs this afterwards, and it looks at
    /// the subscribers of the moment it runs. So the watch ends up right in
    /// whatever order these runs happen.
    fn update_watch(self: &Arc<Self>) {
        let mut watch = self.watch.lock().expect("the clipboard watch not poisoned");
        if self.state().subscribers.is_empty() {
            // The drop waits for a running callback, which takes `state`
            // only.
            *watch = None;
            return;
        }
        if watch.is_some() {
            return;
        }
        // The callback holds the service weakly, so the service and the
        // handle it keeps do not keep each other alive. At quit, with a
        // copy arriving in that moment, the upgraded `Arc` can be the last:
        // the service then drops inside its own callback, and the watch's
        // thread hangs until the process ends.
        let service = Arc::downgrade(self);
        let opened = self.system.watch_clipboard(Box::new(move |change| {
            if let Some(service) = service.upgrade() {
                service.deliver(change);
            }
        }));
        // The notes are written under `state`, so a gadget that left gets
        // none.
        let state = self.state();
        let notes = state
            .subscribers
            .values()
            .map(|subscriber| &subscriber.notes);
        match opened {
            Ok(handle) => {
                *watch = Some(handle);
                for notes in notes {
                    notes.clear(
                        HostNoteKind::ClipboardWatch,
                        "Torchsnap watches the clipboard",
                    );
                }
            }
            Err(error) => {
                let text = format!("Torchsnap cannot watch the clipboard: {}", error.reported());
                for notes in notes {
                    notes.set(HostNoteKind::ClipboardWatch, text.clone());
                }
            }
        }
    }
}

impl SharedChange {
    /// `None` when no format of `change` can be handed to a gadget.
    fn of(change: ClipboardChange, file_list_bound: u64) -> Option<Self> {
        let contents: Vec<SharedItem> = change
            .contents
            .into_iter()
            .filter_map(|content| SharedItem::of(content, file_list_bound))
            .collect();
        (!contents.is_empty()).then_some(Self {
            contents,
            transient: change.origin.transient,
            auto_generated: change.origin.auto_generated,
            source_app: change.origin.source_app,
        })
    }
}

impl SharedItem {
    fn of(content: ClipContent, file_list_bound: u64) -> Option<Self> {
        let format = content.format();
        let bytes = match content {
            ClipContent::Text(text) | ClipContent::Html(text) | ClipContent::Rtf(text) => {
                text.into_bytes()
            }
            ClipContent::Files(paths) => {
                let Some(paths) = paths
                    .iter()
                    .map(|path| path.to_str())
                    .collect::<Option<Vec<_>>>()
                else {
                    log::warn!("Left out the copied files: one path is not UTF-8");
                    return None;
                };
                let list = encode_paths(&paths);
                if list.len() as u64 > file_list_bound {
                    log::warn!(
                        bytes = list.len() as u64, limit = file_list_bound; "Left out the copied files: their list is over {} MiB",
                        file_list_bound / (1024 * 1024)
                    );
                    return None;
                }
                list
            }
            ClipContent::Image { bytes, .. } => bytes,
        };
        Some(Self {
            format,
            content: Arc::new(MemoryBlob::new(bytes)),
        })
    }
}

impl Drop for ClipboardSubscription {
    fn drop(&mut self) {
        // Dropped after the lock, as its `changed` belongs to the caller.
        let subscriber;
        {
            let mut state = self.service.state();
            // A later subscription of the gadget may have taken its place.
            if state
                .subscribers
                .get(&self.gadget)
                .is_none_or(|current| current.serial != self.serial)
            {
                return;
            }
            subscriber = state.subscribers.remove(&self.gadget);
            state.waiting.leave(&self.gadget);
            if let Some(subscriber) = &subscriber {
                subscriber.notes.clear(
                    HostNoteKind::ClipboardWatch,
                    "The gadget no longer watches the clipboard",
                );
            }
        }
        drop(subscriber);
        self.service.update_watch_soon();
    }
}

#[cfg(test)]
#[path = "clipboard_watch_tests.rs"]
mod tests;
