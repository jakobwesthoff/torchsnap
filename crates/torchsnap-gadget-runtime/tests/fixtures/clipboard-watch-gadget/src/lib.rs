// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard watch gadget
//
// Reports `call` for each event of a copy and then one line
// per copy it takes. Before that it reads dark mode, where a
// test holds the call. The settings actions are listed in
// the README.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::clipboard_watch::{self, ClipboardChange};
use torchsnap_gadget_sdk::prelude::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {}

#[derive(Default)]
struct Watcher {
    deaf: bool,
    /// How many events still leave their copies.
    skips: u32,
    traps: bool,
}

/// A copy in one line: each format with its content, then the marks.
fn describe(change: ClipboardChange) -> String {
    let mut line = String::new();
    for item in &change.contents {
        let content = match item.format() {
            ClipFormat::Files => item.read_paths().expect("paths").join(","),
            ClipFormat::Image(_) => format!("{} bytes", item.content().size_bytes()),
            _ => item.read_text(100).expect("text"),
        };
        line.push_str(&format!("{:?}={content};", item.format()));
    }
    format!(
        "{line}{}{}{}",
        if change.transient { "transient;" } else { "" },
        if change.auto_generated { "auto;" } else { "" },
        change.source_app.unwrap_or_default(),
    )
}

impl Gadget for Watcher {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self::default(), Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::ClipboardChanged => {
                dark_mode::get();
                if self.traps {
                    panic!("asked to trap");
                }
                let mut lines = vec!["call".to_owned()];
                if self.skips > 0 {
                    self.skips -= 1;
                } else {
                    lines.extend(clipboard_watch::waiting_changes().map(describe));
                }
                return Cmd::batch(lines.into_iter().map(Cmd::report_problem));
            }
            GadgetEvent::SettingsAction(item) => match item.as_str() {
                "deaf" => self.deaf = true,
                "listen" => self.deaf = false,
                "skip" => self.skips += 1,
                "trap" => self.traps = true,
                "hold" => {
                    dark_mode::get();
                }
                _ => {}
            },
            _ => {}
        }
        Cmd::none()
    }

    fn subscriptions(&self) -> Vec<Sub<Msg>> {
        if self.deaf {
            Vec::new()
        } else {
            vec![Sub::clipboard()]
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(Watcher);
