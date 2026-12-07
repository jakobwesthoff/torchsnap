# 66. Gadgets can ask the user for a file on their settings page

Date: 2026-12-07

## Status

Accepted

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

## Context

A gadget's settings page had no way to take a file from the user. The only
file panel of the host belongs to the archive install, and GPUI's panel
cannot filter by extension. A gadget reads files only under the paths its
manifest grants, so a file at a place the user chooses would need a grant
that is not known when the manifest is written.

## Decision

The settings page gets an item of type `file`:

```toml
[[settings-page.section.item]]
type = "file"
key = "data-file"
label = "Dictionary file"
description = "The word list."
button = "Choose File…"
extensions = ["txt", "gz"]
```

- The row shows the label, the name of the chosen file or "No file chosen",
  the button and, once a file is chosen, a Remove button.
- The button opens the system's file panel for one file. The panel lists all
  files. The page checks the last extension of the pick against `extensions`,
  whatever its case, so `de-en.txt.gz` has `gz`. A pick that does not fit
  shows a message under the row and changes nothing.
- A good pick is copied off the main thread to `${gadget-data}/files/<key>`:
  the host writes a temporary file beside it and renames it, so a failed copy
  keeps the old copy. The row shows "Copying…" meanwhile and takes no second
  pick. A failure shows a message and keeps the old copy and the old setting.
- Only after the copy does the host write the setting under `key`: a record
  `{name, size, picked_at}` (the name the file had, the length of the copy in
  bytes, Unix milliseconds). `picked_at` moves past the stored one, so every
  pick changes the value, also the same file picked again.
- Remove writes the empty string and then deletes the copy. A copy that cannot
  be deleted shows a message, and the setting stays cleared.
- The manifest must declare `key` in `[settings]` with the empty string as its
  default, which stands for no file, and the key must be letters, digits,
  hyphens and underscores that do not start with a dot, as the copy is named
  after it. `extensions` lists at least one extension of lowercase letters and
  digits without a dot, none twice. Another item on the key is refused by the
  rule that a key is used once. A gadget has no call that writes a setting, so
  only the host's pick and Remove write it.
- The gadget hears of a pick or a removal through the setting-changed event
  and reads the copy under a static grant, `[permissions.filesystem] read =
  ["${gadget-data}/files/*"]`. There is no dynamic grant, and the filesystem
  capability is unchanged.
- The SDK reads the record with `settings::picked_file(key)` and the place of
  the copy with `settings::picked_file_path(key)`.
- The row takes no dropped file. That was not decided.
- The item is part of the gadget API 0.13, the cut of
  [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md).

## Consequences

- A gadget that uses the item holds a copy of the file in its data folder,
  as large as the file.
- The gadget never sees the original, so the original may move or change
  without the gadget noticing. A newer file reaches the gadget only by a new
  pick.
- A host page cannot have the item: its source has no place to keep files.
- A gadget that needs a file above the read cap of 16 MiB reads the copy in
  parts (ADR 67).
