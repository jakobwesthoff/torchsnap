// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use super::*;
use crate::ports::launcher::{OpenView, ViewMessage};
use crate::test_support::gadget_launcher::Setup;
use crate::test_support::wasm_gadgets::build_for_test;

/// How long a test waits for the next tree of the history.
const TIMEOUT: Duration = Duration::from_secs(60);

fn text_copy(text: &str, minutes_ago: u32) -> SeededCopy {
    SeededCopy {
        contents: vec![ClipContent::Text(text.to_owned())],
        minutes_ago,
    }
}

/// A launcher over the clipboard gadget, on `fake`. `None` in a checkout
/// that never built the gadgets.
fn clipboard_launcher(fake: &Fake) -> Option<GadgetLauncher> {
    let clipboard = build_for_test(CLIPBOARD, Edge::Host)?;
    let gadgets = GadgetLauncher::start_with(
        fake.platform(),
        Setup {
            wasm: vec![clipboard],
            ..Setup::default()
        },
    )
    .expect("the launcher starts");
    gadgets
        .wait_until_view_opens(CLIPBOARD, "history")
        .expect("the gadget starts");
    Some(gadgets)
}

/// The view is the one the gadget's shortcut and its catalog entry name.
#[test]
fn a_copy_joins_the_seeded_history_in_the_clipboard_view() {
    let fake = Fake::new();
    let Some(gadgets) = clipboard_launcher(&fake) else {
        return;
    };
    copy_history(
        &gadgets,
        &fake,
        vec![text_copy("older", 5), text_copy("newer", 1)],
    )
    .expect("the history is kept");
    let history = OpenHistory::open(&gadgets);
    assert_eq!(history.next_listed(), 2);

    fake.copy(ClipboardChange {
        contents: vec![ClipContent::Text("copied".to_owned())],
        origin: ContentOrigin::default(),
    });

    history.wait_for_entries(3);
}

#[test]
fn a_seeded_history_is_as_old_as_it_says_newest_first_and_keeps_every_format() {
    let fake = Fake::new();
    let Some(gadgets) = clipboard_launcher(&fake) else {
        return;
    };
    let both = SeededCopy {
        contents: vec![
            ClipContent::Text("older".to_owned()),
            ClipContent::Html("<b>older</b>".to_owned()),
        ],
        minutes_ago: 5,
    };

    copy_history(&gadgets, &fake, vec![text_copy("newer", 1), both]).expect("the history is kept");

    let database = WasmGadget::bundled(CLIPBOARD, Edge::Host)
        .expect("the build exists")
        .database(gadgets.workspace())
        .expect("the gadget's database opens");
    let entries: Vec<(String, i64, String)> = database
        .query_map(
            "SELECT title,
                    CAST(strftime('%s', 'now') AS INTEGER) - copied_at,
                    (SELECT group_concat(format) FROM
                        (SELECT format FROM clipboard_content
                         WHERE entry_id = clipboard_entries.id ORDER BY format))
             FROM clipboard_entries ORDER BY seq DESC",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("the history reads");
    let [
        (newer, newer_age, newer_formats),
        (older, older_age, older_formats),
    ] = &entries[..]
    else {
        panic!("two entries, got {entries:?}");
    };
    assert_eq!((newer.as_str(), newer_formats.as_str()), ("newer", "text"));
    assert_eq!(
        (older.as_str(), older_formats.as_str()),
        ("older", "html,text")
    );
    assert!((60..120).contains(newer_age), "{newer_age} s");
    assert!((300..360).contains(older_age), "{older_age} s");
}

/// A newly opened history of the clipboard gadget, which stays open.
struct OpenHistory {
    messages: std::sync::mpsc::Receiver<ViewMessage>,
    _session: Box<dyn std::any::Any>,
}

impl OpenHistory {
    fn open(gadgets: &GadgetLauncher) -> Self {
        let launcher = gadgets.launcher();
        let (sender, messages) = std::sync::mpsc::channel();
        let session = launcher
            .open_view(
                &crate::test_support::ids::gid(CLIPBOARD),
                OpenView {
                    view: "history".to_owned(),
                    surface: torchsnap_gadget_ui::Surface::Launcher,
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                Box::new(move |message| drop(sender.send(message))),
            )
            .expect("the history view opens");
        Self {
            messages,
            _session: Box::new(session),
        }
    }

    /// How many entries the next tree the view sends lists.
    #[expect(
        clippy::disallowed_methods,
        reason = "a test waits for the trees a gadget sends from a thread of its own, bounded by TIMEOUT"
    )]
    fn next_listed(&self) -> u32 {
        loop {
            let message = self
                .messages
                .recv_timeout(TIMEOUT)
                .expect("the view sends a tree");
            if let ViewMessage::Update {
                tree: Some(tree), ..
            } = message
            {
                return tree.collections.iter().map(|list| list.total).sum();
            }
        }
    }

    /// Takes trees until one lists `wanted` entries.
    fn wait_for_entries(&self, wanted: u32) {
        while self.next_listed() != wanted {}
    }
}
