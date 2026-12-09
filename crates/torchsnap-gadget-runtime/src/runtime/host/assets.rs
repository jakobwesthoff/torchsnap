// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Assets host import
//
// Per-gadget asset reads, validated by the same
// `validate_gadget_path` guard that governs every other
// gadget-file read on the host side. No permission section
// in the manifest — the guarantee is spatial: paths are
// confined to the gadget root.
// =========================================================

use crate::bindings;
use torchsnap_gadget_services::gadget_source::source;

use super::super::GadgetState;

pub(crate) fn into_assets_io_error(
    e: anyhow::Error,
) -> bindings::torchsnap::host::assets::AssetsError {
    bindings::torchsnap::host::assets::AssetsError::Io(format!("{e:#}"))
}

const TARGET: &str = "gadget.cap.assets";

impl GadgetState {
    /// The error the gadget gets for a failed asset call, after the host
    /// recorded it with its whole chain.
    fn io_failure(
        &self,
        call: &str,
        error: anyhow::Error,
    ) -> bindings::torchsnap::host::assets::AssetsError {
        self.log_cap_error(TARGET, call, &format_args!("{error:#}"));
        into_assets_io_error(error)
    }

    fn invalid_path(
        &self,
        call: &str,
        error: anyhow::Error,
    ) -> bindings::torchsnap::host::assets::AssetsError {
        self.log_cap_error(TARGET, call, &format_args!("{error:#}"));
        bindings::torchsnap::host::assets::AssetsError::InvalidPath(format!("{error:#}"))
    }

    fn no_source(&self, call: &str) -> bindings::torchsnap::host::assets::AssetsError {
        self.log_cap_error(TARGET, call, &NO_SOURCE);
        bindings::torchsnap::host::assets::AssetsError::Other(NO_SOURCE.into())
    }
}

/// What the gadget and the record say when no source is attached.
const NO_SOURCE: &str = "gadget source not set";

impl bindings::torchsnap::host::assets::Host for GadgetState {
    fn read(
        &mut self,
        path: String,
    ) -> Result<Vec<u8>, bindings::torchsnap::host::assets::AssetsError> {
        use bindings::torchsnap::host::assets::AssetsError;

        if let Err(e) = source::validate_gadget_path(&path) {
            return Err(self.invalid_path("read", e));
        }

        let Some(gadget_source) = self.gadget_source.as_ref() else {
            return Err(self.no_source("read"));
        };

        match gadget_source.file_exists(&path) {
            Ok(true) => {}
            Ok(false) => {
                self.log_cap_error(TARGET, "read", &"not found");
                return Err(AssetsError::NotFound);
            }
            Err(e) => return Err(self.io_failure("read", e)),
        }

        gadget_source
            .read_file(&path)
            .map_err(|e| self.io_failure("read", e))
    }

    fn exists(
        &mut self,
        path: String,
    ) -> Result<bool, bindings::torchsnap::host::assets::AssetsError> {
        if let Err(e) = source::validate_gadget_path(&path) {
            return Err(self.invalid_path("exists", e));
        }

        let Some(gadget_source) = self.gadget_source.as_ref() else {
            return Err(self.no_source("exists"));
        };

        gadget_source
            .file_exists(&path)
            .map_err(|e| self.io_failure("exists", e))
    }
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
