// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsPort`, the gadgets model's way into core's gadget host.
//!
//! There is no call to turn a gadget on or off: the switch writes
//! `enabled.<id>` through `SettingsModel`, the one settings writer, and
//! the host reacts to that key.

use std::collections::BTreeMap;
use std::path::PathBuf;
use torchsnap_core::wasm::manifest::GadgetId;
use torchsnap_ui_kit::Slot;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use torchsnap_core::gadget_host::LoadFailure;
use torchsnap_core::gadget_source::source::GadgetSourceKind;
use torchsnap_core::gadgets::{PrefixClaim, SettingsActionReply};

/// What a settings page's stats item shows: a display-only tree of
/// primitives.
pub type StatsTree = torchsnap_ui_kit::Primitive<String>;
use torchsnap_core::settings::page::SettingsPage;
use torchsnap_core::wasm::manifest::{GadgetIcon, PermissionsDef};

use super::PortError;
use crate::ports::launcher::{OpenRefused, ViewSession, ViewSink};
use crate::views::activation::UserActivation;

/// How Settings present one gadget. Fixed for the process: the host's
/// gadget list does not change after start.
#[derive(Debug, Clone)]
pub struct GadgetDescription {
    pub id: GadgetId,
    pub name: String,
    pub description: String,
    pub icon: GadgetIconRef,
    /// `None` for native gadgets, which have the app's version.
    pub version: Option<String>,
    pub source: GadgetSourceKind,
    /// What a WASM gadget's manifest grants; `None` for native gadgets
    /// and for gadgets that ask for nothing.
    pub permissions: Option<PermissionsDef>,
    /// The bound of a WASM gadget's SQL database; `None` without one.
    pub database_bytes: Option<u64>,
    pub settings_page: Option<SettingsPage>,
}

/// Where a gadget's icon comes from.
#[derive(Debug, Clone)]
pub enum GadgetIconRef {
    /// An Iconify name of a native gadget, such as `heroicons:cog-8-tooth`.
    Iconify(&'static str),
    /// What a WASM gadget's manifest names.
    Manifest(GadgetIcon),
}

/// A file the user picked for a gadget's `file` item, as the host keeps
/// it: a copy in the gadget's data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedFile {
    /// The name the file had where the user picked it.
    pub name: String,
    /// The length of the copy in bytes.
    pub size: u64,
    /// When the copy was made, in Unix milliseconds.
    pub picked_at: i64,
}

/// Something about the gadgets changed in the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GadgetsChange {
    /// The enable failures, crashes, problems or running gadgets changed.
    StatusChanged,
    /// Changes were missed; read everything again.
    Resync,
}

pub trait GadgetsPort: Send + Sync + 'static {
    /// Every gadget Settings list, in the host's order. Internal gadgets
    /// that are always on (commands, system commands) are left out.
    fn list(&self) -> Vec<GadgetDescription>;

    fn changes(&self) -> BoxStream<'static, GadgetsChange>;

    /// Why gadgets that are turned on failed to start, by gadget id.
    fn enable_failures(&self) -> BTreeMap<GadgetId, String>;

    /// Why gadgets that crashed were turned off, by gadget id. A crash
    /// switches the gadget off in the settings; the cause stays here
    /// until the gadget is turned on again or the app restarts.
    fn crashes(&self) -> BTreeMap<GadgetId, String>;

    /// What gadgets that run reported as wrong, by gadget id. The note
    /// stays until the gadget is turned off, crashes or starts again.
    fn problems(&self) -> BTreeMap<GadgetId, String>;

    /// What the host itself says about gadgets, by gadget id: the texts
    /// of its notes in the order of their kind. Unlike `problems`, a note
    /// can outlive the gadget being turned off.
    fn host_notes(&self) -> BTreeMap<GadgetId, Vec<String>>;

    /// The prefixes the gadget `id` claims while it runs, each with the
    /// gadget that owns it instead when this one lost it. Empty while the
    /// gadget is off.
    fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim>;

    /// The gadgets the loader skipped at start: their source could not be
    /// opened or the host could not register them. Fixed for the process.
    fn load_failures(&self) -> Vec<LoadFailure>;

    /// Starts a gadget that failed to start again. Blocks while the
    /// gadget's `enable()` runs.
    fn retry_enable(&self, id: &GadgetId) -> Result<(), PortError>;

    /// The bytes of the image file a WASM gadget's manifest names as its
    /// icon, read from the gadget's source. `None` for a gadget whose
    /// icon is not an image file, an unknown gadget and an unreadable
    /// file. Blocks while the file is read.
    fn icon_image(&self, id: &GadgetId) -> Option<Vec<u8>>;

    /// The tree of the stats item `item` of a gadget's settings page, as
    /// the host's check took it: display only.
    fn stats(&self, id: &GadgetId, item: &str) -> BoxFuture<'static, Result<StatsTree, PortError>>;

    /// Runs the action item `item` of a gadget's settings page.
    fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>>;

    /// Copies the file at `from`, which the user picked for the `file` item
    /// with the settings key `key`, to `${gadget-data}/files/<key>` of the
    /// gadget `id`. The copy is made in one rename, so a failure keeps the
    /// copy that was there. Blocks while the file is copied.
    fn store_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
        from: PathBuf,
    ) -> BoxFuture<'static, Result<PickedFile, PortError>>;

    /// Deletes the copy of the `file` item `key` of the gadget `id`. A copy
    /// that is not there counts as deleted.
    fn remove_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
    ) -> BoxFuture<'static, Result<(), PortError>>;

    // The calls of a `view` item of a gadget's settings page. Each changes
    // the host's session table and returns at once, as the launcher's
    // view calls do, so the page makes them on the main thread.

    /// Opens the gadget `id`'s view `view` for a view item of its settings
    /// page. Its messages go to `sink`. The gadget may hold one such
    /// session per item beside the view it shows in the launcher.
    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused>;

    /// Runs the action in `slot` of the actionable at `path` of the view's
    /// tree `version`, as the user's key press or click `activation` asked.
    /// `false` when the host dropped it: the version, the action or the
    /// session is gone.
    fn activate_settings_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: UserActivation,
    ) -> bool;

    /// The page painted the view's tree `version`.
    fn report_settings_view_painted(&self, session: &ViewSession, version: u64);

    /// Opens link `index` of the markdown at `path` of the view's tree
    /// `version`, as `activation` asked. `false` when the host dropped it.
    fn open_settings_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        activation: UserActivation,
    ) -> bool;

    /// Ends the view's session.
    fn close_settings_view(&self, session: &ViewSession);
}
