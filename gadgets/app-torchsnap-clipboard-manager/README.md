# app-torchsnap-clipboard-manager

This gadget is Torchsnap's clipboard history. It keeps what you copy, so
you can search it and paste it again.

## What it does

Each copy becomes an entry with a title. A copy that an app marks as secret,
as password managers can, never reaches the history. The launcher lists the
entries, newest first. Type a part of a copied text, and the list narrows to
the entries that hold it.

The list shows at most 262,144 entries, the newest first. When yours is not
among them, type more of its text, so that fewer entries match.

- Copied files have their names as the title. You find them by their
  folders too.
- A copy that holds only HTML or RTF is found by the text inside the
  markup.
- A copy that holds a picture and no text is titled by the picture's size,
  such as "Image (3840×2160)", or by its format when Torchsnap can't read it.
- A search word of three or more characters matches any part of a word. A
  shorter one matches only the start of a word.

The entry you select shows beside the list: its text, its files or a preview
of its picture, with its type and the time you copied it. "Copy to Clipboard" puts
it back on the clipboard in every format it had and closes the launcher.
Unless you turn that off in the settings, the entry then moves to the top of
the list. "Remove" deletes it.

On the gadget's settings page you choose how long entries are kept, and
with "Bring to front on paste" whether a pasted entry moves to the top. The
page also shows how many entries the history holds and the storage they
take, and "Clear history" deletes all of them.

## How the history is kept

The history lives in the gadget's own database. An entry is a row with its
title and its search text. The content is stored next to it as blobs, one
for each format of the copy. A blob is binary content that the database
keeps under a key.

- A picture has a small copy beside it, its preview. The gadget makes it with
  the `images` interface right after it stored the entry, so the preview shows
  a moment later. A picture that got none gets one when you copy it again.
- When you copy something the history already holds, its entry moves to the
  top of the list.
- A copy with fewer formats than the newest entry, all of them in that entry
  with the same bytes, changes nothing, also when an older entry holds the
  same. GNOME makes such a copy when you close the app you copied from.
- When a new copy has no room within the `max-size` of `manifest.toml`, the
  oldest entries go.
- When you remove an entry, its words leave the search index at once.
  Entries that are past their storage time or that make room for a new copy
  are deleted a faster way, and their words can stay in the database file
  for a while.
- "Clear history" deletes the entries in parts, the oldest first. The request
  is stored in the database, so it goes on after a restart. At the end the
  gadget builds the search indexes anew.
- After "Clear history" or a new storage time, the gadget cleans up its
  database, so that no deleted words stay in it and free space goes back to
  the disk. The statistics say so until it is done.

## Where to change what

Each part of the gadget has a file of its own. Start with the one your
change is about.

- To change the list, its rows, what their actions do or what it says when
  it is empty, look at `src/view.rs`.
- To change what shows beside the list for the selected entry, look at
  `src/detail.rs`.
- To change which copies are recorded, when entries expire, when the
  database is cleaned up or when a pasted entry moves to the top, look at
  `src/lib.rs`. The settings page is declared in `manifest.toml`.
- To change the size or format of a preview, look at `src/lib.rs`.
  `src/record.rs` decides which copies get one.
- To change the statistics on that page, look at `src/statistics.rs`.
- To change what is stored or deleted, look at `src/history.rs`. The tables
  and the search indexes are in `migrations/001_init.sql`.
- To change how a copy becomes an entry, or which copy adds none, look at
  `src/record.rs`.
- To change the title of an entry or the text it is found by, look at
  `src/describe.rs`.
- To change how the text is taken out of HTML and RTF, look at
  `src/markup.rs`.
- To change how typed words are matched, look at `src/search.rs`.
- To change what a search looks up in the indexes, or how deleted words
  leave them, look at `src/index.rs`.
- To change how much of a stored copy is read for its title, its search text
  and its detail, look at `src/content.rs`.

Each file has its tests beside it, and `just test-gadget
app-torchsnap-clipboard-manager` runs them.
