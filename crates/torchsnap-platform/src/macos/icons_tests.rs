// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;
use std::thread;

use super::*;

/// Bundles every Mac has, so the icons are real and differ from each other.
const SYSTEM_APPLICATIONS: [&str; 6] = [
    "/System/Library/CoreServices/Finder.app",
    "/System/Applications/Calculator.app",
    "/System/Applications/Notes.app",
    "/System/Applications/Calendar.app",
    "/System/Applications/Music.app",
    "/System/Applications/Utilities/Terminal.app",
];

const ICON_SIZE: u32 = 64;

/// The physical footprint of this process in bytes, the number Activity
/// Monitor shows as "Memory".
fn physical_footprint() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the buffer is a zeroed `rusage_info_v4`, the struct that
    // `RUSAGE_INFO_V4` fills.
    let result = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            usage.as_mut_ptr().cast(),
        )
    };
    assert_eq!(result, 0, "proc_pid_rusage failed");
    // SAFETY: `proc_pid_rusage` returned 0, so it filled the struct.
    unsafe { usage.assume_init() }.ri_phys_footprint
}

#[test]
fn an_icon_is_a_png_of_the_requested_size() {
    let IconImage::Png(png) = MacIcons
        .file_icon(Path::new(SYSTEM_APPLICATIONS[0]), ICON_SIZE)
        .expect("Finder has an icon")
    else {
        panic!("Finder icons are pictures");
    };

    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn a_missing_file_still_gets_the_generic_icon() {
    let IconImage::Png(png) = MacIcons
        .file_icon(Path::new("/no/such/file.app"), ICON_SIZE)
        .expect("Finder draws a generic icon for unknown paths")
    else {
        panic!("Finder icons are pictures");
    };

    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
}

/// The icon passes of the app run on worker threads that never drain an
/// autorelease pool, so every image and bitmap object AppKit autoreleases
/// while drawing stays alive until the thread exits. The footprint of the
/// process shows the objects without a hook into AppKit: a second pass over
/// icons that were all drawn once already must not grow it by anything
/// near what the objects of the pass weigh.
#[test]
fn drawing_icons_on_a_worker_thread_does_not_pile_up_autoreleased_objects() {
    const PASSES: usize = 60;
    // Without the pool the 60 passes grew the footprint by about 9.5 MB
    // (26 KB per icon). Noise of the allocator and of AppKit's caches stays
    // far below the bound.
    const ALLOWED_GROWTH: u64 = 4 * 1024 * 1024;

    let growth = thread::spawn(|| {
        let draw_all = || {
            for path in SYSTEM_APPLICATIONS {
                MacIcons
                    .file_icon(Path::new(path), ICON_SIZE)
                    .expect("every system application has an icon");
            }
        };
        draw_all();
        let before = physical_footprint();
        for _ in 0..PASSES {
            draw_all();
        }
        physical_footprint().saturating_sub(before)
        // The thread ends only after the measurement, so nothing is freed
        // by thread teardown first.
    })
    .join()
    .expect("the drawing thread does not panic");

    assert!(
        growth <= ALLOWED_GROWTH,
        "the footprint grew by {growth} bytes over {PASSES} passes"
    );
}
