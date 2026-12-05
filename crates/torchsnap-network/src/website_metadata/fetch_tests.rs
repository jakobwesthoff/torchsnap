// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn looks_compressed_detects_gzip_magic() {
    assert_eq!(looks_compressed(&[0x1f, 0x8b, 0x08, 0x00]), Some("gzip"));
}

#[test]
fn looks_compressed_detects_zstd_magic() {
    assert_eq!(
        looks_compressed(&[0x28, 0xb5, 0x2f, 0xfd, 0x00]),
        Some("zstd")
    );
}

#[test]
fn looks_compressed_passes_through_real_image_bytes() {
    // PNG signature
    assert_eq!(looks_compressed(&[0x89, b'P', b'N', b'G']), None);
    // SVG ASCII prefix
    assert_eq!(looks_compressed(b"<svg "), None);
    // Empty body
    assert_eq!(looks_compressed(&[]), None);
}

#[test]
fn a_failed_request_keeps_its_chain_as_the_source_of_the_fetch_error() {
    let cause = anyhow::anyhow!("connection refused").context("send the request");
    let error = FetchError::Http(cause);

    assert_eq!(error.to_string(), "HTTP request failed");
    assert_eq!(
        torchsnap_base::error::Chain(&error).to_string(),
        "HTTP request failed: send the request: connection refused"
    );
}
