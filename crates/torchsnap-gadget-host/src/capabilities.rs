// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget may use: the context its capabilities are built from, and
//! the capabilities built for what it requests.

use crate::GadgetHost;
use std::sync::Arc;
use torchsnap_base::app_dirs::{AppDirs, gadget_database_path, gadget_home_dir};
use torchsnap_base::paths::PlatformPaths;
use torchsnap_base::settings::SettingsStore;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_status::HostNotes;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

/// Bundled runtime context for building gadget capabilities.
///
/// Host-internal: gadgets never see this struct. The app builds it
/// when it starts and passes it to `register_with_caps` and
/// `initialize`. The capabilities that call the system get
/// the host services from the [`GadgetHost`] itself.
pub struct ProvisioningContext {
    pub dirs: Arc<AppDirs>,
    /// The directories of `dirs` that a gadget's rules can name. The
    /// install review checks the rules against the same value.
    pub paths: Arc<PlatformPaths>,
    pub store: Arc<dyn SettingsStore>,
    pub frecency: Arc<FrecencyStore>,
    pub icon_cache: Arc<IconCache>,
    pub metadata_service: Arc<WebsiteMetadataService>,
    /// How long the migrations of one open of a gadget's database may run.
    /// The app passes [`MIGRATION_TIMEOUT`].
    pub migration_limit: std::time::Duration,
    /// What running a gadget's program differs in per system.
    pub command_profile: torchsnap_gadget_services::caps::CommandProfile,
}

impl Clone for ProvisioningContext {
    fn clone(&self) -> Self {
        Self {
            dirs: Arc::clone(&self.dirs),
            paths: Arc::clone(&self.paths),
            store: Arc::clone(&self.store),
            frecency: Arc::clone(&self.frecency),
            icon_cache: Arc::clone(&self.icon_cache),
            metadata_service: Arc::clone(&self.metadata_service),
            migration_limit: self.migration_limit,
            command_profile: self.command_profile.clone(),
        }
    }
}

/// How long a gadget's database migrations may run. A quit cuts them
/// between statements and inside a statement that loops, and nothing else
/// does: the gadget's switch waits for them. A migration that rebuilds a
/// large database gets its time.
pub const MIGRATION_TIMEOUT: std::time::Duration = torchsnap_storage::LONG_SQL_TIMEOUT;

