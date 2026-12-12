// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn drutil_ejects_the_disc() {
    assert_eq!(
        program_and_arguments(&eject_command()),
        ("/usr/bin/drutil".to_owned(), vec!["eject".to_owned()])
    );
}
