// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn jpeg(quality: u8) -> OutputFormat {
    OutputFormat::Jpeg(JpegOptions {
        quality,
        background: Rgb {
            red: 255,
            green: 255,
            blue: 255,
        },
    })
}

#[test]
fn a_quality_is_1_to_100() {
    for output in [OutputFormat::WebpLossy as fn(u8) -> _, jpeg] {
        for quality in [1, 100] {
            assert_eq!(check_transform(output(quality), None), Ok(()));
        }
        for quality in [0, 101] {
            assert_eq!(
                check_transform(output(quality), None),
                Err("the quality must be 1 to 100")
            );
        }
    }
}

#[test]
fn a_side_of_the_bounds_is_at_least_one_pixel() {
    let bounds = |width, height| Some(ImageSize { width, height });

    assert_eq!(check_transform(OutputFormat::Png, bounds(1, 1)), Ok(()));
    for empty in [bounds(0, 1), bounds(1, 0)] {
        assert_eq!(
            check_transform(OutputFormat::Png, empty),
            Err("a side of fit-within must not be 0")
        );
    }
}
