// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Word lists and a started gadget for the tests of the views. Every line
//! is written for the tests in Ding's format.

use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use crate::Dictionary;
use crate::import::{Import, Outcome, SourceInfo, SystemClock};
use crate::parser::parse_line;
use crate::source;

pub const LAUFEN: &str = "laufen {vi} | laufend | gelaufen | er/sie läuft | zu laufen anfangen; zu rennen beginnen | zum Bus laufen | Er lief wie der Blitz. :: to run {ran; run} | running | run | he/she runs | to break into a run; to start running | to run for the bus | He ran like lightning.";
pub const SCHLOSS_LOCK: &str =
    "Schloss {n} (Schließmechanismus) | Schlösser {pl} :: lock (locking mechanism) | locks";
pub const SCHLOSS_CASTLE: &str = "Schloss {n} [arch.] | Schlösser {pl} :: castle | castles";
pub const LAUFEND: &str = "laufend /lfd./ [econ.] :: current";

/// The text of a word list with a header that is true for `lines`.
pub fn word_list(lines: &[&str]) -> String {
    let parts: usize = lines
        .iter()
        .map(|line| parse_line(line).expect("the test line parses").part_count())
        .sum();
    format!(
        "# Version: devel 2026-12-03\n# License: GPL Version 2 or later; GNU General Public License\n# Stats: {parts} entries ({} main + 0 additional)\n{}\n",
        lines.len(),
        lines.join("\n")
    )
}

/// Imports `lines` into the database of the current fakes.
pub fn import_lines(lines: &[&str]) {
    let db = sql_storage::connection();
    import_into(&db, lines);
}

pub fn import_into(db: &SqlHandle, lines: &[&str]) {
    let mut import = Import::new(
        source::open(word_list(lines).into_bytes()),
        SystemClock::new(),
        SourceInfo {
            name: "de-en.txt.gz".to_owned(),
            size: 9_147_781,
            imported_at: 1_765_100_000,
        },
    );
    loop {
        match import.step(db) {
            Outcome::Working(_) => {}
            Outcome::Finished(_) => return,
            Outcome::Failed(error) => panic!("{error}"),
        }
    }
}

/// The gadget on fresh fakes, with the word lists of its manifest's grant.
pub fn started() -> TestGadget<Dictionary> {
    testing::start_with::<Dictionary>(|fakes| fakes.set_path_variable("gadget-data", "/data"))
        .expect("the gadget starts")
}
