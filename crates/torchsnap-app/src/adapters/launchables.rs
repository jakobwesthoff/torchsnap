// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The applications and the settings pages behind the `launchables`
//! interface of gadgets: the platform finds and opens them and draws their
//! icons.
//!
//! A gadget gets an id and an icon reference for each, both hashes. What an
//! id opens and what a reference draws stays here, so no path and no id of
//! the system is taken from a gadget.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::SystemTime;

use anyhow::Context as _;
use tokio::sync::oneshot;
use torchsnap_base::best_effort::discard;
use torchsnap_base::error::Chain;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::LaunchableKind;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::host::{HostError, HostLaunchable};
use torchsnap_gadget_services::images::icons::{IconCache, TemplateIcon, source_changed_at};
use torchsnap_platform::{
    AppDiscovery, AppLauncher, DiscoveredApp, IconImage, Icons, OpenLimit, Platform,
    PlatformResult, SettingsPane, SystemSettings,
};
use torchsnap_storage::StorageKey;
use torchsnap_ui_kit::text::is_blank;

use super::system::{ICON_SIZE, decode_icon};

/// The folders of the icon cache, one per kind. They carry the ids of the
/// gadgets that list the applications and the settings pages, though the
/// host draws these icons for every gadget with the `launchables`
/// permission. The icons of existing profiles sit under these names.
static APPLICATION_ICONS: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("app-torchsnap-launcher").expect("a literal that follows the id rule")
});
static SETTINGS_PANE_ICONS: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("app-torchsnap-system-preferences").expect("a literal that follows the id rule")
});

fn icon_folder(kind: LaunchableKind) -> &'static GadgetId {
    match kind {
        LaunchableKind::Application => &APPLICATION_ICONS,
        LaunchableKind::SettingsPane => &SETTINGS_PANE_ICONS,
    }
}

/// The cache key of an icon whose `source` is drawn from `theme`: a theme
/// change leaves the icons of the old theme behind as stale keys, which the
/// next list deletes.
fn icon_key(source: &str, theme: Option<&str>) -> StorageKey {
    match theme {
        None => StorageKey::new(source),
        Some(theme) => StorageKey::new(&format!("{source}:{theme}")),
    }
}

/// What a row shows until the picture of its launchable is drawn.
fn glyph(kind: LaunchableKind) -> EntryIcon {
    EntryIcon::Hero(match kind {
        LaunchableKind::Application => "rocket-launch".to_owned(),
        LaunchableKind::SettingsPane => "cog-6-tooth".to_owned(),
    })
}

/// The id a gadget gets for `system_id`. A hash fits the key of a row,
/// whatever text the system uses.
fn launchable_id(system_id: &str) -> String {
    StorageKey::new(system_id).to_string()
}

/// What an id opens.
#[derive(Debug, Clone)]
enum Target {
    /// The application at this path.
    Application(PathBuf),
    /// This pane of the system settings.
    SettingsPane(SettingsPane),
}

/// One launchable a scan found, with what the host keeps of it.
struct Found {
    launchable: HostLaunchable,
    target: Target,
    /// The file the icon is drawn from.
    icon_source: PathBuf,
    icon_key: StorageKey,
    icon_source_changed_at: Option<SystemTime>,
}

/// What the host keeps of one kind.
#[derive(Default)]
struct Listed {
    targets: HashMap<String, Target>,
    /// Every reference handed out: the glyph of the kind until its picture
    /// is drawn.
    icons: HashMap<String, EntryIcon>,
}

/// Lists, opens and draws the launchables for every gadget.
pub struct PlatformLaunchables {
    apps: Arc<dyn AppDiscovery>,
    launcher: Arc<dyn AppLauncher>,
    panes: Arc<dyn SystemSettings>,
    icons: Arc<dyn Icons>,
    icon_cache: Arc<IconCache>,
    applications: Mutex<Listed>,
    settings_panes: Mutex<Listed>,
}

