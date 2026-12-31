# 22. Manage ZeroTier networks from a query-driven gadget

Date: 2026-04-30

## Status

Accepted

Amended by [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md): the actions of a network are commands in fixed slots, and a missing token leads to the settings through the effect `open-settings`.

## Context

`zerotier-one` runs as a local daemon and exposes its management surface as a
small HTTP API on `http://localhost:9993`. Users manage networks through the
official menu-bar UI on macOS or the CLI elsewhere, both of which pull them
out of the keyboard context for what is a launcher-shaped action: given a
known network, connect or disconnect, and given a new id, join. The gadget has
to list every joined network and every network the user joined and left
before, attach the right action to each, and degrade gracefully when the
daemon is absent or the auth token is wrong.

## Decision

**A query-driven gadget with no view.** The gadget answers `query.answer` with
rows. Typing a network's name or its 16-character hexadecimal id is the whole
interaction. It has a `manual_token` setting for the auth token and no settings
page.

**Three states per network,** derived from the union of the live `GET /network`
answer and the gadget's own history table:

| State | Origin | Meaning |
|---|---|---|
| `Connected` | live, `status == OK` | traffic flowing |
| `JoinedOffline` | live, any other status | joined but not connected (`REQUESTING_CONFIGURATION`, `ACCESS_DENIED`, `AUTHENTICATION_REQUIRED`, `NOT_FOUND`, `PORT_ERROR`, unknown) |
| `KnownOnly` | history only | seen before, the daemon has left it |

The state sets the label of the primary action (Disconnect for the first two,
Connect for the last) and the subtitle badge. Forget is always available as a
secondary action. A bare 16-character id that is not in the history gets a
synthetic row, "<id> · Join ZeroTier Network", with the action "Join".

**Reads that never hold a query.** A query answers from the last list of
networks the gadget read. When that list is older than one second
(`DEFAULT_TTL`), the query also starts a task that reads a new one, with a
timeout of 200 ms (`SEARCH_TIMEOUT_MS`), and searches again if the list
changed. Actions that change a network (Connect, Disconnect, Forget) make
the next query read the list again, and they and the token check (`/status`)
run with a timeout of 2 seconds in tasks of their own.

**The auth token is found, then pasted.** ZeroTier writes the token when it
is installed and never rotates it, so the lookup runs when the gadget is
enabled and again when the user edits `manual_token`. The gadget tries the
canonical paths of the platform in order, each declared under
`[permissions.filesystem]`: on macOS the user-side copy the official UI makes
and then the system path, on Linux the daemon's path, on Windows the
`ProgramData` path. Without a result it uses `manual_token`. Without either
the gadget is unconfigured, and a query with a ZeroTier context shows an entry
"token not configured" with a `primary` action labelled "Open settings" that
answers with the effect `open-settings`. A single `GET /status` validates the
token and sorts the outcome into validated, rejected, daemon unreachable and
unconfigured, which the failure rows word.

**`saved_networks.json` is merged on macOS.** The official UI keeps previously
joined networks in `~/Library/Application Support/ZeroTier/saved_networks.json`.
The gadget reads it through the filesystem import and merges it into its
history table with `INSERT OR IGNORE` semantics: an imported entry fills in
only what the gadget does not know, the daemon's observations stay
authoritative, and the gadget never writes the file back.

**Scores.** Entries carry a base score that is added to the host's per-match
score: 750 for Connected, 450 for JoinedOffline, 250 for KnownOnly and 125 for
the synthetic connect row. They sit between the bundled anchors (bangs at
1000, open-url at 500), and frecency adds up to about 3000 on top.

## Consequences

- The gadget needs the permissions `http` for `http://localhost:9993`,
  `filesystem` read for the token and saved-networks paths, `path-resolver`,
  `clipboard` and `[storage.sql]` for its history.
- A daemon that needs longer than 200 ms for its answer shows its joined
  networks as stored ones, or not at all, until a later read succeeds.
- There is no add-by-id without joining, no force-reconnect and no prefix:
  the bare id triggers the connect row.
