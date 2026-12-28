// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsPort`, the gadgets model's way into core's gadget host.
//!
//! There is no call to turn a gadget on or off: the switch writes
//! `enabled.<id>` through `SettingsModel`, the one settings writer, and
//! the host reacts to that key.

use std::collections::BTreeMap;
use torchsnap_gadget_manifest::GadgetId;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use torchsnap_gadget_host::LoadFailure;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::gadget_contract::{PrefixClaim, SettingsActionReply};
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatus;

/// What a settings page's stats item shows: a display-only tree of
/// primitives.
pub type StatsTree = torchsnap_ui_kit::Primitive<String>;
use torchsnap_base::settings::page::SettingsPage;
use torchsnap_gadget_manifest::{GadgetIcon, PermissionsDef};

use super::PortError;
use crate::ports::launcher::{OpenRefused, ViewHandle, ViewSink};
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

pub trait GadgetsPort: Send + Sync + 'static {
    /// Every gadget Settings list, in the host's order. Internal gadgets
    /// that are always on (commands, system commands) are left out.
    fn list(&self) -> Vec<GadgetDescription>;

    /// What is wrong with each gadget, by gadget id. A gadget with
    /// nothing to say has no record.
    fn status(&self) -> BTreeMap<GadgetId, GadgetStatus>;

    /// [`GadgetsPort::status`] as it is now and after every change. The
    /// stream also yields when a gadget starts or stops, which decides who
    /// owns a prefix.
    fn status_changes(&self) -> BoxStream<'static, BTreeMap<GadgetId, GadgetStatus>>;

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

    /// Runs the action item `item` of a gadget's settings page for the
    /// user's click on its button.
    fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
        activation: UserActivation,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>>;

    /// Opens the gadget `id`'s view `view` for a view item of its settings
    /// page. Its messages go to `sink`. The gadget may hold one such
    /// session per item beside the view it shows in the launcher. In
    /// memory, as the calls of the returned [`ViewHandle`] are.
    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused>;
}
