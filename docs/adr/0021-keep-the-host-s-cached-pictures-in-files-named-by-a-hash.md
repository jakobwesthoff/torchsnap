# 21. Keep the host's cached pictures in files named by a hash

Date: 2026-03-27

## Status

Accepted

## Context

Torchsnap keeps copies of pictures on disk so that it doesn't have to make
or load them again, for example the icons of applications and the favicons
of websites. These pictures belong to the host, the part of Torchsnap that
runs the gadgets.

The host also has SQLite databases of its own, but it does not keep pictures
in them. So the pictures need another place, where the host finds one again
by a text such as the address of a favicon.

## Decision

The host keeps cached pictures as plain files, through the type
`FileStorage` in `torchsnap-storage`.

**The name of a file is a hash.** `FileStorage` takes only a `StorageKey`
as the key, which holds a blake3 hash of the text. Since it is a type of
its own, a raw text can't be used as a file name by mistake.

**The files are spread over subdirectories.** A file lies in a directory
named after the first two characters of its hash, so that no directory
grows too large.

**`FileStorage` knows nothing about the content.** It does not look at the
bytes and does not decide when a file is out of date. Each cache that uses
it, such as the one for application icons, has rules of its own for that.

## Consequences

- A favicon and the database row that names it are two separate writes. One
  can be there without the other.
- The hash does not lead back to the text. Whoever has to know what a file
  belongs to keeps that somewhere else, as the favicon cache does in its
  database.
- A gadget can't use `FileStorage`. It keeps large content in its own
  database (ADR 190).
