// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The console's keys in one table (ADR 0034). The window's bindings and
//! the hint strip under the list both come from it, so a key shown is a
//! key bound.

use gpui::{App, KeyBinding, OperatingSystem, actions};
use torchsnap_base::console::Record;
use torchsnap_ui::actions::focus_keys;
use torchsnap_ui::keys::{Combo, Modifiers, PhysicalKey, runtime_binding};

use super::{CONTEXT, LIST_CONTEXT};

actions!(
    console,
    [
        /// Empties the buffer for everyone and the list.
        Clear,
        /// Moves focus to the text filter.
        FocusFilter,
        /// Selects the record above the selected one.
        SelectPrevious,
        /// Selects the record below the selected one.
        SelectNext,
        /// Selects the record a page above.
        SelectPagePrevious,
        /// Selects the record a page below.
        SelectPageNext,
        /// Selects the first record.
        SelectFirst,
        /// Selects the last record.
        SelectLast,
        /// Shows only the source of the selected record.
        FilterBySource,
        /// Shows only the operation of the selected record.
        FilterByOperation,
        /// Shows only a thread of the selected record: its first, and on
        /// each further press the next one.
        FilterByThread,
        /// Shows every source, operation and thread again.
        ClearNarrowing,
        /// Shows or hides the details of the selected record's row.
        ToggleDetails,
        /// Copies the selected record's line.
        CopyRecord,
        /// Returns the Source column to the width of its content.
        FitSourceColumn,
    ]
);

/// Keys that share one hint, such as the two arrow keys of "Select".
pub struct KeyGroup {
    pub label: &'static str,
    /// What the selection must offer for the hint to show.
    pub needs: Needs,
    pub keys: Vec<ConsoleKey>,
}

/// What a hint requires of the selection, since its keys act on the
/// selected record.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    Record,
    /// A selected record that belongs to an operation. Without one the
    /// operation filter has nothing to filter by and its key does nothing.
    Operation,
    /// A selected record that is in a thread. Without one the thread
    /// filter has nothing to filter by and its key does nothing.
    Thread,
    /// A selected record that carries details. Without any, Enter has
    /// nothing to show.
    Details,
    /// A source, operation or thread filter narrows the list. The key
    /// clears it, with or without a selected record.
    Narrowed,
}

impl Needs {
    fn met_by(self, selected: Option<&Record>, narrowed: bool) -> bool {
        match self {
            Needs::Nothing => true,
            Needs::Record => selected.is_some(),
            Needs::Operation => selected.is_some_and(|record| record.op.is_some()),
            Needs::Thread => selected.is_some_and(|record| !record.threads.is_empty()),
            Needs::Details => selected.is_some_and(|record| !record.details.is_empty()),
            Needs::Narrowed => narrowed,
        }
    }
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
    FilterByThread,
    ClearNarrowing,
    ToggleDetails,
    CopyRecord,
    FitSourceColumn,
}

impl Command {
    fn binding(self, keystroke: &str, cx: &App) -> KeyBinding {
        let window = Some(CONTEXT);
        let list = Some(LIST_CONTEXT);
        match self {
            Command::Clear => runtime_binding(keystroke, Clear, window, cx),
            Command::FocusFilter => runtime_binding(keystroke, FocusFilter, window, cx),
            Command::SelectPrevious => runtime_binding(keystroke, SelectPrevious, list, cx),
            Command::SelectNext => runtime_binding(keystroke, SelectNext, list, cx),
            Command::SelectPagePrevious => runtime_binding(keystroke, SelectPagePrevious, list, cx),
            Command::SelectPageNext => runtime_binding(keystroke, SelectPageNext, list, cx),
            Command::SelectFirst => runtime_binding(keystroke, SelectFirst, list, cx),
            Command::SelectLast => runtime_binding(keystroke, SelectLast, list, cx),
            Command::FilterBySource => runtime_binding(keystroke, FilterBySource, list, cx),
            Command::FilterByOperation => runtime_binding(keystroke, FilterByOperation, list, cx),
            Command::FilterByThread => runtime_binding(keystroke, FilterByThread, list, cx),
            Command::ClearNarrowing => runtime_binding(keystroke, ClearNarrowing, list, cx),
            Command::ToggleDetails => runtime_binding(keystroke, ToggleDetails, list, cx),
            Command::CopyRecord => runtime_binding(keystroke, CopyRecord, list, cx),
            Command::FitSourceColumn => runtime_binding(keystroke, FitSourceColumn, list, cx),
        }
    }
}

