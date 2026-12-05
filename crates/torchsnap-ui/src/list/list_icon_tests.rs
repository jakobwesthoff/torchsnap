// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::test_support::laid_out_height;

#[gpui::test]
fn every_kind_fills_the_same_box(cx: &mut TestAppContext) {
    let builders: [fn() -> ListIcon; 4] = [
        || ListIcon::hero("heroicons/power.svg"),
        ListIcon::fallback,
        || ListIcon::emoji("🧮"),
        ListIcon::pending,
    ];
    for build in builders {
        let height = laid_out_height(cx, move || build().into_any_element());
        assert_eq!(height, ListIcon::SIZE);
    }
}
