// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsPort` over core's `GadgetHost` and the WASM source registry.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use torchsnap_ui_kit::Slot;

use anyhow::Context as _;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use tokio::sync::broadcast;
use torchsnap_core::error::SharedError;
use torchsnap_core::gadget_host::{GadgetHost, LoadFailure};
use torchsnap_core::gadget_source::source::{GadgetSource, GadgetSourceKind};
use torchsnap_core::gadget_source::source_registry::GadgetSourceRegistry;
use torchsnap_core::gadgets::{self, GadgetMetadata, PrefixClaim, SettingsActionReply};
use torchsnap_core::host::HostEvent;
use torchsnap_core::settings::page::SettingsPage;
use torchsnap_core::wasm::manifest::{GadgetIcon, GadgetId, Manifest};

use crate::adapters::launcher::forward_view_messages;
use crate::bridge::pump::{self, Broadcast};
use crate::ports::PortError;
use crate::ports::gadgets::{
    GadgetDescription, GadgetIconRef, GadgetsChange, GadgetsPort, PickedFile, StatsTree,
};
use crate::ports::launcher::{OpenRefused, ViewSession, ViewSink};
use crate::shared::gadget_icon;
use crate::views::activation::UserActivation;
use torchsnap_core::views::{OpenView, SessionId};
use torchsnap_gadget_ui::Surface;

/// The native gadgets Settings list. The commands and system-commands
/// gadgets have no metadata: they are internal and always on.
fn native_metadata() -> [GadgetMetadata; 3] {
    [
        gadgets::app_launcher::metadata(),
        gadgets::clipboard::metadata(),
        gadgets::system_preferences::metadata(),
    ]
}

pub struct CoreGadgets {
    host: Arc<GadgetHost>,
    registry: GadgetSourceRegistry,
    /// The host's events, as `HostServices::emit` sends them.
    events: broadcast::Sender<HostEvent>,
    /// `gadget-home` of the app data directory: each gadget's `${gadget-data}`
    /// is a folder in it.
    gadget_home: PathBuf,
}

impl CoreGadgets {
    pub fn new(
        host: Arc<GadgetHost>,
        registry: GadgetSourceRegistry,
        events: broadcast::Sender<HostEvent>,
        app_data_dir: &Path,
    ) -> Self {
        Self {
            host,
            registry,
            events,
            gadget_home: app_data_dir.join("gadget-home"),
        }
    }

    /// Where the copy of a `file` item's file lives:
    /// `${gadget-data}/files/<key>`. A key that is no plain name would
    /// leave the folder, so it has no place.
    fn picked_file_path(&self, id: &GadgetId, key: &str) -> Result<PathBuf, PortError> {
        let plain = !key.is_empty()
            && !key.starts_with('.')
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        if !plain {
            return Err(PortError::new(format!("\"{key}\" is no name for a file")));
        }
        Ok(self.gadget_home.join(id.as_str()).join("files").join(key))
    }
}

/// Describes each gadget of `sources` that Settings list, sorted by name.
pub(crate) fn describe(
    sources: HashMap<GadgetId, GadgetSourceKind>,
    manifests: &HashMap<GadgetId, Manifest>,
    mut pages: HashMap<GadgetId, SettingsPage>,
) -> Vec<GadgetDescription> {
    let natives = native_metadata();
    let mut described: Vec<GadgetDescription> = sources
        .into_iter()
        .filter_map(|(id, source)| {
            let settings_page = pages.remove(&id);
            if let Some(manifest) = manifests.get(&id) {
                return Some(GadgetDescription {
                    name: manifest.gadget.name.clone(),
                    description: manifest.gadget.description.clone(),
                    icon: GadgetIconRef::Manifest(manifest.gadget.icon.clone()),
                    version: Some(manifest.gadget.version.clone()),
                    source,
                    permissions: manifest.permissions.clone(),
                    database_bytes: torchsnap_install::review::database_bytes(manifest),
                    settings_page,
                    id,
                });
            }
            let native = natives.iter().find(|native| native.id == id.as_str())?;
            Some(GadgetDescription {
                name: native.label.to_owned(),
                description: native.description.to_owned(),
                icon: GadgetIconRef::Iconify(native.icon),
                version: None,
                source,
                permissions: None,
                database_bytes: None,
                settings_page,
                id,
            })
        })
        .collect();
    described.sort_by_key(|gadget| gadget.name.to_lowercase());
    described
}

/// The host events the gadgets model reacts to.
fn gadgets_change(item: Broadcast<HostEvent>) -> Option<GadgetsChange> {
    match item {
        Broadcast::Item(HostEvent::GadgetStatusChanged) => Some(GadgetsChange::StatusChanged),
        Broadcast::Item(HostEvent::ShortcutProblemsChanged) => None,
        Broadcast::Lagged(_) => Some(GadgetsChange::Resync),
    }
}

/// The bytes of the image `source`'s manifest names as its icon: a file
/// of the gadget, or the payload of a `data:` URL.
fn icon_bytes(source: &dyn GadgetSource) -> Option<Vec<u8>> {
    let GadgetIcon::Asset(path) = &source.manifest().gadget.icon else {
        return None;
    };
    if path.starts_with("emoji:") {
        return None;
    }
    if path.starts_with("data:") {
        return gadget_icon::data_url_bytes(path).or_else(|| {
            log::warn!("the icon of the gadget is no base64 image data URL within the size limit");
            None
        });
    }
    // The icon limit also bounds the read, so an entry that expands
    // beyond it fails instead of filling memory.
    source
        .read_file_capped(path, gadget_icon::MAX_FILE_BYTES as u64)
        .inspect_err(|error| log::warn!("reading the icon file {path} failed: {error:#}"))
        .ok()
}

