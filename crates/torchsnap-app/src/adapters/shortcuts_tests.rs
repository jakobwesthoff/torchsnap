// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_subscription_sees_a_change_made_before_its_first_poll() {
    let (problems, receiver) = watch::channel(BTreeMap::new());
    let mut changes = problem_changes(receiver);
    problems.send_replace(BTreeMap::from([(
        "launcher".to_owned(),
        ShortcutProblem::Missing,
    )]));

    // The item for the problems as they were, then the one for the change.
    assert_eq!(futures::executor::block_on(changes.next()), Some(()));
    assert_eq!(futures::executor::block_on(changes.next()), Some(()));
}
