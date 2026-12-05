// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The console's keys in one table (ADR 0075). The window's bindings and
//! the hint strip under the list both come from it, so a key shown is a
//! key bound.

use gpui::KeyBinding;
use torchsnap_ui::actions::focus_bindings;
use torchsnap_ui::keys::{Combo, Modifiers};

use super::{
    CONTEXT, Clear, CopyRecord, FilterByOperation, FilterBySource, FitSourceColumn, FocusFilter,
    LIST_CONTEXT, SelectFirst, SelectLast, SelectNext, SelectPageNext, SelectPagePrevious,
    SelectPrevious,
};

/// Keys that share one hint, such as the two arrow keys of "Select".
pub struct KeyGroup {
    pub label: &'static str,
    /// The hint shows only while a record is selected, since the keys
    /// act on that record.
    pub needs_record: bool,
    pub keys: Vec<ConsoleKey>,
}

/// One key and the action it runs.
pub struct ConsoleKey {
    pub combo: Combo,
    command: Command,
}

/// The actions the table binds. Each one lives in the context its
/// handler is registered in.
#[derive(Clone, Copy)]
enum Command {
    Clear,
    FocusFilter,
    SelectPrevious,
    SelectNext,
    SelectPagePrevious,
    SelectPageNext,
    SelectFirst,
    SelectLast,
    FilterBySource,
    FilterByOperation,
    CopyRecord,
    FitSourceColumn,
}

impl Command {
    fn binding(self, keystroke: &str) -> KeyBinding {
        let window = Some(CONTEXT);
        let list = Some(LIST_CONTEXT);
        match self {
            Command::Clear => KeyBinding::new(keystroke, Clear, window),
            Command::FocusFilter => KeyBinding::new(keystroke, FocusFilter, window),
            Command::SelectPrevious => KeyBinding::new(keystroke, SelectPrevious, list),
            Command::SelectNext => KeyBinding::new(keystroke, SelectNext, list),
            Command::SelectPagePrevious => KeyBinding::new(keystroke, SelectPagePrevious, list),
            Command::SelectPageNext => KeyBinding::new(keystroke, SelectPageNext, list),
            Command::SelectFirst => KeyBinding::new(keystroke, SelectFirst, list),
            Command::SelectLast => KeyBinding::new(keystroke, SelectLast, list),
            Command::FilterBySource => KeyBinding::new(keystroke, FilterBySource, list),
            Command::FilterByOperation => KeyBinding::new(keystroke, FilterByOperation, list),
            Command::CopyRecord => KeyBinding::new(keystroke, CopyRecord, list),
            Command::FitSourceColumn => KeyBinding::new(keystroke, FitSourceColumn, list),
        }
    }
}

fn plain(key: &'static str, command: Command) -> ConsoleKey {
    ConsoleKey {
        combo: Combo::key(key),
        command,
    }
}

fn with_command(key: &'static str, command: Command) -> ConsoleKey {
    ConsoleKey {
        combo: Combo::new(Modifiers::COMMAND, key),
        command,
    }
}

/// Every key of the console, in the order the strip shows them.
pub fn table() -> Vec<KeyGroup> {
    vec![
        KeyGroup {
            label: "Select",
            needs_record: false,
            keys: vec![
                plain("ArrowUp", Command::SelectPrevious),
                plain("ArrowDown", Command::SelectNext),
            ],
        },
        KeyGroup {
            label: "Page",
            needs_record: false,
            keys: vec![
                plain("PageUp", Command::SelectPagePrevious),
                plain("PageDown", Command::SelectPageNext),
            ],
        },
        KeyGroup {
            label: "First or last",
            needs_record: false,
            keys: vec![
                plain("Home", Command::SelectFirst),
                plain("End", Command::SelectLast),
            ],
        },
        KeyGroup {
            label: "Only this source",
            needs_record: true,
            keys: vec![plain("S", Command::FilterBySource)],
        },
        KeyGroup {
            label: "Only this operation",
            needs_record: true,
            keys: vec![plain("O", Command::FilterByOperation)],
        },
        KeyGroup {
            label: "Copy record",
            needs_record: true,
            keys: vec![plain("C", Command::CopyRecord)],
        },
        KeyGroup {
            label: "Fit source column",
            needs_record: false,
            keys: vec![plain("W", Command::FitSourceColumn)],
        },
        KeyGroup {
            label: "Clear",
            needs_record: false,
            keys: vec![with_command("K", Command::Clear)],
        },
        KeyGroup {
            label: "Filter",
            needs_record: false,
            keys: vec![with_command("F", Command::FocusFilter)],
        },
    ]
}

/// The window's own bindings, without the text field's.
pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = focus_bindings(CONTEXT);
    bindings.extend(table().iter().flat_map(|group| &group.keys).map(|key| {
        let keystroke = key
            .combo
            .keystroke()
            .expect("every key of the console table has a GPUI name");
        key.command.binding(&keystroke)
    }));
    bindings
}

/// What the strip shows for one group.
pub struct Hint {
    /// The group's position in the table, which names its node.
    pub index: usize,
    pub combos: Vec<Combo>,
    pub label: &'static str,
}

/// The hints for the current state, in table order.
pub fn hints(record_selected: bool) -> Vec<Hint> {
    table()
        .into_iter()
        .enumerate()
        .filter(|(_, group)| record_selected || !group.needs_record)
        .map(|(index, group)| Hint {
            index,
            combos: group.keys.into_iter().map(|key| key.combo).collect(),
            label: group.label,
        })
        .collect()
}
