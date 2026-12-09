// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Private copies of archives on their way to being installed.
//!
//! The file a user picks, drops or double-clicks stays under their
//! control: it can change between the moment Torchsnap reads its
//! manifest and the moment it is copied into the gadgets directory.
//! Staging copies it once into an app-owned directory and everything
//! after that (the review, the install) works on that copy, so what
//! the user approved is exactly what gets installed.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::Context;

use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_services::gadget_source::source::{ArchiveSource, GadgetSource};

/// Largest archive file accepted for installation. Bundled gadgets
/// are well under 1 MiB, so this leaves wide headroom while bounding
/// how much one request can write into the cache directory. It limits
/// the archive file only; decompressed sizes are a separate concern.
pub const MAX_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct StagingArea {
    dir: PathBuf,
    max_bytes: u64,
}

/// An archive copied into the staging directory, with its parsed
/// manifest. Dropping it leaves the file in place (a queued request
/// may still need it); `discard` removes it.
#[derive(Debug)]
pub struct StagedArchive {
    path: PathBuf,
    manifest: Manifest,
}

impl StagingArea {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            max_bytes: MAX_ARCHIVE_BYTES,
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn with_limit(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Copy `source` into the staging directory, parse the copy and check
    /// that no entry declares more than its size limit and that the WASM
    /// component is present and within its limit. On any failure the
    /// partial copy is removed.
    pub fn stage(&self, source: &Path) -> anyhow::Result<StagedArchive> {
        std::fs::create_dir_all(&self.dir).context("create the install staging directory")?;
        let staged_path = self.dir.join(format!(
            "{}.torchsnap",
            ulid::Ulid::generate().to_string().to_lowercase()
        ));

        let result = self.copy_capped(source, &staged_path).and_then(|()| {
            let archive =
                ArchiveSource::open(&staged_path).context("open the staged gadget archive")?;
            // The header walk comes first: it refuses a component that
            // declares more than its cap before the check below inflates it.
            archive
                .check_entries_within_caps()
                .context("check the staged gadget entries")?;
            archive
                .check_wasm_within_cap()
                .context("check the staged gadget component")?;
            Ok(archive.manifest().clone())
        });

        match result {
            Ok(manifest) => Ok(StagedArchive {
                path: staged_path,
                manifest,
            }),
            Err(e) => {
                torchsnap_base::best_effort::remove_file(&staged_path);
                Err(e)
            }
        }
    }

    /// Copy at most `max_bytes + 1` bytes; reading one byte past the
    /// limit is how an oversized file is detected without trusting its
    /// metadata. `create_new` refuses an existing path, so a file or
    /// symlink already sitting at the staging name is never written
    /// through.
    ///
    /// The source must be a regular file. It is checked on the open
    /// handle, so a file swapped after the check is not read. Opening a
    /// FIFO for reading waits for a writer, so the open does not block;
    /// reading a regular file is unaffected by that.
    fn copy_capped(&self, source: &Path, staged_path: &Path) -> anyhow::Result<()> {
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let input = options.open(source).context("open the gadget archive")?;
        let metadata = input
            .metadata()
            .context("read the metadata of the gadget archive")?;
        if !metadata.is_file() {
            anyhow::bail!("the gadget archive is not a regular file");
        }
        let mut output = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(staged_path)
            .context("create the staged copy")?;
        let copied = std::io::copy(&mut input.take(self.max_bytes + 1), &mut output)
            .context("copy the gadget archive into staging")?;
        if copied > self.max_bytes {
            anyhow::bail!(
                "the gadget archive is larger than the {} MiB limit",
                self.max_bytes / (1024 * 1024)
            );
        }
        Ok(())
    }

    /// Remove everything left in the staging directory. Runs at
    /// startup, when no request can still refer to a staged file.
    pub fn sweep(&self) -> anyhow::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).context("clear the install staging directory"),
        }
    }
}

impl StagedArchive {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn discard(self) {
        torchsnap_base::best_effort::remove_file(&self.path);
    }
}

#[cfg(test)]
#[path = "staging_tests.rs"]
mod tests;
