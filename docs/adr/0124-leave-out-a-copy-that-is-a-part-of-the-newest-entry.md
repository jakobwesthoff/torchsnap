# 124. Leave out a copy that is a part of the newest entry

Date: 2026-12-31

## Status

Accepted

Amends [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md)

Amended by [135. Keep a copied picture in the format its program wrote](0135-keep-a-copied-picture-in-the-format-its-program-wrote.md): a part must also have the same picture format.

## Context

When the app a copy came from closes, GNOME takes the clipboard over and
offers only a part of the copy, such as the plain text of formatted text,
or the paths of copied files as text.
The clipboard history hears of this as a new copy. Its formats differ from
those of the first copy, so its id does too (ADR 122), and it became a
second entry on top of the more complete one.

## Decision

A copy adds no entry and changes none when each of its formats is a format
of the newest entry with the same bytes. A copy with all the formats of
that entry is the same copy, and moves the entry as before.

The gadget checks this before it looks for an entry of the same content.
Otherwise an older entry that holds just this part would move to the front.

The gadget compares the sizes first and then the bytes of the stored
content. It does not detect the desktop and sets no time window.

## Consequences

- Formatted text and then the same words copied as plain text leave one
  entry, the formatted one.
- GNOME keeps the first 4 MiB of a larger text, so such a copy still adds a
  second, cut entry.
- A copy whose sizes match the newest entry is read once more to compare it.
