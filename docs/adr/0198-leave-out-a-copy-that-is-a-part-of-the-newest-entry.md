# 198. Leave out a copy that is a part of the newest entry

Date: 2026-12-31

## Status

Accepted

## Context

When an app closes, GNOME takes over what that app had put on the
clipboard. But GNOME offers only a part of the copy from then on. Of a
formatted text, for example, only the plain text is left.

The clipboard history (ADR 193) hears of this as a new copy. The user has
copied nothing, but the formats differ from those of the first copy, and so
does the id that the history gives its entries (ADR 194). Without a rule
against it, the plain text becomes a second entry on top of the more
complete one.

## Decision

A copy adds no entry and changes none when it is a part of the newest
entry. This is the case when the entry has each format of the copy with the
same bytes. For a picture, its format has to be the same too, such as PNG
(ADR 206).

A copy with all the formats of the newest entry is not a part but the same
copy again. The history treats it as such (ADR 194).

The history checks this before it looks for an entry with the same content.
Otherwise an older entry that holds just this part, such as the same words
copied as plain text, would move to the front.

It compares the sizes first and reads the bytes only when they match. It
does not ask which desktop runs, and it sets no time within which the
second copy has to come.

## Consequences

- When the user copies a formatted text and then the same words as plain
  text, the history has one entry, the formatted one.
- GNOME keeps only the first 4 MiB of a larger text. Its bytes differ from
  the full text, so such a copy still adds a second, cut entry.