fn plain(key: PhysicalKey, command: Command) -> ConsoleKey {
    ConsoleKey {
        combo: Combo::key(key),
        command,
    }
}

fn with(combo: Combo, command: Command) -> ConsoleKey {
    ConsoleKey { combo, command }
}

/// Every key of the console on `os`, in the order the strip shows them.
pub fn table(os: OperatingSystem) -> Vec<KeyGroup> {
    let standard = Modifiers::cmd_or_ctrl(os);
    let clear = match os {
        OperatingSystem::Mac => Combo::new(Modifiers::COMMAND, PhysicalKey::Letter('K')),
        _ => Combo::new(Modifiers::CONTROL, PhysicalKey::Letter('L')),
    };
    vec![
        KeyGroup {
            label: "Select",
            needs: Needs::Nothing,
            keys: vec![
                plain(PhysicalKey::ArrowUp, Command::SelectPrevious),
                plain(PhysicalKey::ArrowDown, Command::SelectNext),
            ],
        },
        KeyGroup {
            label: "Page",
            needs: Needs::Nothing,
            keys: vec![
                plain(PhysicalKey::PageUp, Command::SelectPagePrevious),
                plain(PhysicalKey::PageDown, Command::SelectPageNext),
            ],
        },
        KeyGroup {
            label: "First or last",
            needs: Needs::Nothing,
            keys: vec![
                plain(PhysicalKey::Home, Command::SelectFirst),
                plain(PhysicalKey::End, Command::SelectLast),
            ],
        },
        KeyGroup {
            label: "Only this source",
            needs: Needs::Record,
            keys: vec![plain(PhysicalKey::Letter('S'), Command::FilterBySource)],
        },
        KeyGroup {
            label: "Only this operation",
            needs: Needs::Operation,
            keys: vec![plain(PhysicalKey::Letter('O'), Command::FilterByOperation)],
        },
        KeyGroup {
            label: "Only this thread",
            needs: Needs::Thread,
            keys: vec![plain(PhysicalKey::Letter('T'), Command::FilterByThread)],
        },
        KeyGroup {
            label: "Show all",
            needs: Needs::Narrowed,
            keys: vec![plain(PhysicalKey::Escape, Command::ClearNarrowing)],
        },
        KeyGroup {
            label: "Details",
            needs: Needs::Details,
            keys: vec![plain(PhysicalKey::Enter, Command::ToggleDetails)],
        },
        KeyGroup {
            label: "Copy",
            needs: Needs::Record,
            keys: vec![plain(PhysicalKey::Letter('C'), Command::CopyRecord)],
        },
        KeyGroup {
            label: "Fit column",
            needs: Needs::Nothing,
            keys: vec![plain(PhysicalKey::Letter('W'), Command::FitSourceColumn)],
        },
        KeyGroup {
            label: "Clear",
            needs: Needs::Nothing,
            keys: vec![with(clear, Command::Clear)],
        },
        KeyGroup {
            label: "Filter",
            needs: Needs::Nothing,
            keys: vec![with(
                Combo::new(standard, PhysicalKey::Letter('F')),
                Command::FocusFilter,
            )],
        },
    ]
}

/// The window's own bindings on `os`, without the text field's. The keys
/// of the table above go through `Combo`, which the hint strip draws.
pub fn bindings(os: OperatingSystem, cx: &App) -> Vec<KeyBinding> {
    let mut bindings = focus_keys(CONTEXT).bindings(os);
    bindings.extend(table(os).iter().flat_map(|group| &group.keys).map(|key| {
        let keystroke = key
            .combo
            .keystroke()
            .expect("every key of the console table has a GPUI name");
        key.command.binding(&keystroke, cx)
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

/// The hints on `os` for the selected record, if any, and for a list that
/// a source, operation or thread filter narrows, in table order.
pub fn hints(selected: Option<&Record>, narrowed: bool, os: OperatingSystem) -> Vec<Hint> {
    table(os)
        .into_iter()
        .enumerate()
        .filter(|(_, group)| group.needs.met_by(selected, narrowed))
        .map(|(index, group)| Hint {
            index,
            combos: group.keys.into_iter().map(|key| key.combo).collect(),
            label: group.label,
        })
        .collect()
}
