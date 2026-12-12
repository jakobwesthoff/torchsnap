// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a downloaded archive came from, for the install review. The
//! system records it, where it does, when the archive is downloaded;
//! [`ProvenanceSource`] reads it. An archive without a record gets a
//! review without a provenance line.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub download_url: Option<String>,
    pub referrer_url: Option<String>,
    /// The app that downloaded the file, e.g. `Safari`.
    pub downloaded_by: Option<String>,
}

/// Reads where a downloaded archive came from.
pub trait ProvenanceSource: Send + Sync {
    /// Where `archive` was downloaded from, or `None` when nothing is
    /// known about it.
    fn provenance(&self, archive: &Path) -> Option<Provenance>;
}

/// A source that knows nothing, for queues whose archives were never
/// downloaded, such as in tests and headless runs.
pub struct NoProvenance;

impl ProvenanceSource for NoProvenance {
    fn provenance(&self, _archive: &Path) -> Option<Provenance> {
        None
    }
}
