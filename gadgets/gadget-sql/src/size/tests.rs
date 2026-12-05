// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#[test]
fn a_bound_below_one_page_still_bounds_at_one_page() {
    assert_eq!(super::pages_for(100, 4096), 1);
    assert_eq!(super::pages_for(8192, 4096), 2);
    assert_eq!(super::pages_for(8191, 4096), 1);
}
