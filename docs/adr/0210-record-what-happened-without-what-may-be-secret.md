# 210. Record what happened without what may be secret

Date: 2027-01-01

## Status

Accepted

## Context

The log file (ADR 98) is read to learn what Torchsnap did: what was searched
and run, whether a copied text arrived, what a request came back with. The
records that answer this name what the user typed and what they worked with.

The same file leaves the user's machine when they attach it to a bug report.
A URL that they typed can hold a key or a token, and what they copied can be
a password.

## Decision

**What the user did is recorded at the level `debug`.** There is a record
for each search with the text that was typed, for each entry of the launcher
that was run, for each copy that arrives and what a gadget did with it, and
for each HTTP request of a gadget. The clipboard history also records when
it deletes old entries. By default the file takes only warnings and errors,
so these records are in it only when the user chose a more verbose level.

**No record holds what was copied.** The record of a copy has its formats
and its size. When the user runs an item in the view of a gadget, the record
names only the view. The title of the item could be a copied text, as it is
in the clipboard history.

**A URL is written without the parts where secrets usually are.** These are
the query, the fragment after `#`, and a user name and password before the
host. Torchsnap cuts them from the typed text, from the name of an entry,
from the address of a request and from the reason a gadget gives for a
failure. The function for it is `urls_without_secrets`.

**A failed request is recorded with the kind of the error and its root
cause.** The errors in between are left out, as the HTTP client names the
full URL there.

**The events of a gadget are recorded in full.** An event tells a gadget what
happened, for example that the user ran an action, changed a setting or typed
in a view. The record of the call that hands the events over lists them as
they arrived. So it can hold a whole URL, or a token that the user entered as
a setting. The record has the level `debug`, and `error` when the call fails.
After a failure it is in the file at the default level too.

## Consequences

- New code that records something the user typed or worked with passes it
  through `urls_without_secrets`, and never records the content of a copy. The
  events of a gadget are the exception.
- The typed text itself stays in the record. A secret that is not part of a
  URL is not recognised.
- Other records write a URL as it is (ADR 100). This includes what a gadget
  logs itself.
