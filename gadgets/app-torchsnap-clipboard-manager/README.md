# app-torchsnap-clipboard-manager

The clipboard history as a gadget: it keeps what you copy, so you can
search it and paste it again.

> [!NOTE]
> The gadget is being built, and it keeps and shows nothing yet. The
> clipboard history you use in the app is the one in
> `crates/torchsnap-builtin-gadgets`. It holds the name "Clipboard", so a
> debug build lists this gadget as failed.

## What it does

The gadget turns a copy and a search into what the history stores and
looks up:

- A copy gets a title for its row, and a text for the search index.
  Copied files are titled by their names and found by their folders too.
- A copy that holds only HTML or RTF gets the text inside the markup as
  its search text.
- The words you type become queries of two full-text indexes. Words of
  three or more characters go to the index that matches any part of a
  word, shorter ones to the index that matches its start.

## Where to change what

Each part of the gadget has a file of its own. Start with the one your
change is about.

- To change the title of an entry or the text it is found by, look at
  `src/describe.rs`.
- To change how markup is read, look at `src/markup.rs`. It is no parser:
  a mistake there costs a search hit and nothing else.
- To change how typed words are matched, look at `src/search.rs`.

Each file has its tests beside it, and `just test-gadget
app-torchsnap-clipboard-manager` runs them.
