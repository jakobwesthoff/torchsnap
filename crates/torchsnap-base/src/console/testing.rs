// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Console handles for the tests of crates that write records.

use crate::console::{Collector, Log};

/// The console handle of a collector that is off, for tests that do not
/// read the records back.
pub fn quiet_console() -> Log {
    Collector::new(false).log()
}

/// The console handle of a collector that is on, and the collector to read
/// the records back from.
pub fn collecting_console() -> (Log, Collector) {
    let collector = Collector::new(true);
    (collector.log(), collector)
}
