// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Blobs host import
//
// A blob is an entry in the instance's resource table: the content,
// which the host keeps, and what the entry counts against. Bytes the
// gadget passed in count with its linear memory, as it could hold
// them there as well. Content a service handed over has a bound of
// its own, as it can be far larger than that memory.
// =========================================================

use std::sync::Arc;

use wasmtime::component::Resource;

use torchsnap_base::blob::{Blob, BlobError as ContentError, MemoryBlob};
use torchsnap_gadget_ui::limits::MAX_READ_BYTES;

use super::super::GadgetState;
use super::super::limits::MAX_HELD_BLOB_BYTES;
use crate::bindings::torchsnap::host::blobs::{BlobError, Host, HostBlob};

/// Internal entry stored in the wasmtime `ResourceTable`.
pub struct BlobEntry {
    blob: Arc<dyn Blob>,
    charge: Charge,
    /// The content is read from the gadget's own database.
    stored: bool,
}

/// What an entry counts against, given back when it goes.
enum Charge {
    /// Bytes of the gadget's memory budget.
    GuestMemory(usize),
    /// Bytes of [`MAX_HELD_BLOB_BYTES`].
    Held(u64),
}

/// The bound that ends a call which asks for one more blob. `bound_hit`
/// words it for the user.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BlobBound {
    #[error("the gadget's memory budget has no room for the blob")]
    Memory,
    #[error("the gadget holds too much in blobs")]
    Held,
}

impl GadgetState {
    /// Hands `blob` to the gadget. Fails, which ends the call, when the
    /// instance would keep more than [`MAX_HELD_BLOB_BYTES`] alive.
    pub(crate) fn hold_blob(
        &mut self,
        blob: Arc<dyn Blob>,
    ) -> wasmtime::Result<Resource<BlobEntry>> {
        let bytes = blob.held_bytes();
        let held = self
            .held_blob_bytes
            .checked_add(bytes)
            .filter(|&held| held <= MAX_HELD_BLOB_BYTES)
            .ok_or(BlobBound::Held)?;
        let resource = self.push_blob(BlobEntry {
            blob,
            charge: Charge::Held(bytes),
            stored: false,
        })?;
        self.held_blob_bytes = held;
        Ok(resource)
    }

    /// [`Self::hold_blob`] for a blob of the gadget's own database.
    pub(crate) fn hold_stored_blob(
        &mut self,
        blob: Arc<dyn Blob>,
    ) -> wasmtime::Result<Resource<BlobEntry>> {
        let held = self.hold_blob(blob)?;
        self.wasi_table.get_mut(&held)?.stored = true;
        Ok(held)
    }

    /// The content behind a `borrow<blob>`.
    pub(crate) fn blob(&self, blob: &Resource<BlobEntry>) -> wasmtime::Result<Arc<dyn Blob>> {
        Ok(Arc::clone(&self.wasi_table.get(blob)?.blob))
    }

    /// Drops the blobs the guest left open. The instance's end calls it.
    pub(crate) fn drain_blobs(&mut self) {
        for rep in std::mem::take(&mut self.blob_reps) {
            let resource: Resource<BlobEntry> = Resource::new_own(rep);
            if let Ok(entry) = self.wasi_table.delete(resource) {
                self.release(entry.charge);
            }
        }
    }

    fn push_blob(&mut self, entry: BlobEntry) -> wasmtime::Result<Resource<BlobEntry>> {
        let resource = self.wasi_table.push(entry)?;
        self.blob_reps.push(resource.rep());
        Ok(resource)
    }

    fn release(&mut self, charge: Charge) {
        match charge {
            Charge::GuestMemory(bytes) => self.limiter.release(bytes),
            Charge::Held(bytes) => {
                self.held_blob_bytes = self.held_blob_bytes.saturating_sub(bytes);
            }
        }
    }
}

impl Host for GadgetState {}

impl HostBlob for GadgetState {
    fn new(&mut self, bytes: Vec<u8>) -> wasmtime::Result<Resource<BlobEntry>> {
        let length = bytes.len();
        if !self.limiter.charge(length) {
            return Err(BlobBound::Memory.into());
        }
        // A push that fails ends the instance, and the charge with it.
        self.push_blob(BlobEntry {
            blob: Arc::new(MemoryBlob::new(bytes)),
            charge: Charge::GuestMemory(length),
            stored: false,
        })
    }

    fn size_bytes(&mut self, blob: Resource<BlobEntry>) -> u64 {
        self.blob(&blob).map_or(0, |blob| blob.size_bytes())
    }

    fn read_at(
        &mut self,
        blob: Resource<BlobEntry>,
        offset: u64,
        max_bytes: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, BlobError>> {
        if u64::from(max_bytes) > MAX_READ_BYTES {
            self.log_cap_error(
                "gadget.cap.blobs",
                "read_at",
                &format_args!("too large: one read gives at most {MAX_READ_BYTES} bytes"),
            );
            return Ok(Err(BlobError::TooLarge(MAX_READ_BYTES)));
        }
        if self.wasi_table.get(&blob)?.stored
            && let Some(storage) = &self.sql_storage
            && let Err(refusal) = storage.refuse_rolled_back()
        {
            self.log_cap_error("gadget.cap.blobs", "read_at", &refusal);
            return Ok(Err(BlobError::Other(refusal.to_string())));
        }
        let content = self.blob(&blob)?;
        let read = content.read_at(offset, max_bytes as usize, &self.call_bounds());
        match self.logged("gadget.cap.blobs", "read_at", read) {
            Ok(bytes) => Ok(Ok(bytes)),
            Err(ContentError::Gone) => Ok(Err(BlobError::Gone)),
            // The call ran out of time or the gadget was turned off.
            Err(ContentError::Stopped) => Err(wasmtime::Trap::Interrupt.into()),
            Err(ContentError::Failed(why)) => Ok(Err(BlobError::Other(why))),
        }
    }

    fn drop(&mut self, blob: Resource<BlobEntry>) -> wasmtime::Result<()> {
        let rep = blob.rep();
        self.blob_reps.retain(|&held| held != rep);
        let entry = self.wasi_table.delete(blob)?;
        self.release(entry.charge);
        Ok(())
    }
}

#[cfg(test)]
#[path = "blobs_tests.rs"]
mod tests;
