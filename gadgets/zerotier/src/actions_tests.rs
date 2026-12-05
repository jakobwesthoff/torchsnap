// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// `connect`, `disconnect` and `forget` run inside the action
// tasks of the gadget, so the tests of `lib.rs` exercise them
// through the Toggle and Forget actions with the SDK's request
// fakes. The unit-testable invariants this module does not own
// (entry-id parsing, intent classification) live in `query.rs`.