impl GadgetHost {
    /// Build `ProvisionedCaps` from a list of capability requests.
    ///
    /// The host is the single authority: it reads the requests,
    /// constructs each cap from the provisioning context, and
    /// returns the bundle. Gadgets never build their own caps.
    ///
    /// `source_path` is the gadget's archive/source root. Without one, a
    /// `PathResolver` gets a `gadget_archive` pointing to an empty path.
    pub(crate) fn build_provisioned_caps(
        &self,
        gadget_id: &GadgetId,
        requests: &[torchsnap_gadget_services::caps::CapRequest],
        ctx: &ProvisioningContext,
        source_path: Option<&std::path::Path>,
        notes: &HostNotes,
    ) -> anyhow::Result<Arc<torchsnap_gadget_services::caps::ProvisionedCaps>> {
        use anyhow::Context;
        use std::path::PathBuf;
        use torchsnap_base::paths::GadgetPaths;
        use torchsnap_base::settings::GadgetSettings;
        use torchsnap_gadget_services::caps::*;
        use torchsnap_gadget_services::host_api::frecency::GadgetFrecency;

        let mut caps = ProvisionedCaps::default();

        // Build GadgetPaths if any request needs path resolution
        // (PathResolver, Filesystem, or Command all require it).
        let needs_paths = requests.iter().any(|r| {
            matches!(
                r,
                CapRequest::PathResolver
                    | CapRequest::Filesystem { .. }
                    | CapRequest::Command { .. }
            )
        });

        let gadget_paths = needs_paths.then(|| GadgetPaths {
            platform: Arc::clone(&ctx.paths),
            gadget_data: gadget_home_dir(&ctx.dirs.app_data_dir, gadget_id),
            gadget_archive: source_path.map(PathBuf::from).unwrap_or_default(),
        });

        for request in requests {
            match request {
                CapRequest::Opener { permissions } => {
                    caps.opener = Some(Arc::new(OpenerCap::from_services(
                        Arc::clone(&self.system),
                        permissions.clone(),
                    )));
                }
                CapRequest::Http { permissions } => {
                    caps.http = Some(Arc::new(HttpCap::from_permissions(permissions)));
                }
                CapRequest::Filesystem { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Filesystem requested");
                    let fs_cap = FilesystemCap::new(&permissions.read, paths, &ctx.dirs.own_dirs())
                        .context("compile filesystem patterns")?;
                    let fs_cap = if permissions.pick {
                        fs_cap.with_file_picker(Arc::clone(&self.shell))
                    } else {
                        fs_cap
                    };
                    caps.filesystem = Some(Arc::new(fs_cap));
                }
                CapRequest::Command { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Command requested");
                    let own_dirs = ctx.dirs.own_dirs();
                    let cmd_cap =
                        CommandCap::new(permissions, paths, &own_dirs, ctx.command_profile.clone())
                            .context("compile command rules")?
                            .with_console(notes.console().clone());
                    caps.command = Some(Arc::new(cmd_cap));
                }
                CapRequest::SqlStorage { config } => {
                    let db_path = gadget_database_path(&ctx.dirs.app_data_dir, gadget_id);
                    // The database is opened, and migrated, by each
                    // instance as the gadget starts, not here: provisioning
                    // runs for every installed gadget while the app starts,
                    // whether the gadget is on or off.
                    caps.sql_storage = Some(Arc::new(
                        SqlStorageCap::new(db_path, config.migrations.clone(), ctx.migration_limit)
                            .with_database_bound(config.max_bytes)
                            .with_host_notes(notes.clone()),
                    ));
                }
                CapRequest::Clipboard => {
                    let system = Arc::clone(&self.system);
                    caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(
                        move |contents, marks| system.write_clipboard(contents, marks),
                    ))));
                }
                CapRequest::ClipboardWatch => {
                    caps.clipboard_watch = Some(Arc::new(ClipboardWatchCap::new(
                        Arc::clone(&self.clipboard_watch),
                        gadget_id.clone(),
                    )));
                }
                CapRequest::WebsiteMetadata => {
                    caps.website_metadata = Some(Arc::new(WebsiteMetadataCap::new(Arc::clone(
                        &ctx.metadata_service,
                    ))));
                }
                CapRequest::IconCache => {
                    caps.icon_cache = Some(Arc::clone(&ctx.icon_cache));
                }
                CapRequest::Settings => {
                    caps.settings = Some(Arc::new(GadgetSettings::new(
                        Arc::clone(&ctx.store),
                        gadget_id,
                    )));
                }
                CapRequest::Frecency => {
                    caps.frecency = Some(Arc::new(GadgetFrecency::new(
                        Arc::clone(&ctx.frecency),
                        gadget_id,
                    )));
                }
                CapRequest::AppCommands { permissions } => {
                    caps.app_commands = Some(Arc::new(AppCommandsCap::new(
                        Arc::clone(&self.shell),
                        permissions.clone(),
                    )));
                }
                CapRequest::DarkMode => {
                    caps.dark_mode = Some(Arc::new(DarkModeCap::new(Arc::clone(&self.system))));
                }
                CapRequest::Launchables { permissions } => {
                    caps.launchables = Some(Arc::new(LaunchablesCap::new(
                        Arc::clone(&self.system),
                        permissions.clone(),
                    )));
                }
                CapRequest::SystemActions { permissions } => {
                    caps.system_actions = Some(Arc::new(SystemActionsCap::new(
                        Arc::clone(&self.system),
                        permissions.clone(),
                    )));
                }
                CapRequest::PathResolver => {
                    let paths = gadget_paths
                        .clone()
                        .expect("GadgetPaths built when PathResolver requested");
                    caps.path_resolver = Some(Arc::new(PathResolverCap::new(paths)));
                }
            }
        }

        Ok(Arc::new(caps))
    }
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
