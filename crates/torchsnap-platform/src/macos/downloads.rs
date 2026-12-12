// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a downloaded file came from, from two extended attributes macOS
//! browsers set on their downloads: `com.apple.metadata:kMDItemWhereFroms`,
//! a binary plist array holding the download URL and usually the referring
//! page, and `com.apple.quarantine`, a `flags;timestamp;agent;uuid` string
//! that names the downloading app. A file copied without its attributes,
//! or made locally, has neither.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use crate::{DownloadOrigin, Downloads, PlatformResult};

const WHERE_FROMS_ATTRIBUTE: &str = "com.apple.metadata:kMDItemWhereFroms";
const QUARANTINE_ATTRIBUTE: &str = "com.apple.quarantine";

pub struct MacDownloads;

impl Downloads for MacDownloads {
    fn origin(&self, file: &Path) -> PlatformResult<Option<DownloadOrigin>> {
        let mut urls = read_attribute(file, WHERE_FROMS_ATTRIBUTE)
            .map(|bytes| parse_where_froms(&bytes))
            .unwrap_or_default()
            .into_iter();
        let origin = DownloadOrigin {
            download_url: urls.next(),
            referrer_url: urls.next(),
            downloaded_by: read_attribute(file, QUARANTINE_ATTRIBUTE)
                .and_then(|bytes| parse_quarantine(&bytes)),
        };
        Ok((origin != DownloadOrigin::default()).then_some(origin))
    }
}

/// The non-empty strings of a `kMDItemWhereFroms` value, in order.
/// Anything that is not a plist array yields nothing.
fn parse_where_froms(bytes: &[u8]) -> Vec<String> {
    match plist::Value::from_reader(std::io::Cursor::new(bytes)) {
        Ok(plist::Value::Array(values)) => values
            .into_iter()
            .filter_map(|value| value.into_string())
            .filter(|url| !url.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// The agent field of a `com.apple.quarantine` value.
fn parse_quarantine(bytes: &[u8]) -> Option<String> {
    let value = std::str::from_utf8(bytes).ok()?;
    let agent = value.split(';').nth(2)?.trim();
    (!agent.is_empty()).then(|| agent.to_string())
}

/// The raw value of extended attribute `name`, or `None` when the file
/// or the attribute is missing or unreadable.
fn read_attribute(path: &Path, name: &str) -> Option<Vec<u8>> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let name = CString::new(name).ok()?;

    // The attribute can change size between the probe and the read
    // (`ERANGE`), so the pair is retried a few times before giving up.
    for _ in 0..3 {
        // SAFETY: both strings are NUL-terminated and live for the
        // call; a null buffer with size 0 asks only for the length.
        let size =
            unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0, 0, 0) };
        if size < 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        // SAFETY: `buffer` has exactly `buffer.len()` writable bytes.
        let read = unsafe {
            libc::getxattr(
                path.as_ptr(),
                name.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
                0,
            )
        };
        if read >= 0 {
            buffer.truncate(read as usize);
            return Some(buffer);
        }
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::ERANGE) {
            return None;
        }
    }
    None
}

#[cfg(test)]
#[path = "downloads_tests.rs"]
mod tests;
