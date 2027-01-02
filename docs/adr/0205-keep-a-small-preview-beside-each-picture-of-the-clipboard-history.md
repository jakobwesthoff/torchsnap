# 205. Keep a small preview beside each picture of the clipboard history

Date: 2026-12-31

## Status

Accepted

## Context

The clipboard history (ADR 193) keeps a copied picture as it was copied, so
that pasting gives the same picture again. When the user selects such an
entry, the history shows the picture in the pane beside the list.

A copied picture can have dozens of megapixels, and the launcher draws
stored pictures only up to a certain size (ADR 192). A gadget such as the
history can have Torchsnap make a smaller picture from a stored one
(ADR 204).

## Decision

An entry for a picture also holds a preview, a small version of the
picture. The pane shows only the preview and never the picture itself.
Pasting gives the picture as it was copied.

**Wide enough for the pane.** The preview is a WebP file with a quality of
85. It is at most 1200 pixels wide, as the pane draws it across its full
width and this is enough for a screen of high density. It may be up to 4096
pixels high, which leaves room for tall pictures.

**The entry comes first.** The history stores the copy and shows the entry
at once. Then it asks for the preview and adds it when it is ready, unless
the entry is gone by then. When the database is full, the oldest entries
make room for a preview as they do for a copy (ADR 194).

**Only pictures have one.** Copied files are an entry for files, even when a
picture comes with them, and show a file icon.

**Some pictures have no preview.** Torchsnap can't read every format, and it
refuses pictures past the limits of ADR 204. The entry is kept all the same
and pastes the original. Its title names the format, or the size if
Torchsnap can read that. A preview for more formats on macOS is a todo,
`01MB67Z9B9E0FYMTB5SFX1XW10-show-a-preview-of-copied-heic-pictures-on-macos.md`.

## Consequences

- A preview takes room in the 4 GiB of the history. The statistics in the
  settings count only what the user copied.
- An entry can lack its preview, for example when Torchsnap quits before it
  is stored. When the user copies the picture again, the history makes it.
- The preview has no colour profile, the data that says how its colours are
  meant. So a picture with very strong colours can look paler in it.