impl PlatformLaunchables {
    /// The services of `platform`, with the drawn icons kept in
    /// `icon_cache`.
    pub fn new(platform: &Platform, icon_cache: Arc<IconCache>) -> Self {
        Self {
            apps: Arc::clone(&platform.app_discovery),
            launcher: Arc::clone(&platform.app_launcher),
            panes: Arc::clone(&platform.system_settings),
            icons: Arc::clone(&platform.icons),
            icon_cache,
            applications: Mutex::default(),
            settings_panes: Mutex::default(),
        }
    }

    /// Lists `kind` on a thread of its own. The answer comes before the
    /// icons are drawn, and `icon_drawn` is called for each picture that
    /// takes the place of a glyph afterwards.
    pub fn start_list(
        self: &Arc<Self>,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
    ) -> oneshot::Receiver<Result<Vec<HostLaunchable>, HostError>> {
        let (answer, receiver) = oneshot::channel();
        let launchables = Arc::clone(self);
        // A thread the system refuses drops the sender, which the receiver
        // reports.
        if let Err(error) = std::thread::Builder::new()
            .name(format!("list-{}", kind.name()))
            .spawn(move || launchables.list(kind, icon_drawn, answer))
        {
            log::warn!(kind = kind.name(), reason:% = error; "Could not start to list the {} kind: {error}", kind.name());
        }
        receiver
    }

    /// Opens what `id` of `kind` stands for in the last list of that kind.
    pub fn open(&self, kind: LaunchableKind, id: &str, limit: &OpenLimit) -> Result<(), HostError> {
        let target = self.listed(kind).targets.get(id).cloned();
        let opened = match target {
            Some(Target::Application(path)) => self.launcher.launch(&path, limit),
            Some(Target::SettingsPane(pane)) => self.panes.open(&pane, limit),
            // The id is text of a gadget, which stays out of the message.
            None => {
                return Err(HostError::Launchables(
                    format!("the last list of the {} kind holds no such id", kind.name()).into(),
                ));
            }
        };
        opened.map_err(|error| HostError::Launchables(error.into()))
    }

    /// The icon behind `reference`, `None` for one no list handed out.
    pub fn icon(&self, reference: &str) -> Option<EntryIcon> {
        [LaunchableKind::Application, LaunchableKind::SettingsPane]
            .into_iter()
            .find_map(|kind| self.listed(kind).icons.get(reference).cloned())
    }

    fn list(
        &self,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
        answer: oneshot::Sender<Result<Vec<HostLaunchable>, HostError>>,
    ) {
        let found = match self.scan(kind) {
            Ok(found) => found,
            Err(error) => {
                log::warn!(kind = kind.name(), reason:% = Chain(&error); "Could not list the {} kind: {}", kind.name(), Chain(&error));
                discard(
                    answer.send(Err(HostError::Launchables(error.into()))),
                    "the gadget may be gone",
                );
                return;
            }
        };
        // Unused files go before the answer: a list that starts while this
        // one still draws can then not lose an icon to it.
        let references: HashSet<StorageKey> =
            found.iter().map(|entry| entry.icon_key.clone()).collect();
        self.icon_cache.cleanup(icon_folder(kind), &references);
        self.replace(kind, &found);
        discard(
            answer.send(Ok(found
                .iter()
                .map(|entry| entry.launchable.clone())
                .collect())),
            "the gadget may be gone",
        );
        for entry in &found {
            let Some(icon) = self.draw(kind, entry) else {
                continue;
            };
            let mut listed = self.listed(kind);
            // Still listed and without its picture: only then something
            // changes.
            if let Some(shown @ EntryIcon::Hero(_)) = listed.icons.get_mut(&entry.launchable.icon) {
                *shown = icon;
                drop(listed);
                icon_drawn();
            }
        }
    }

