// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn finder_empties_the_trash() {
    assert_eq!(
        program_and_arguments(&empty_command()),
        (
            "/usr/bin/osascript".to_owned(),
            vec![
                "-e".to_owned(),
                r#"tell application "Finder" to empty trash"#.to_owned()
            ]
        )
    );
}
