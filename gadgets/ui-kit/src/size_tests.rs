// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn symmetric_edges_give_x_to_the_sides_and_y_to_top_and_bottom() {
    assert_eq!(
        Edges::symmetric(1, 2).sides(),
        [("top", 2), ("right", 1), ("bottom", 2), ("left", 1)]
    );
}
