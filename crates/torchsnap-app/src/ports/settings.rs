// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SettingsPort`, the settings model's way into core's settings store.

use futures::stream::BoxStream;
use serde_json::Value;
use torchsnap_core::settings::{SettingChange, WriteTag};

use super::PortError;
use crate::bridge::pump::Broadcast;

pub trait SettingsPort: Send + Sync + 'static {
    /// Every stored entry. Cheap: the store keeps them in memory.
    fn entries(&self) -> Vec<(String, Value)>;

    /// Writes one drain of the settings model in order: each value into
    /// the store (`null` removes the key), one save to disk, then one
    /// announcement per key, tagged with `tag`, so the host and other
    /// subscribers react and the caller knows which announcements its own
    /// write caused. The announcements go out also when the save fails,
    /// since the store holds the values in memory either way. Writes never
    /// overlap: a second caller waits for the first. An empty batch is
    /// valid: it saves the store as it is and announces nothing. Blocks
    /// while saving.
    fn write(&self, changes: Vec<(String, Value)>, tag: WriteTag) -> Result<(), PortError>;

    /// The changes announced from now on, by anyone, including the echo
    /// of this port's own writes, which carry their write's tag.
    fn changes(&self) -> BoxStream<'static, Broadcast<SettingChange>>;
}
