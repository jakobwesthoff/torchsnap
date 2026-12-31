# 122. Write the clipboard history as a WASM gadget that starts empty

Date: 2026-12-31

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [50. Send the gadget UI tree as strict JSON between an author crate and a host crate](0050-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md)

Amends [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md)

Amends [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md)

Amends [86. Keep the crate and dependency tables in the architecture test](0086-keep-the-crate-and-dependency-tables-in-the-architecture-test.md)

Amends [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md)

Amended by [124. Leave out a copy that is a part of the newest entry](0124-leave-out-a-copy-that-is-a-part-of-the-newest-entry.md): a copy that is only a part of the newest entry adds no entry.

Amended by [131. Clear the clipboard history in parts and list 262,144 entries](0131-clear-the-clipboard-history-in-parts-and-list-262-144-entries.md): "Clear history" deletes in parts and not in one transaction, a copy made after it stays unless it falls in the same second as the newest entry, and a list holds 262,144 entries.

Amended by [134. Keep a small preview beside each picture of the clipboard history](0134-keep-a-small-preview-beside-each-picture-of-the-clipboard-history.md): an image entry holds a preview blob beside its content, and a files entry shows no picture.

## Context

The clipboard history was compiled into the app, in the crate
`torchsnap-builtin-gadgets`, with its own database, files and watch of the
clipboard. A WASM gadget can hold the history now. It keeps large content
as blobs, handles to bytes the host stores for it (ADR 116, ADR 119), and
it hears of every copy through the clipboard watch (ADR 120).

## Decision

**A gadget like the others.** The history ships as the bundled gadget
`app-torchsnap-clipboard-manager` with the permissions `clipboard` and
`clipboard-watch`. It keeps the id, the view, the catalog entry, the
shortcut and the settings keys of the built-in history.

**It starts empty.** The old history is not moved into the gadget.
Every start deletes its database and files, under the gadget's id and
the id before it, as they hold copies that nothing shows any more.

**The built-in history goes.** The crate `torchsnap-builtin-gadgets` is
removed with it, and the host logic loses that layer.

**The history hears of copies as any gadget does,** through the clipboard
watch (ADR 120) and no longer through the port `SystemClipboard` (ADR 75).
Without a clipboard service it starts, and a note in Settings says that
Torchsnap cannot watch the clipboard.

**One entry per content.** The id of an entry is a BLAKE3 hash of its
formats and their bytes, so copying the same content again moves the
entry to the front.

**Every format is a blob,** also a text of a few bytes. There is one way
to store, read, paste and delete content.

**The order is a number of its own.** The list and both search indexes
follow `seq`, which grows with every copy. An entry that moves to the
front gets a new one.

**Two full-text indexes.** One matches whole words and their beginnings,
for search words of one or two characters. The other matches any three
characters in a row, for longer ones.

**A bound of 4 GiB.** When a new copy has no room, the oldest entries go.

**Removing overwrites.** "Remove" and every move to the front take the
text out of the indexes with their `secure-delete` switch on. The host
overwrites the freed pages (ADR 117). Entries that expire or make room for a
new copy go without the switch, as that is much faster.

**"Clear history" is one transaction** that empties the indexes, deletes
the blobs and then the entries. The settings action only starts it, as
it can take longer than the host waits for an action.

**A clean-up after it and after a new storage time.** The gadget
optimizes both indexes and vacuums the database (ADR 118). The place of
the statistics in Settings says so until it is done.

## Consequences

- The history is empty once after the update, and an older release
  started on the same profile finds no history.
- The words of an entry that expired or made room can stay in the database
  file until the indexes merge that part or a clean-up runs.
- The history holds at most 4 GiB.
- The history does not answer while the database is cleaned up, and
  copies made meanwhile wait in the host's queue (ADR 120).
- A list of files with a path that is not UTF-8, or over 8 MiB, does not
  reach the history.
- A copy made in the second after "Clear history" is deleted with the
  rest.
- A list shows at most 200,000 entries.
- In the first seconds after an update the gadget compiles. Copies made in
  that time are lost, and its shortcut does nothing.
- A copy shows in the history a moment later while the gadget is busy, for
  example with a search or a "Remove".
