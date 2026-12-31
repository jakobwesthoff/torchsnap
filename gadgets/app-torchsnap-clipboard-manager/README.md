# app-torchsnap-clipboard-manager

The clipboard history as a gadget: it keeps what you copy, so you can
search it and paste it again.

> [!NOTE]
> The gadget is being built. Its list and its search work, but it does not
> record, paste, remove or expire anything yet. The clipboard history you use
> in the app is the one in `crates/torchsnap-builtin-gadgets`. Both are named
> "Clipboard", and the app refuses a second gadget of that name, so a debug
> build lists this one as failed.

## What it does

Each copy becomes an entry with a title. The launcher lists the entries,
newest first. Type a part of a copied text, and the list narrows to the
entries that hold it.

- Copied files have their names as the title. You find them by their
  folders too.
- A copy that holds only HTML or RTF is found by the text inside the
  markup.
- A search word of three or more characters matches any part of a word. A
  shorter one matches only the start of a word.

## How the history is kept

The history lives in the gadget's own database. An entry is a row with its
title and its search text. The content is stored next to it as blobs, one
for each format of the copy. A blob is binary content that the database
keeps under a key.

- When you copy something the history already holds, its entry moves to the
  front.
- When a new copy has no room within the `max-size` of `manifest.toml`, the
  oldest entries go.
- When you remove an entry, its words leave the search index at once.
  Entries older than `retention_days` are deleted a faster way, and their
  words can stay in the database file for a while.

## Where to change what

Each part of the gadget has a file of its own. Start with the one your
change is about.

- To change the list, its rows or what it says when it is empty, look at
  `src/view.rs`.
- To change what is stored or deleted, look at `src/history.rs`. The tables
  and the search indexes are in `migrations/001_init.sql`.
- To change how a copy becomes an entry, look at `src/record.rs`.
- To change the title of an entry or the text it is found by, look at
  `src/describe.rs`.
- To change how the text is taken out of HTML and RTF, look at
  `src/markup.rs`.
- To change how typed words are matched, look at `src/search.rs`.

Each file has its tests beside it, and `just test-gadget
app-torchsnap-clipboard-manager` runs them.
