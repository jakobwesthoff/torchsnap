// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn paths_derive_from_the_app_data_and_cache_dirs() {
    let paths = InstallPaths::new(Path::new("/data"), Path::new("/cache"));

    assert_eq!(
        paths.archive(&gid("weather")),
        Path::new("/data/gadgets/weather.torchsnap")
    );
    assert_eq!(
        paths.directory(&gid("weather")),
        Path::new("/data/gadgets/weather")
    );
    assert_eq!(
        paths.home(&gid("weather")),
        Path::new("/data/gadget-home/weather")
    );
    assert_eq!(
        paths.uninstall_marker(&gid("weather")),
        Path::new("/data/gadgets/.weather.uninstall")
    );
    assert_eq!(
        paths.reopen_settings_marker,
        Path::new("/data/.reopen-gadget-settings")
    );
    assert_eq!(
        paths.compile_cache(&gid("weather")),
        Path::new("/cache/compile-cache/weather")
    );
    assert_eq!(
        paths.icon_cache(&gid("weather")),
        Path::new("/cache/icons/weather")
    );
}

#[test]
fn the_id_of_an_archive_in_the_gadgets_directory_is_its_file_stem() {
    let paths = InstallPaths::new(Path::new("/data"), Path::new("/cache"));

    assert_eq!(
        paths.unloaded_archive_id(Path::new("/data/gadgets/weather.torchsnap")),
        Some(gid("weather"))
    );
    assert_eq!(
        paths.unloaded_archive_id(&paths.archive(&gid("tide-table-2"))),
        Some(gid("tide-table-2"))
    );
}

#[test]
fn a_path_that_is_not_exactly_an_archive_of_the_gadgets_directory_has_no_id() {
    let paths = InstallPaths::new(Path::new("/data"), Path::new("/cache"));

    for refused in [
        "/elsewhere/gadgets/weather.torchsnap",
        "/data/weather.torchsnap",
        "/data/gadgets/sub/weather.torchsnap",
        "/data/gadgets/../gadgets/weather.torchsnap",
        "/data/gadgets/../weather.torchsnap",
        "/data/gadgets/weather.zip",
        "/data/gadgets/weather",
        "/data/gadgets/weather.TORCHSNAP",
        "/data/gadgets/.weather.torchsnap",
        "/data/gadgets/.weather.torchsnap.tmp",
        "/data/gadgets/.torchsnap",
        "/data/gadgets/Weather.torchsnap",
        "/data/gadgets/weather_2.torchsnap",
        "/data/gadgets/we.ather.torchsnap",
        "/data/gadgets/",
        "gadgets/weather.torchsnap",
        "weather.torchsnap",
        "",
    ] {
        assert_eq!(
            paths.unloaded_archive_id(Path::new(refused)),
            None,
            "{refused:?}"
        );
    }
}
