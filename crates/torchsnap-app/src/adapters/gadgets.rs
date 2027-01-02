// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsPort` over core's `GadgetHost` and the registry of
//! gadget sources.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use torchsnap_base::error::SharedError;
use torchsnap_gadget_host::{GadgetHost, LoadFailure};
use torchsnap_gadget_manifest::{GadgetIcon, GadgetId, Manifest};
use torchsnap_gadget_services::gadget_source::source::{GadgetSource, GadgetSourceKind};
use torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry;
use torchsnap_gadget_services::host_api::gadget_contract::{GadgetMessage, PrefixClaim};
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatus;

use crate::adapters::launcher::open_core_view;
use crate::bridge::pump;
use crate::ports::PortError;
use crate::ports::activation::UserActivation;
use crate::ports::gadgets::{GadgetDescription, GadgetsPort, StatsTree};
use crate::ports::launcher::{OpenRefused, OpenView, ViewHandle, ViewSink};
use crate::services::gadget_icon;
use torchsnap_gadget_ui::Surface;

pub struct CoreGadgets {
    host: Arc<GadgetHost>,
    registry: GadgetSourceRegistry,
}

impl CoreGadgets {
    pub fn new(host: Arc<GadgetHost>, registry: GadgetSourceRegistry) -> Self {
        Self { host, registry }
    }
}

/// Describes each gadget of `sources` that Settings list, sorted by name.
/// `is_always_on` says which of them the user can't turn off.
pub(crate) fn describe(
    sources: HashMap<GadgetId, GadgetSourceKind>,
    manifests: &HashMap<GadgetId, Manifest>,
    is_always_on: impl Fn(&GadgetId) -> bool,
) -> Vec<GadgetDescription> {
    let mut described: Vec<GadgetDescription> = sources
        .into_iter()
        .filter_map(|(id, source)| {
            let Some(manifest) = manifests.get(&id) else {
                log::warn!(gadget:% = id; "Left a gadget out of Settings: it has no description");
                return None;
            };
            Some(GadgetDescription {
                name: manifest.gadget.name.clone(),
                description: manifest.gadget.description.clone(),
                icon: manifest.gadget.icon.clone(),
                version: manifest.gadget.version.clone(),
                source,
                always_on: is_always_on(&id),
                permissions: manifest.permissions.clone(),
                database_bytes: torchsnap_install::review::database_bytes(manifest),
                settings_page: manifest.settings_page.clone(),
                id,
            })
        })
        .collect();
    described.sort_by_key(|gadget| gadget.name.to_lowercase());
    described
}

/// The bytes of the image `source`'s manifest names as its icon: a file
/// of the gadget, or the payload of a `data:` URL.
fn icon_bytes(source: &dyn GadgetSource) -> Option<Vec<u8>> {
    let path = match &source.manifest().gadget.icon {
        GadgetIcon::Asset(path) => path,
        GadgetIcon::Data(url) => {
            return gadget_icon::data_url_bytes(url).or_else(|| {
                log::warn!(
                    "Could not use the icon of a gadget: it is no base64 image data URL within the size limit"
                );
                None
            });
        }
        GadgetIcon::Hero(_) | GadgetIcon::Emoji(_) => return None,
    };
    // The icon limit also bounds the read, so an entry that expands
    // beyond it fails instead of filling memory.
    source
        .read_file_capped(path, gadget_icon::MAX_FILE_BYTES as u64)
        .inspect_err(|error| log::warn!(path:% = path, reason:% = format_args!("{error:#}"); "Could not read the icon file {path}: {error:#}"))
        .ok()
}

/// The icon file of the gadget `id` in `registry`.
fn registry_icon(registry: &GadgetSourceRegistry, id: &GadgetId) -> Option<Vec<u8>> {
    icon_bytes(registry.get(id)?.as_ref())
}

impl GadgetsPort for CoreGadgets {
    fn list(&self) -> Vec<GadgetDescription> {
        let manifests: HashMap<GadgetId, Manifest> = self
            .registry
            .iter()
            .map(|(id, source)| (id.clone(), source.manifest().clone()))
            .collect();
        describe(self.host.gadget_sources(), &manifests, |id| {
            self.host.is_always_on(id)
        })
    }

    fn status(&self) -> BTreeMap<GadgetId, GadgetStatus> {
        self.host.status().borrow().clone()
    }

    fn status_changes(&self) -> BoxStream<'static, BTreeMap<GadgetId, GadgetStatus>> {
        pump::watch_stream(self.host.status()).boxed()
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
        let job = torchsnap_base::runtime::spawn_blocking(move || {
            host.stats(&id, &item).map_err(answer_failure)
        });
        answer_of(job).boxed()
    }

    fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
        activation: UserActivation,
    ) -> BoxFuture<'static, Result<(), PortError>> {
        let host = self.host.clone();
        let (id, item) = (id.clone(), item.to_owned());
        let job = torchsnap_base::runtime::spawn_blocking(move || {
            host.settings_action(&id, &item, Some(activation.stamp()))
                .map_err(action_failure)
        });
        answer_of(job).boxed()
    }

    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        let request = OpenView {
            view: view.to_owned(),
            surface: Surface::Settings,
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        };
        open_core_view(&self.host, id, request, sink)
    }
}

/// What the page reads of a gadget call that ran on the blocking pool.
async fn answer_of<T, E>(
    job: impl std::future::Future<Output = Result<Result<T, PortError>, E>>,
) -> Result<T, PortError>
where
    E: std::error::Error + Send + Sync + 'static,
{
    job.await.unwrap_or_else(|error| Err(lost_answer(error)))
}

/// The enable that did not start the gadget.
fn start_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not start", error)
}

/// A gadget call that ended in an error.
fn answer_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not answer", error)
}

/// A settings action that failed. What the gadget says about it stands
/// alone on the page.
fn action_failure(error: anyhow::Error) -> PortError {
    match error.downcast::<GadgetMessage>() {
        Ok(message) => PortError::new(message.0),
        Err(error) => answer_failure(error),
    }
}

/// A gadget call whose job did not finish.
fn lost_answer(error: impl std::error::Error + Send + Sync + 'static) -> PortError {
    PortError::caused_by("The gadget did not answer", SharedError::new(error))
}

#[cfg(test)]
#[path = "gadgets_tests.rs"]
mod tests;
