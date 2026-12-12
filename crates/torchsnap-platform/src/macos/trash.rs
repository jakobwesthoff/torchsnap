// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emptying the trash through Finder.

use std::process::Command;

use super::apple_script::apple_script;
use crate::unix::system_tool::run;
use crate::{PlatformResult, Trash};

pub struct MacTrash;

fn empty_command() -> Command {
    apple_script(r#"tell application "Finder" to empty trash"#)
}

impl Trash for MacTrash {
    fn empty(&self) -> PlatformResult<()> {
        run("Trash::empty", empty_command()).map(drop)
    }
}

#[cfg(test)]
#[path = "trash_tests.rs"]
mod tests;
