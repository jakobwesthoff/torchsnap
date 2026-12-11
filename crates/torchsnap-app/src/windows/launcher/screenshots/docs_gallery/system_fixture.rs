// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The apps and settings panes a docs picture's native gadgets find.
//!
//! The App Launcher and System Settings gadgets list what the platform's
//! discoveries return, and draw the icons of what they list. A scene names
//! the few apps and panes it wants and this module turns them into the
//! discoveries the gadgets run over: the app list is made up, the icons are
//! the ones the system draws for those apps and panes.
//!
//! Only macOS can draw those icons and find the bundles of the panes.
//! Elsewhere [`system`] says so, and a scene that needs them is skipped.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use torchsnap_platform::{
    ApplicationLookup, DiscoveredApp, IconImage, Icons, OpenLimit, PlatformError, PlatformResult,
    SettingsPane, SystemSettings,
};

/// An app the picture lists, as the user's Applications folder would show
/// it. The path is both the subtitle the row shows and the bundle the icon
/// is drawn from.
pub(super) struct FixtureApp {
    pub name: &'static str,
    pub path: &'static str,
}

/// A System Settings pane the picture lists. The id picks the pane's
/// bundle out of the ones the system has, which is where its icon comes
/// from. The name is what the row reads, so the picture does not change
/// with the language of the Mac that renders it.
pub(super) struct FixturePane {
    pub id: &'static str,
    pub name: &'static str,
}

/// What the picture's gadgets find on the made-up system.
pub(super) struct SystemFixture {
    pub apps: &'static [FixtureApp],
    pub panes: &'static [FixturePane],
}

impl SystemFixture {
    /// A system with nothing the gadgets list.
    pub(super) const EMPTY: Self = Self {
        apps: &[],
        panes: &[],
    };

    /// How many icons the gadgets draw when they start: one per app and
    /// one per pane.
    pub(super) fn icon_count(&self) -> usize {
        self.apps.len() + self.panes.len()
    }
}

/// Where a scene gets what only the system knows: the icons, the panes'
/// bundles, where an app is installed and whether it is.
pub(super) struct SystemSource {
    pub icons: Arc<dyn Icons>,
    /// Where the apps that gadgets name by their bundle identifier are, such
    /// as the Amphetamine that Awake draws the icon of.
    pub applications: Arc<dyn ApplicationLookup>,
    pub panes: Arc<dyn SystemSettings>,
    pub installed: fn(&Path) -> bool,
}

/// The macOS the picture is rendered on.
#[cfg(target_os = "macos")]
pub(super) fn system() -> Result<SystemSource, String> {
    use torchsnap_platform::macos::application_lookup::MacApplicationLookup;
    use torchsnap_platform::macos::icons::MacIcons;
    use torchsnap_platform::macos::system::MacSystemInfo;
    use torchsnap_platform::macos::system_settings::MacSystemSettings;
    Ok(SystemSource {
        icons: Arc::new(MacIcons),
        applications: Arc::new(MacApplicationLookup),
        panes: Arc::new(MacSystemSettings::new(Arc::new(MacSystemInfo))),
        installed: Path::exists,
    })
}

/// Other systems draw no app or pane icon and have no system commands, so
/// no picture that shows one can be made there.
#[cfg(not(target_os = "macos"))]
pub(super) fn system() -> Result<SystemSource, String> {
    Err("this system is not macOS".to_owned())
}

impl SystemSource {
    /// A source that draws every icon as `icon` and finds every pane's
    /// bundle where the fixture says, for checking a scene's layout away
    /// from a Mac. Its pictures show no real icon, so they never go into
    /// the site folder.
    pub(super) fn stand_in(fixture: &SystemFixture, icon: Vec<u8>) -> Self {
        let panes = fixture
            .panes
            .iter()
            .map(|pane| SettingsPane {
                id: pane.id.to_owned(),
                name: pane.name.to_owned(),
                keywords: Vec::new(),
                icon_source: PathBuf::from(format!("/stand-in/{}.appex", pane.id)),
            })
            .collect();
        Self {
            icons: Arc::new(OneIcon(icon)),
            applications: Arc::new(NoApplications),
            panes: Arc::new(KnownPanes(panes)),
            installed: |_| true,
        }
    }

