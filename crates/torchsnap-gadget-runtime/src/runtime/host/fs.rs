// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// FS host import — thin bridge
//
// Delegates to `FilesystemCap` for permission checking and
// I/O. This module provides only the `From` impls between
// native cap types and WIT types, plus the `Host` trait impl
// that routes through the capability.
// =========================================================

use wasmtime::component::Resource;
use wasmtime::error::Context as _;

use crate::bindings;
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};
use torchsnap_gadget_services::caps::{FileMetadata, FilesystemCapError, OpenedFile, PickCapError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work};

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<FilesystemCapError> for bindings::torchsnap::host::filesystem::FsError {
    fn from(e: FilesystemCapError) -> Self {
        use bindings::torchsnap::host::filesystem::FsError;
        match e {
            FilesystemCapError::Denied(msg) => FsError::Denied(msg),
            FilesystemCapError::InvalidPath(msg) => FsError::InvalidPath(msg),
            FilesystemCapError::NotFound => FsError::NotFound,
            FilesystemCapError::Io(source) => FsError::Io(source.to_string()),
            FilesystemCapError::NotAFile => FsError::NotAFile,
            FilesystemCapError::TooLarge { limit } => FsError::TooLarge(limit),
            FilesystemCapError::Dataless => FsError::NotDownloaded,
            error @ FilesystemCapError::TooManyOpen { .. } => FsError::Other(error.to_string()),
        }
    }
}

impl From<FileMetadata> for bindings::torchsnap::host::filesystem::FileMetadata {
    fn from(m: FileMetadata) -> Self {
        Self {
            size_bytes: m.size,
            modified_unix_ms: m.modified_unix_ms,
            is_symlink: m.is_symlink,
        }
    }
}

// =========================================================
// Readers
//
// A reader is the open file in the instance's resource table. The
// reps are kept so the end of the instance closes them: the cap's
// count of open readers is per gadget and outlives the instance.
// =========================================================

/// Internal entry stored in the wasmtime `ResourceTable`.
pub struct FileReaderEntry {
    file: OpenedFile,
}

impl GadgetState {
    /// Closes the readers the guest left open. The instance's end calls it,
    /// so the places of the gadget's open readers are free for the next.
    pub(crate) fn drain_file_readers(&mut self) {
        for rep in std::mem::take(&mut self.file_reader_reps) {
            let resource: Resource<FileReaderEntry> = Resource::new_own(rep);
            torchsnap_base::best_effort::discard(
                self.wasi_table.delete(resource),
                "a reader the guest already dropped is not in the table",
            );
        }
    }
}

impl bindings::torchsnap::host::filesystem::HostFileReader for GadgetState {
    fn size_bytes(&mut self, reader: Resource<FileReaderEntry>) -> u64 {
        self.wasi_table
            .get(&reader)
            .map_or(0, |entry| entry.file.size())
    }

    fn modified_unix_ms(&mut self, reader: Resource<FileReaderEntry>) -> i64 {
        self.wasi_table
            .get(&reader)
            .map_or(0, |entry| entry.file.modified_unix_ms())
    }

    fn read_at(
        &mut self,
        reader: Resource<FileReaderEntry>,
        offset: u64,
        max_bytes: u32,
    ) -> Result<Vec<u8>, bindings::torchsnap::host::filesystem::FsError> {
        use bindings::torchsnap::host::filesystem::FsError;
        let Ok(entry) = self.wasi_table.get(&reader) else {
            return Err(FsError::Other("the reader is closed".to_owned()));
        };
        let read = entry.file.read_at(offset, max_bytes);
        self.logged("gadget.cap.filesystem", "read_at", read)
            .map_err(FsError::from)
    }

    fn drop(&mut self, reader: Resource<FileReaderEntry>) -> wasmtime::Result<()> {
        let rep = reader.rep();
        self.file_reader_reps.retain(|&held| held != rep);
        self.wasi_table.delete(reader)?;
        Ok(())
    }
}

// =========================================================
// Host trait impl
// =========================================================

/// What the record says when the gadget was provisioned without a
/// filesystem capability.
const NO_PERMISSION: &str = "the gadget has no filesystem permission";

/// A view's call refuses a file that is not downloaded: the launcher waits
/// for the call, and the download may take minutes. Every other call reads
/// it, waiting as long as it takes.
fn refuses_dataless(export: Option<super::super::limits::GuestExport>) -> bool {
    export.is_some_and(super::super::limits::GuestExport::is_ui)
}

impl bindings::torchsnap::host::filesystem::Host for GadgetState {
    fn read(
        &mut self,
        path: String,
    ) -> Result<Vec<u8>, bindings::torchsnap::host::filesystem::FsError> {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            self.log_cap_error("gadget.cap.filesystem", "read_file", &NO_PERMISSION);
            return Err(bindings::torchsnap::host::filesystem::FsError::Denied(path));
        };

