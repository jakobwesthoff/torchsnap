// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use crate::unix::system_tool::program_and_arguments;

fn gnome() -> GnomeColorScheme {
    GnomeColorScheme {
        gsettings: PathBuf::from("/usr/bin/gsettings"),
    }
}

#[test]
fn the_scheme_is_read_and_written_with_gsettings() {
    let gsettings = "/usr/bin/gsettings".to_owned();
    assert_eq!(
        program_and_arguments(&gnome().read_command()),
        (
            gsettings.clone(),
            ["get", "org.gnome.desktop.interface", "color-scheme"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    assert_eq!(
        program_and_arguments(&gnome().write_command("prefer-dark")),
        (
            gsettings,
            [
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                "prefer-dark"
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
}

#[test]
fn only_prefer_dark_is_dark_and_light_is_the_default() {
    assert!(is_dark("'prefer-dark'"));
    assert!(!is_dark("'default'"));
    assert!(!is_dark("'prefer-light'"));
    assert_eq!(scheme(true), "prefer-dark");
    assert_eq!(scheme(false), "default");
}
