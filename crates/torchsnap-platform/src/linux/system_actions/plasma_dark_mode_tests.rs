// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use crate::unix::system_tool::program_and_arguments;

fn dark_mode() -> PlasmaDarkMode {
    PlasmaDarkMode {
        kreadconfig: PathBuf::from("/usr/bin/kreadconfig6"),
        apply: PathBuf::from("/usr/bin/plasma-apply-lookandfeel"),
    }
}

#[test]
fn a_theme_key_is_read_from_kdeglobals_with_its_default() {
    assert_eq!(
        program_and_arguments(&dark_mode().read_command("LookAndFeelPackage", BREEZE)),
        (
            "/usr/bin/kreadconfig6".to_owned(),
            [
                "--file",
                "kdeglobals",
                "--group",
                "KDE",
                "--key",
                "LookAndFeelPackage",
                "--default",
                "org.kde.breeze.desktop",
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
}

#[test]
fn a_theme_is_applied_as_a_whole() {
    assert_eq!(
        program_and_arguments(&dark_mode().apply_command(BREEZE_DARK)),
        (
            "/usr/bin/plasma-apply-lookandfeel".to_owned(),
            vec!["-a".to_owned(), "org.kde.breezedark.desktop".to_owned()]
        )
    );
}

#[test]
fn the_dark_theme_switches_to_the_light_one_and_every_other_to_the_dark_one() {
    assert_eq!(other_theme("night", "day", "night"), "day");
    assert_eq!(other_theme("day", "day", "night"), "night");
    assert_eq!(other_theme("fedora", "day", "night"), "night");
}
