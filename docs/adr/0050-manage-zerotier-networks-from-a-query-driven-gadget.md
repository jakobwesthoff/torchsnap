# 50. Manage ZeroTier networks from a query-driven gadget

Date: 2026-04-30

## Status

Accepted

## Context

ZeroTier connects computers over the internet as if they were in one local
network. A program in the background, the daemon, keeps the connections. To
join or leave a network, users open the menu bar app on macOS or type a
command in a terminal.

Both take them away from the keyboard flow for something small: pick a known
network and connect or disconnect, or join a new one by its id. The launcher
is made for this. The daemon answers HTTP requests on
`http://localhost:9993`, so a gadget can do the same as the official app.

Two things can be in the way. The daemon may not run, and it only answers a
request that carries its auth token.

## Decision

**The gadget answers queries and has no view.** The user types the name of a
network or its id of 16 hexadecimal characters, and the whole interaction is
in the rows that appear.

**A row shows one of three states:** connected, joined but without a
connection, or only known from before. The daemon lists the networks that
are joined now. The gadget keeps a history of its own for the ones that the
user has left. The state decides whether the main action of the row connects
or disconnects. Another action forgets the network. An id that is in neither
list gets a row that joins it.

**A query never waits for the daemon.** It answers from the last list that
the gadget has read. When that list is older than one second, or an action
has changed a network since, the query also starts a task that reads a new
one. If something changed, the launcher asks again. The read gives up after
200 ms. An action such as joining runs in a task as well and gives the
daemon 2 seconds.

**The gadget looks for the token first and asks the user only when it finds
none.** ZeroTier writes the token to a file when it is installed, and never
changes it. So the gadget tries the known paths of the system, and then its
setting `manual_token`. When it finds no token or the daemon refuses it, a
query about ZeroTier shows a row that leads to the settings. When the daemon
does not run, a row says so.

**On macOS the gadget also takes over the networks that the official app has
saved**, in `saved_networks.json`. They only fill in what the gadget does
not know yet, as what the daemon says counts more. The gadget never writes
this file.

**The rows have fixed base scores by their state**, from 750 for a connected
network down to 125 for joining an unknown id. So they stand between those
of other gadgets, such as 1000 for a bang and 500 for opening a URL. What
the user picks often rises above all of these.

## Consequences

- The gadget needs the permissions for HTTP to the daemon, for the files
  with the token and the saved networks, and for the clipboard, to copy an
  id.
- When the daemon takes longer than 200 ms, its networks show as known from
  before, or not at all, until a later read succeeds.
- A network can't be added without joining it, and there is no action that
  only connects again.