        let read = filesystem.read_file(&path, refuses_dataless(self.current_export));
        self.logged("gadget.cap.filesystem", "read_file", read)
            .map_err(bindings::torchsnap::host::filesystem::FsError::from)
    }

    fn exists(&mut self, path: String) -> bool {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            return false;
        };

        filesystem.file_exists(&path)
    }

    fn metadata(
        &mut self,
        path: String,
    ) -> Result<
        bindings::torchsnap::host::filesystem::FileMetadata,
        bindings::torchsnap::host::filesystem::FsError,
    > {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            self.log_cap_error("gadget.cap.filesystem", "metadata", &NO_PERMISSION);
            return Err(bindings::torchsnap::host::filesystem::FsError::Denied(path));
        };

        let metadata = filesystem.metadata(&path);
        self.logged("gadget.cap.filesystem", "metadata", metadata)
            .map(bindings::torchsnap::host::filesystem::FileMetadata::from)
            .map_err(bindings::torchsnap::host::filesystem::FsError::from)
    }

    fn open_read(
        &mut self,
        path: String,
    ) -> wasmtime::Result<
        Result<Resource<FileReaderEntry>, bindings::torchsnap::host::filesystem::FsError>,
    > {
        use bindings::torchsnap::host::filesystem::FsError;
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            self.log_cap_error("gadget.cap.filesystem", "open_read", &NO_PERMISSION);
            return Ok(Err(FsError::Denied(path)));
        };

        let opened = filesystem.open_reader(&path, refuses_dataless(self.current_export));
        let file = match self.logged("gadget.cap.filesystem", "open_read", opened) {
            Ok(file) => file,
            Err(error) => return Ok(Err(FsError::from(error))),
        };
        // The resource table may be full: the gadget's call ends, as for
        // a SQL handle.
        let reader = self
            .wasi_table
            .push(FileReaderEntry { file })
            .context("open a file reader")?;
        self.file_reader_reps.push(reader.rep());
        Ok(Ok(reader))
    }

    fn start_pick_file(&mut self, extensions: Vec<String>) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let Some(filesystem) = self.caps().filesystem.clone() else {
            self.log_cap_error(PICK_TARGET, "start_pick_file", &NO_PERMISSION);
            return Err(StartError::Denied(NO_PERMISSION.to_owned()));
        };
        let started = filesystem.start_pick(extensions);
        let delivered = self
            .logged(PICK_TARGET, "start_pick_file", started)
            .map_err(|error| match error {
                PickCapError::Denied => StartError::Denied(error.guest_message()),
                PickCapError::PanelOpen => StartError::Busy(error.guest_message()),
                _ => StartError::Other(error.guest_message()),
            })?;
        // The cap's own task holds the sender, so the panel stays marked as
        // open if this request is cancelled and the receiver dropped.
        let work = Work::new(
            Kind::Pick,
            async move { Outcome::Pick(delivered.await.unwrap_or(Err(PickCapError::PanelLost))) },
            Stop::Drop,
        );
        self.start_request(&table, work, owner)
    }

    fn take_pick_file(
        &mut self,
        request: RequestId,
    ) -> wasmtime::Result<
        Option<
            Result<
                Option<bindings::torchsnap::host::filesystem::PickedFile>,
                bindings::torchsnap::host::filesystem::PickError,
            >,
        >,
    > {
        use bindings::torchsnap::host::filesystem::{PickError, PickedFile};
        let Some(table) = self.table_for_take().cloned() else {
            return Ok(None);
        };
        let Some(Outcome::Pick(outcome)) = table.take(request, Kind::Pick) else {
            return Ok(None);
        };
        let picked = match outcome {
            Ok(None) => return Ok(Some(Ok(None))),
            Ok(Some(picked)) => picked,
            Err(error) => {
                self.log_cap_error(PICK_TARGET, "pick_file", &error);
                return Ok(Some(Err(match error {
                    PickCapError::WrongExtension { .. } => {
                        PickError::WrongExtension(error.guest_message())
                    }
                    _ => PickError::Other(error.guest_message()),
                })));
            }
        };
        // The resource table may be full: the gadget's call ends, as for
        // `open-read`.
        let reader = self
            .wasi_table
            .push(FileReaderEntry { file: picked.file })
            .context("take a picked file")?;
        self.file_reader_reps.push(reader.rep());
        Ok(Some(Ok(Some(PickedFile {
            name: picked.name,
            reader,
        }))))
    }
}

const PICK_TARGET: &str = "gadget.cap.filesystem";

#[cfg(test)]
#[path = "fs_tests.rs"]
mod tests;
