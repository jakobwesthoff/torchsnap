---
title: "Keep the app icon cache in a SQLite database"
kind: improvement
component: backend
origin: discussion
tags: [performance]
---
# Keep the app icon cache in a SQLite database

Filling the app icon cache is slow because each icon is flushed to disk before the next one is written. The icons move into a SQLite database, which writes them much faster and still holds only whole icons after a crash. Found on 2026-12-30 while measuring whether SQLite could replace the file caches.

## Context

`IconCache` in `crates/torchsnap-gadget-services/src/images/icons/icon_cache.rs` stores each icon as a WebP file through `FileStorage::store` in `crates/torchsnap-storage/src/file_storage.rs`. `store` writes a temporary file, calls `sync_all` and renames it. The flush is there because a file cut short by a crash could not be told from a whole one.

Measured with 3,000 files of 5 to 60 KiB (Linux, NVMe with btrfs, 2026-12-30):

| | Write all |
|---|---|
| Files with the flush, as today | 19.5 to 20 s |
| Files without the flush | 0.24 s |
| SQLite, one by one | 1.3 s |

A single warm icon takes about 0.012 ms to read as a file and 0.021 ms from SQLite. The launcher reads icons only for the rows it shows and keeps the decoded ones in memory.

## Decisions

- SQLite, decided 2026-12-30. The slower read of 0.021 ms per icon doesn't matter, and nothing more needs measuring first.
- Files without the flush were not chosen: after a power cut a file can be empty or cut short, and the cache would have to recognise that.

## What changes

- `CachedIcon` holds a path today and staleness uses the file's time. Both need a new form.
- `LauncherJobs` in `crates/torchsnap-app/src/models/launcher_jobs.rs` loads cached icons on several threads, while `SqlStorage` has one connection behind a lock. One connection is enough for the few rows on screen.
- The old icon files are deleted. They are a cache and are drawn again.

## Relations

- Relates to: [Retention cleanup can delete favicons that are still referenced](01KWG1Z574BRZA6N2FFJNHVG9F-retention-cleanup-can-delete-favicons-that-are-still-referenced.md), which moves the favicons into a database
