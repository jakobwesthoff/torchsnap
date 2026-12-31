# 58. Let a gadget ask the user for one file and read exactly that file

Date: 2026-12-07

## Status

Accepted

Builds on [59. Give gadgets batch statements, transactions and file readers](0059-give-gadgets-batch-statements-transactions-and-file-readers.md)

## Context

A gadget reads files only under the paths its manifest grants, so a file at
a place the user chooses needs a grant that is not known when the manifest is
written. The only file panel of the host belonged to the archive install, and
GPUI's panel cannot filter by extension.

The first answer was an item of the settings page: the host copied the file
the user chose into the gadget's data folder and wrote a record of the pick
into a setting. That held a copy as large as the file, and tied the panel to one row of one page, so a gadget could not ask
for a file from a view or a task.

## Decision

The gadget asks, and the host opens the panel for it. The `filesystem`
interface gets `start-pick-file` and `take-pick-file`, which follow the
`start` and `take` of `http` (ADR 44), and the SDK wraps them in an async
`filesystem::pick_file(extensions)`. It resolves to `Option<PickedFile {
name, size, reader }>`. `reader` is the `file-reader` of ADR 59 for exactly
the file the user chose, with size and modification time fixed at the open,
and `None` stands for a cancel.

```toml
[permissions.filesystem]
pick = true
```

- `pick = true` grants the call. A `[permissions.filesystem]` section needs
  `read` patterns, `pick`, or both. The reader reads that one file, counts
  toward the 8 readers of a gadget and closes when the gadget drops it and
  when the instance ends. It grants nothing else, and no copy is made.
- The panel lists all files, so the host checks the last extension of the
  choice against the list the gadget passes, whatever its case:
  `de-en.txt.gz` has `gz`. An empty list takes any file. A choice that does
  not fit is `pick-error.wrong-extension` with a sentence for the user.
  `pick-error.other` says that no panel could be shown or that the file cannot
  be opened.
- The wait does not hold the gadget's lane. The pick is a request of the
  request table like a sleep: it takes no network permit and counts against
  no network limit, and the gadget's other calls run while the panel is open.
- A gadget has one panel at a time. The cap marks the panel as open when it
  asks the host and clears the mark when the host has the user's answer, not
  when the gadget drops its request. A native panel cannot be closed from the
  host, so a pick the gadget gave up stays on screen, its answer is thrown
  away, and a new `pick_file` meanwhile is `start-error.busy`.
- The host reaches the panel through `ShellServices::pick_file`, which the app
  implements on the GPUI foreground with `prompt_for_paths`.
- The call is part of the gadget API 0.13.

The `file` item of the settings page, `settings::picked_file`,
`settings::picked_file_path` and the copy under `${gadget-data}/files/` do not
exist. A gadget that wants a file on its settings page declares an `action`
item and calls `pick_file` when the action arrives.

## Consequences

- A gadget that imports a file reads it from where the user keeps it, and the
  host stores no second copy. The reader holds the file it opened, so a rename
  over the path changes nothing, but a write to the file shows.
- The reader dies with the instance, so a gadget that has to go on after a
  restart asks again. The dictionary ends a file import that a restart cut with
  "The import was interrupted. Import the file again." and keeps its old data.
- A gadget that drops a pick leaves its panel on screen until the user
  answers it, and cannot ask again meanwhile.
- A gadget that needs a file above the read cap of 16 MiB reads it in parts
  (ADR 59).
