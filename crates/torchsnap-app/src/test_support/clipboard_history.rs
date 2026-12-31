// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A history of the clipboard gadget for a test or a picture, made as a user
//! makes one: by copying on the platform's fake while the gadget runs in a
//! [`GadgetLauncher`].

use std::ops::ControlFlow;

use torchsnap_platform::fake::Fake;
use torchsnap_platform::{ClipContent, ClipboardChange, ContentOrigin};

use super::built_gadgets::{BuiltGadget, Edge};
use super::gadget_launcher::GadgetLauncher;

/// The bundled gadget that keeps what the user copies.
pub const CLIPBOARD: &str = "app-torchsnap-clipboard-manager";

/// One copy of a history: what was on the clipboard, and how long ago.
pub struct SeededCopy {
    pub contents: Vec<ClipContent>,
    pub minutes_ago: u32,
}

/// Copies `history` on `fake`, oldest first, waits until the clipboard
/// gadget keeps each copy, and dates each one back to its age. The history
/// must be empty before, and the copies must differ from each other, as the
/// gadget keeps each content once.
pub fn copy_history(
    gadgets: &GadgetLauncher,
    fake: &Fake,
    mut history: Vec<SeededCopy>,
) -> Result<(), String> {
    let database = BuiltGadget::bundled(CLIPBOARD, Edge::Host)?
        .database(gadgets.workspace())
        .map_err(|error| format!("{error:#}"))?;
    // The gadget hears of copies only once it has started and its watch is
    // open.
    gadgets.wait_until(|| {
        Ok(if fake.state().clipboard_watchers.is_empty() {
            ControlFlow::Continue("no gadget watches the clipboard".to_owned())
        } else {
            ControlFlow::Break(())
        })
    })?;

    history.sort_by_key(|copy| std::cmp::Reverse(copy.minutes_ago));
    let ages: Vec<u32> = history.iter().map(|copy| copy.minutes_ago).collect();
    for copy in history {
        fake.copy(ClipboardChange {
            contents: copy.contents,
            origin: ContentOrigin::default(),
        });
    }
    let kept: Vec<i64> = gadgets.wait_until(|| {
        let kept: Vec<i64> = database
            .query_map(
                "SELECT seq FROM clipboard_entries ORDER BY seq",
                &[],
                |row| row.get(0),
            )
            .map_err(|error| format!("read the history: {error:#}"))?;
        Ok(if kept.len() == ages.len() {
            ControlFlow::Break(kept)
        } else {
            ControlFlow::Continue(format!(
                "the history holds {} of {} copies",
                kept.len(),
                ages.len()
            ))
        })
    })?;
    for (seq, minutes_ago) in kept.into_iter().zip(ages) {
        database
            .execute(
                "UPDATE clipboard_entries
                 SET copied_at = CAST(strftime('%s', 'now') AS INTEGER) - ?2
                 WHERE seq = ?1",
                &[seq.into(), i64::from(minutes_ago * 60).into()],
            )
            .map_err(|error| format!("date a copy back: {error:#}"))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "clipboard_history_tests.rs"]
mod tests;
