// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use crate::unix::system_tool::program_and_arguments;

fn scheme() -> GnomeColorScheme {
    GnomeColorScheme {
        gsettings: PathBuf::from("/usr/bin/gsettings"),
    }
}

#[test]
fn the_current_scheme_is_read_and_the_other_one_written() {
    let gsettings = "/usr/bin/gsettings".to_owned();
    assert_eq!(
        program_and_arguments(&scheme().read_command()),
        (
            gsettings.clone(),
            ["get", "org.gnome.desktop.interface", "color-scheme"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    assert_eq!(
        program_and_arguments(&scheme().write_command("prefer-dark")),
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
fn dark_switches_to_the_default_and_everything_else_to_dark() {
    assert_eq!(other_scheme("'prefer-dark'"), "default");
    assert_eq!(other_scheme("'default'"), "prefer-dark");
    assert_eq!(other_scheme("'prefer-light'"), "prefer-dark");
}