/// The icon file of the gadget `id` in `registry`.
fn registry_icon(registry: &GadgetSourceRegistry, id: &GadgetId) -> Option<Vec<u8>> {
    // The lock is released before the read: a source may be slow.
    let source = registry
        .read()
        // Entries are inserted whole, so a poisoned map is intact.
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .cloned()?;
    icon_bytes(source.as_ref())
}

impl GadgetsPort for CoreGadgets {
    fn list(&self) -> Vec<GadgetDescription> {
        let manifests: HashMap<GadgetId, Manifest> = self
            .registry
            .read()
            // A writer that panicked left the map itself intact: entries
            // are inserted whole.
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(id, source)| (id.clone(), source.manifest().clone()))
            .collect();
        describe(
            self.host.gadget_sources(),
            &manifests,
            self.host.settings_pages(),
        )
    }

    fn changes(&self) -> BoxStream<'static, GadgetsChange> {
        pump::broadcast_stream(self.events.subscribe())
            .filter_map(|item| async move { gadgets_change(item) })
            .boxed()
    }

    fn enable_failures(&self) -> BTreeMap<GadgetId, String> {
        self.host.enable_failures()
    }

    fn crashes(&self) -> BTreeMap<GadgetId, String> {
        self.host.crashes()
    }

    fn problems(&self) -> BTreeMap<GadgetId, String> {
        self.host.problems()
    }

    fn host_notes(&self) -> BTreeMap<GadgetId, Vec<String>> {
        self.host
            .host_notes()
            .into_iter()
            .map(|(id, notes)| (id, notes.into_iter().map(|note| note.text).collect()))
            .collect()
    }

    fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim> {
        self.host.prefixes(id)
    }

    fn load_failures(&self) -> Vec<LoadFailure> {
        self.host.load_failures().to_vec()
    }

    fn retry_enable(&self, id: &GadgetId) -> Result<(), PortError> {
        self.host.retry_enable(id).map_err(start_failure)
    }

    fn icon_image(&self, id: &GadgetId) -> Option<Vec<u8>> {
        registry_icon(&self.registry, id)
    }

    fn stats(&self, id: &GadgetId, item: &str) -> BoxFuture<'static, Result<StatsTree, PortError>> {
        let host = self.host.clone();
        let (id, item) = (id.clone(), item.to_owned());
        let job = torchsnap_core::runtime::spawn_blocking(move || host.stats(&id, &item));
        answer_of(job).boxed()
    }

    fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>> {
        let host = self.host.clone();
        let (id, item) = (id.clone(), item.to_owned());
        let job = torchsnap_core::runtime::spawn_blocking(move || host.settings_action(&id, &item));
        answer_of(job).boxed()
    }

    fn store_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
        from: PathBuf,
    ) -> BoxFuture<'static, Result<PickedFile, PortError>> {
        let to = match self.picked_file_path(id, key) {
            Ok(to) => to,
            Err(error) => return async move { Err(error) }.boxed(),
        };
        let name = from
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let job = torchsnap_core::runtime::spawn_blocking(move || {
            let size = torchsnap_core::file_copy::copy_atomically(&from, &to)
                .context("copy the file into the gadget's data")?;
            Ok::<_, anyhow::Error>(PickedFile {
                name,
                size,
                picked_at: torchsnap_core::time::now_unix_ms(),
            })
        });
        answer_of(job).boxed()
    }

    fn remove_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
    ) -> BoxFuture<'static, Result<(), PortError>> {
        let to = match self.picked_file_path(id, key) {
            Ok(to) => to,
            Err(error) => return async move { Err(error) }.boxed(),
        };
        let job = torchsnap_core::runtime::spawn_blocking(move || {
            torchsnap_core::file_copy::remove_copy(&to).context("delete the copy of the file")
        });
        answer_of(job).boxed()
    }

    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        let (core_sink, messages) = tokio::sync::mpsc::unbounded_channel();
        let request = OpenView {
            view: view.to_owned(),
            surface: Surface::Settings,
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        };
        let session = self.host.open_view(id, request, core_sink)?;
        forward_view_messages(messages, sink);
        Ok(ViewSession {
            gadget: id.clone(),
            id: session.0,
        })
    }

    fn activate_settings_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: UserActivation,
    ) -> bool {
        self.host.activate_view(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            slot,
            activation.stamp(),
        )
    }

    fn report_settings_view_painted(&self, session: &ViewSession, version: u64) {
        self.host
            .report_view_painted(&session.gadget, SessionId(session.id), version);
    }

    fn open_settings_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        activation: UserActivation,
    ) -> bool {
        self.host
            .open_view_link(
                &session.gadget,
                SessionId(session.id),
                version,
                path,
                index,
                activation.stamp(),
            )
            .is_ok()
    }

    fn close_settings_view(&self, session: &ViewSession) {
        self.host.close_view(&session.gadget, SessionId(session.id));
    }
}

/// What the page reads of a gadget call that ran on the blocking pool.
async fn answer_of<T, E>(
    job: impl std::future::Future<Output = Result<anyhow::Result<T>, E>>,
) -> Result<T, PortError>
where
    E: std::error::Error + Send + Sync + 'static,
{
    match job.await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(error)) => Err(answer_failure(error)),
        Err(error) => Err(lost_answer(error)),
    }
}

/// The enable that did not start the gadget.
fn start_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not start", error)
}

/// A gadget call that ended in an error.
fn answer_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not answer", error)
}

/// A gadget call whose job did not finish.
fn lost_answer(error: impl std::error::Error + Send + Sync + 'static) -> PortError {
    PortError::caused_by("The gadget did not answer", SharedError::new(error))
}

#[cfg(test)]
#[path = "gadgets_tests.rs"]
mod tests;
