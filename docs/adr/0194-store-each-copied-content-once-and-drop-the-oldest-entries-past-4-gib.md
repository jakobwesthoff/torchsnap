# 194. Store each copied content once and drop the oldest entries past 4 GiB

Date: 2026-12-31

## Status

Accepted

## Context

The clipboard history (ADR 193) stores what the user copies as entries in
its database. A copy can have several formats, such as a text with and
without its formatting, and each can have a few bytes or hundreds of
megabytes.

The user can copy the same content again. The history has to decide whether
that is a new entry. It also grows with every copy, pictures included, so
it needs a bound.

## Decision

The history has one entry for each content. The id of an entry is a hash of
its formats and their bytes. When the user copies the same content again,
the history finds the entry by this id and moves it to the front instead of
adding one. A copy that is only a part of the newest entry is left out
(ADR 198).

A program can mark its copy as short-lived or as made without the user. The
history stores such copies like any other.

**Every format is a blob,** content that the gadget stores in its database
without loading it into its memory (ADR 190). This holds for a text of a
few bytes too. So there is one way to store, read, paste and delete content.

**The order is a number.** Each entry has a number, `seq`, which grows with
every copy. An entry that moves to the front gets a new one. The list and
the search follow this number.

**At most 4 GiB.** The manifest of the gadget sets this size for the whole
database. When a new copy has no room, the oldest entries go until it fits.
If it does not fit at all, they stay.

## Consequences

- When large copies fill the history, it loses entries before the time ends
  for which the user wants to keep them.
- The 4 GiB must not become much smaller. Torchsnap keeps 1 % of the
  database free of blobs, and the search index of a new copy has to fit in
  there.
- A picture that is copied once as PNG and once as JPEG makes two entries.
