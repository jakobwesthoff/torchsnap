// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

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

/// A dark mode whose tools are scripts: reading answers `current` for the
/// theme in use and the names of the user's two themes, applying writes the
/// theme into the returned file.
fn scripted(current: &str) -> (tempfile::TempDir, PlasmaDarkMode, PathBuf) {
    let folder = tempfile::tempdir().expect("create a temp dir");
    let applied = folder.path().join("applied");
    let script = |name: &str, text: String| {
        let program = folder.path().join(name);
        fs::write(&program, format!("#!/bin/sh\n{text}\n")).expect("write the script");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("set the mode");
        program
    };
    let dark_mode = PlasmaDarkMode {
        kreadconfig: script(
            "kreadconfig6",
            format!(
                "case $6 in LookAndFeelPackage) echo {current};; \
                 DefaultDarkLookAndFeel) echo night;; DefaultLightLookAndFeel) echo day;; esac"
            ),
        ),
        apply: script(
            "plasma-apply-lookandfeel",
            format!("printf %s \"$2\" > '{}'", applied.display()),
        ),
    };
    (folder, dark_mode, applied)
}

#[test]
fn dark_mode_is_on_only_while_the_users_dark_theme_is_in_use() {
    for (current, dark) in [("night", true), ("day", false), ("fedora", false)] {
        let (_folder, dark_mode, _) = scripted(current);
        assert_eq!(
            dark_mode.is_enabled("test").expect("read the theme"),
            dark,
            "{current}"
        );
    }
}

#[test]
fn setting_dark_mode_applies_the_theme_the_user_chose_for_it() {
    for (dark, theme) in [(true, "night"), (false, "day")] {
        let (_folder, dark_mode, applied) = scripted("fedora");
        dark_mode
            .set_enabled("test", dark)
            .expect("apply the theme");
        assert_eq!(fs::read_to_string(applied).expect("a theme"), theme);
    }
}
