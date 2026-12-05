// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn only_the_variables_a_test_set_are_recognized() {
    let values = HashMap::from([("home".to_owned(), "/home/u".to_owned())]);
    let variables = Variables(&values);

    assert!(variables.is_recognized("home"));
    assert!(!variables.is_recognized("xdg-data"));
    assert_eq!(variables.resolve("home"), Some(Path::new("/home/u")));
    assert_eq!(variables.resolve("xdg-data"), None);
}
