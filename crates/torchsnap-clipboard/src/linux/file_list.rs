// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! File lists as Linux offers them, and as the history stores them.
//!
//! The URI list coding is copied from clipboard-rs 1.0, pull request #93
//! at revision 480970bc, `src/files.rs` (桃树夭, MIT, see
//! `THIRD-PARTY-NOTICES`), and changed for Torchsnap: a line that is not
//! a local file is dropped instead of failing the whole list, and
//! `x-special/gnome-copied-files` and the JSON of the history are added.
//!
//! Linux offers `file://` URIs; the history stores a JSON array of path
//! strings, as macOS gives them.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// `file://` plus every path byte outside `A-Za-z0-9-._~/`
/// percent-encoded, one URI per line, `\r\n` after each (RFC 2483).
pub(crate) fn encode_uri_list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| format!("{}\r\n", file_uri(path)))
        .collect()
}

/// The paths of the local `file:` lines. Comments, empty lines and any
/// line that is not a local file URI are skipped.
pub(crate) fn decode_uri_list(text: &[u8]) -> Vec<PathBuf> {
    text.split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.is_empty() && !line.starts_with(b"#"))
        .filter_map(local_path)
        .collect()
}

/// Nautilus' and Thunar's type: a first line `copy` or `cut`, then one URI
/// per line. The first line is dropped: the history keeps a copy.
pub(crate) fn decode_gnome_copied_files(text: &[u8]) -> Vec<PathBuf> {
    match text.iter().position(|&byte| byte == b'\n') {
        Some(first_line_end) => decode_uri_list(&text[first_line_end + 1..]),
        None => Vec::new(),
    }
}

/// `copy`, then the URIs, each line ended by `\n` but the last: the bytes
/// Thunar itself offers.
pub(crate) fn encode_gnome_copied_files(paths: &[PathBuf]) -> String {
    std::iter::once("copy".to_owned())
        .chain(paths.iter().map(|path| file_uri(path)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The JSON array of path strings the history stores, or `None` when no
/// path is left. A path that is not UTF-8 cannot be a JSON string; it is
/// dropped and logged. Desktops write UTF-8 file names, so such a path is
/// rare.
pub(crate) fn paths_to_json(paths: &[PathBuf]) -> Option<Vec<u8>> {
    let strings: Vec<&str> = paths
        .iter()
        .filter_map(|path| {
            let text = path.to_str();
            if text.is_none() {
                log::warn!(
                    "drop the file {} from the clipboard change: its path is not UTF-8",
                    path.display()
                );
            }
            text
        })
        .collect();
    if strings.is_empty() {
        return None;
    }
    Some(serde_json::to_vec(&strings).expect("a list of strings always serialises"))
}

/// The paths of a stored JSON array of path strings; nothing for any
/// other JSON.
pub(crate) fn json_to_paths(bytes: &[u8]) -> Vec<PathBuf> {
    match serde_json::from_slice::<Vec<String>>(bytes) {
        Ok(strings) => strings.into_iter().map(PathBuf::from).collect(),
        Err(error) => {
            log::warn!("read the stored file list: {error}");
            Vec::new()
        }
    }
}

fn file_uri(path: &Path) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push('%');
            uri.push(char::from(HEX[usize::from(byte >> 4)]));
            uri.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    uri
}

/// The path of one `file:///path` or `file://localhost/path` line, or
/// `None`. An encoded NUL or slash is refused: neither can stand inside
/// one path component.
fn local_path(line: &[u8]) -> Option<PathBuf> {
    let (scheme, rest) = line.split_at_checked(5)?;
    if !scheme.eq_ignore_ascii_case(b"file:") {
        return None;
    }
    let path = match rest.strip_prefix(b"//") {
        Some(authority) => {
            let slash = authority.iter().position(|&byte| byte == b'/')?;
            if slash != 0 && !authority[..slash].eq_ignore_ascii_case(b"localhost") {
                return None;
            }
            &authority[slash..]
        }
        None => rest,
    };
    if !path.starts_with(b"/")
        || path
            .iter()
            .any(|byte| matches!(byte, b'?' | b'#' | b'\r' | 0))
    {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let mut hex_digit = || {
            bytes
                .next()
                .and_then(|digit| char::from(digit).to_digit(16))
        };
        let high = hex_digit()?;
        let low = hex_digit()?;
        let byte = u8::try_from(high * 16 + low).expect("two hex digits make one byte");
        if byte == 0 || byte == b'/' {
            return None;
        }
        decoded.push(byte);
    }
    Some(PathBuf::from(OsString::from_vec(decoded)))
}

#[cfg(test)]
#[path = "file_list_tests.rs"]
mod tests;
