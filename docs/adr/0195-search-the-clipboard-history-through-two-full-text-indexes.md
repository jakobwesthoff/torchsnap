# 195. Search the clipboard history through two full-text indexes

Date: 2026-12-31

## Status

Accepted

## Context

The user finds an old copy in the clipboard history (ADR 193) by typing a
part of it. That part can be the middle of a word, and it can be very
short.

SQLite, the database of the history, can keep a full-text index, which
makes the words of a text searchable. No kind of index fits both cases. One
that knows any three characters in a row finds the middle of a word, but it
can't look up fewer than three. One that knows whole words can find short
ones, but not the middle of a word.

## Decision

The history keeps two full-text indexes over the same text:

- One has any three characters in a row. It serves search words of three
  characters or more.
- The other has whole words and their beginnings. It serves search words of
  one or two characters.

A search with words of both kinds asks both indexes.

## Consequences

- A search word of one or two characters finds only words that begin with
  it.
- Every copied text is in two indexes, and an entry that is deleted has to
  leave both. ADR 196 says how that happens, and ADR 201 what it means for
  clearing the whole history.
