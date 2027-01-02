# 193. Write the clipboard history as a WASM gadget that starts empty

Date: 2026-12-31

## Status

Accepted

## Context

The clipboard history keeps what the user copies, so that they can find it
again and paste it later. It needs access to everything the user copies and
a place to store large content, such as pictures.

Torchsnap's features come as gadgets, WebAssembly components that run in a
sandbox (ADR 197). They reach the system only through interfaces of the
host, the part of Torchsnap that runs them. Those interfaces cover what the
history needs. A gadget can hear of every copy (ADR 191), write to the
clipboard (ADR 166) and store content that is larger than its memory
(ADR 190).

Releases up to 0.19.0-beta.1 had a clipboard history that was part of the
app itself. It kept its copies in a database and files of its own, which
are still on the user's disk after an update.

## Decision

The clipboard history is a gadget like the others,
`app-torchsnap-clipboard-manager`. It ships with the app, and its manifest
asks for the permissions to write and to watch the clipboard, as any other
gadget would have to.

**It starts empty.** The gadget does not take over the history of the older
releases. Their database and files hold copies that nothing shows any more,
so Torchsnap deletes them. It does this at every start, in
`crates/torchsnap-install/src/native_clipboard_history.rs`.

What the user has set up stays. The gadget has the id of the old history
and the same keys for its shortcut and its settings.

## Consequences

- After the update from such a release the history is empty once. An older
  release that is started on the same profile finds no history either.
- The history records only while the gadget runs. After an update of
  Torchsnap the gadget is compiled first. Copies made in those seconds are
  not in the history, and its shortcut does nothing.
- While the gadget is busy, for example with a search, a new copy shows up
  a moment later. It waits in the host's queue until then (ADR 191).