    /// Everything of `kind` the platform finds. An entry with a blank name
    /// is left out, as one blank title refuses a whole catalog, and so is
    /// one whose id an earlier entry has.
    fn scan(&self, kind: LaunchableKind) -> PlatformResult<Vec<Found>> {
        let theme = self.icons.icon_theme();
        let theme = theme.as_deref();
        let found: Vec<Found> = match kind {
            LaunchableKind::Application => self
                .apps
                .applications()?
                .into_iter()
                .map(|app| {
                    let DiscoveredApp {
                        id,
                        name,
                        path,
                        keywords,
                    } = app;
                    let key = icon_key(&path.display().to_string(), theme);
                    Found {
                        launchable: HostLaunchable {
                            id: launchable_id(&id),
                            name,
                            keywords,
                            path: Some(path.to_string_lossy().into_owned()),
                            icon: key.to_string(),
                        },
                        target: Target::Application(path.clone()),
                        icon_source_changed_at: source_changed_at(&path),
                        icon_source: path,
                        icon_key: key,
                    }
                })
                .collect(),
            LaunchableKind::SettingsPane => self
                .panes
                .panes()?
                .into_iter()
                .map(|pane| {
                    let target = Target::SettingsPane(pane.clone());
                    let SettingsPane {
                        id,
                        name,
                        keywords,
                        icon_source,
                    } = pane;
                    let key = icon_key(&id, theme);
                    Found {
                        launchable: HostLaunchable {
                            id: launchable_id(&id),
                            name,
                            keywords,
                            path: None,
                            icon: key.to_string(),
                        },
                        icon_source,
                        target,
                        icon_key: key,
                        // System icons don't change between OS updates.
                        icon_source_changed_at: None,
                    }
                })
                .collect(),
        };
        let mut ids = HashSet::new();
        Ok(found
            .into_iter()
            .filter(|entry| {
                !is_blank(&entry.launchable.name) && ids.insert(entry.launchable.id.clone())
            })
            .collect())
    }

    /// Takes `found` as the list of `kind`. A reference that stays keeps its
    /// picture, so a list without news asks for no refresh.
    fn replace(&self, kind: LaunchableKind, found: &[Found]) {
        let mut listed = self.listed(kind);
        let icons = found
            .iter()
            .map(|entry| {
                let reference = entry.launchable.icon.clone();
                let shown = listed.icons.get(&reference).cloned();
                (reference, shown.unwrap_or_else(|| glyph(kind)))
            })
            .collect();
        listed.icons = icons;
        listed.targets = found
            .iter()
            .map(|entry| (entry.launchable.id.clone(), entry.target.clone()))
            .collect();
    }

    /// The picture or the template icon of `entry`, from the icon cache or
    /// drawn into it. A template icon is never cached, so the platform is
    /// asked for it on every list. `None` when the icon failed, which the
    /// icon cache logs.
    fn draw(&self, kind: LaunchableKind, entry: &Found) -> Option<EntryIcon> {
        let source = &entry.icon_source;
        let mut template = None;
        let cached = self.icon_cache.ensure_icon(
            icon_folder(kind),
            &entry.icon_key,
            entry.icon_source_changed_at,
            || match self
                .icons
                .file_icon(source, ICON_SIZE)
                .with_context(|| format!("draw the icon of {}", source.display()))?
            {
                IconImage::Png(png) => decode_icon(&png, source).map(Some),
                IconImage::TemplateIcon(svg) => {
                    template = Some(svg);
                    Ok(None)
                }
            },
        );
        template
            .and_then(TemplateIcon::new)
            .map(EntryIcon::Template)
            .or(cached.map(EntryIcon::Cached))
    }

    fn listed(&self, kind: LaunchableKind) -> MutexGuard<'_, Listed> {
        match kind {
            LaunchableKind::Application => &self.applications,
            LaunchableKind::SettingsPane => &self.settings_panes,
        }
        .lock()
        .expect("never poisoned: nothing under the lock panics")
    }
}

/// An adapter for a test of the host services that lists nothing, so it
/// draws no icon and its cache directory stays unused.
#[cfg(test)]
pub(crate) fn unused(platform: &Platform) -> Arc<PlatformLaunchables> {
    let icon_cache = Arc::new(IconCache::new(PathBuf::from("unused-icon-cache")));
    Arc::new(PlatformLaunchables::new(platform, icon_cache))
}

#[cfg(test)]
#[path = "launchables_tests.rs"]
mod tests;
