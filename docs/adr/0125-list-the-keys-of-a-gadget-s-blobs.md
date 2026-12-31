# 125. List the keys of a gadget's blobs

Date: 2026-12-31

## Status

Accepted

Amends [119. Store blobs in a gadget's database](0119-store-blobs-in-a-gadget-s-database.md)

## Context

A gadget stores large content as blobs under keys (ADR 119) and describes
them with rows of its own. A row that it deletes without its blob leaves
bytes that nothing names. The gadget cannot find them again: it has no call
that lists its keys, and its SQL may not read the blob tables.

## Decision

`sql-handle` gets `blob-keys`. It answers the keys of the finished blobs
that sort after a given key, in byte order, at most 1,000 of them. Without
a given key it starts at the first one, and an empty list means there are
no more. After SQLite rolled the gadget's transaction back, the call is
refused until the gadget ends that transaction, as a query is. The host and
the SDK's fake call one function for it.

The function joins API 0.19, which no release has shipped yet (ADR 26).

It takes no prefix, and no call deletes by prefix: a list and `delete-blob`
do both. It answers no sizes, as `open-blob` tells the size of a blob.

## Consequences

- A gadget can find and delete the blobs that its rows no longer name.
- A page starts after a key and not at a position, so a gadget that deletes
  between two pages misses no blob.
- A page holds at most 128,000 bytes of keys.