    /// The apps and panes `fixture` lists, or what is missing on this
    /// system. A picture with a generic icon in place of the app's would
    /// look right and be wrong, so a missing app or pane fails the scene.
    pub(super) fn resolve(
        &self,
        fixture: &SystemFixture,
    ) -> Result<(Vec<DiscoveredApp>, Vec<SettingsPane>), String> {
        let mut apps = Vec::new();
        for app in fixture.apps {
            let path = PathBuf::from(app.path);
            if !(self.installed)(&path) {
                return Err(format!(
                    "the scene lists {} at {}, which is not installed on this system: \
                     install it or change the scene's apps",
                    app.name, app.path
                ));
            }
            apps.push(DiscoveredApp {
                id: app.path.to_owned(),
                name: app.name.to_owned(),
                path,
                bundle_id: None,
                keywords: Vec::new(),
            });
        }

        let mut panes = Vec::new();
        if !fixture.panes.is_empty() {
            let system_panes = self
                .panes
                .panes()
                .map_err(|error| format!("list the system's settings panes: {error}"))?;
            for wanted in fixture.panes {
                let Some(found) = system_panes.iter().find(|pane| pane.id == wanted.id) else {
                    let known: Vec<&str> =
                        system_panes.iter().map(|pane| pane.id.as_str()).collect();
                    return Err(format!(
                        "the scene lists the settings pane {} ({}), which this system does not \
                         have; the panes it has are: {}",
                        wanted.name,
                        wanted.id,
                        known.join(", ")
                    ));
                };
                panes.push(SettingsPane {
                    id: found.id.clone(),
                    name: wanted.name.to_owned(),
                    keywords: found.keywords.clone(),
                    icon_source: found.icon_source.clone(),
                });
            }
        }
        Ok((apps, panes))
    }
}

/// Draws one picture for every path.
struct OneIcon(Vec<u8>);

impl Icons for OneIcon {
    fn file_icon(&self, _path: &Path, _size: u32) -> PlatformResult<IconImage> {
        Ok(IconImage::Png(self.0.clone()))
    }
}

/// A system that has no app a gadget looks up by its bundle identifier.
struct NoApplications;

impl ApplicationLookup for NoApplications {
    fn path_for_bundle_identifier(&self, _identifier: &str) -> PlatformResult<Option<PathBuf>> {
        Ok(None)
    }
}

/// Panes that are listed as they are.
struct KnownPanes(Vec<SettingsPane>);

impl SystemSettings for KnownPanes {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        Ok(self.0.clone())
    }

    /// The gallery only lists panes; a scene that opens one is a mistake.
    fn open(&self, pane_id: &str, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::failed(
            "SystemSettings::open",
            format!("the gallery opens no pane, asked for {pane_id}"),
        ))
    }
}

/// What the gadgets' icon requests came to.
#[derive(Default)]
pub(super) struct IconLog {
    drawn: AtomicUsize,
    failure: Mutex<Option<String>>,
}

impl IconLog {
    /// How many icons were requested, drawn or not.
    pub(super) fn requested(&self) -> usize {
        self.drawn.load(Ordering::SeqCst)
    }

    /// The first icon the system failed to draw, in words.
    pub(super) fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Logs the icons drawn through it. The gadgets draw their icons on a
/// thread of their own after they start, so the log says when they are
/// done and whether one failed, which the rows alone would show only as
/// a placeholder icon.
pub(super) struct LoggedIcons {
    inner: Arc<dyn Icons>,
    log: Arc<IconLog>,
}

impl LoggedIcons {
    pub(super) fn new(inner: Arc<dyn Icons>) -> (Self, Arc<IconLog>) {
        let log = Arc::new(IconLog::default());
        (
            Self {
                inner,
                log: Arc::clone(&log),
            },
            log,
        )
    }
}

impl Icons for LoggedIcons {
    fn file_icon(&self, path: &Path, size: u32) -> PlatformResult<IconImage> {
        let drawn = self.inner.file_icon(path, size);
        if let Err(error) = &drawn {
            self.log
                .failure
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert_with(|| {
                    format!("the system drew no icon for {}: {error}", path.display())
                });
        }
        self.log.drawn.fetch_add(1, Ordering::SeqCst);
        drawn
    }
}
