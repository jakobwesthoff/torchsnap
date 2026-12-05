// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::stories::first_duplicate;

#[test]
fn story_names_are_unique() {
    assert_eq!(first_duplicate(STORIES), None);
}
