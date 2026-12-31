// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_support::png_header;

#[test]
fn the_size_of_a_png_is_read_from_its_header() {
    // A whole PNG of 3 x 2 red pixels, as an encoder writes it.
    let png = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x03\
        \x00\x00\x00\x02\x08\x02\x00\x00\x00\x12\x16\xf1\x4d\x00\x00\x00\x10\x49\x44\x41\
        \x54\x78\xda\x63\xf8\xcf\xc0\x00\x41\x0c\x70\x16\x00\x41\xd2\x05\xfb\x6f\xf1\x16\
        \xc7\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

    assert_eq!(png_dimensions(png), Some((3, 2)));
    assert_eq!(
        png_dimensions(&png_header(70_000, 40_000)),
        Some((70_000, 40_000))
    );
}

#[test]
fn bytes_that_are_no_png_header_have_no_size() {
    let header = png_header(3, 2);
    let mut other_signature = header.clone();
    other_signature[1] = b'J';
    let mut other_chunk = header.clone();
    other_chunk[12] = b'J';

    for bytes in [
        &header[..23],
        other_signature.as_slice(),
        other_chunk.as_slice(),
        png_header(0, 2).as_slice(),
        png_header(3, 0).as_slice(),
    ] {
        assert_eq!(png_dimensions(bytes), None, "{bytes:?}");
    }
}
