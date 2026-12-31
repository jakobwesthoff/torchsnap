// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's warnings about pictures of stored blobs.

use torchsnap_gadget_ui::limits::MAX_STORED_IMAGE_BYTES;
use torchsnap_gadget_ui::ui::{Primitive, primitives::ImageSource};

use super::host::sql_storage::blob_size;
use super::state;

/// Warns in the host's words about each picture of `tree` that the host
/// shows as a placeholder because of its blob, once per key.
pub(super) fn warn_about_blobs<M>(tree: &Primitive<M>) {
    let mut named = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Image(image) = node
            && let ImageSource::Blob(key) = &image.source
        {
            named.push(key.clone());
        }
    });
    for key in named {
        if let Some(refusal) = refusal_of(blob_size(&key))
            && state::with(|state| state.warned_blobs.insert(key.clone()))
        {
            crate::warn!("A picture shows the placeholder: its blob {key:?} {refusal}");
        }
    }
}

/// Why the host shows no picture of a blob of `size` bytes, where `None` is
/// a blob that is not stored.
fn refusal_of(size: Option<u64>) -> Option<String> {
    match size {
        None => Some("is not stored".to_owned()),
        Some(size) if size > MAX_STORED_IMAGE_BYTES => Some(format!(
            "has {size} bytes, over the 64 MiB a picture may have"
        )),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blob_is_refused_when_it_is_missing_or_over_64_mib() {
        assert_eq!(refusal_of(None).as_deref(), Some("is not stored"));
        assert_eq!(refusal_of(Some(64 * 1024 * 1024)), None);
        assert_eq!(
            refusal_of(Some(64 * 1024 * 1024 + 1)).as_deref(),
            Some("has 67108865 bytes, over the 64 MiB a picture may have")
        );
    }
}
