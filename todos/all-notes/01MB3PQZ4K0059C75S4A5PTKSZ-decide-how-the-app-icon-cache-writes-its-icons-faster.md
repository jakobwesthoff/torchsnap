---
title: "Decide how the app icon cache writes its icons faster"
kind: investigation
component: backend
status: needs-discussion
origin: discussion
tags: [performance]
---
# Decide how the app icon cache writes its icons faster

Filling the app icon cache is slow because each icon is flushed to disk before the next one is written. Found on 2026-12-30 while measuring whether SQLite could replace the file caches. Two ways would make it faster: leave the flush out, or keep the icons in a SQLite database. Nobody measured how much of the first fill in the app is the flush and how much is drawing the icons.

## Context

`IconCache` in `crates/torchsnap-gadget-services/src/images/icons/icon_cache.rs` stores each icon as a WebP file through `FileStorage::store` in `crates/torchsnap-storage/src/file_storage.rs`. `store` writes a temporary file, calls `sync_all` and renames it. The flush is there because a file cut short by a crash could not be told from a whole one.

Measured with 3,000 files of 5 to 60 KiB (Linux, NVMe with btrfs, 2026-12-30):

| | Write all |
|---|---|
| Files with the flush, as today | 19.5 to 20 s |
| Files without the flush | 0.24 s |
| SQLite, one by one | 1.3 s |

| Read all 3,000 | Files | SQLite, one connection | SQLite, one connection per thread |
|---|---|---|---|
| One thread, warm (calculated from the time per icon) | 36 ms | 63 ms | |
| Four threads, warm | 10 ms | 69 ms | 16 ms |
| One thread, cold | 704 ms | 233 ms | |
| Four threads, cold | 110 ms | 409 ms | 60 ms |

- A single warm icon takes about 0.012 ms as a file and 0.021 ms from SQLite. Reading is not the bottleneck either way.
- The app reads in several threads: `LauncherJobs` in `crates/torchsnap-app/src/models/launcher_jobs.rs` loads cached icons on the shared blocking pool. `SqlStorage` has one connection behind a lock, so these reads would queue.

## Options

1. **Files without the flush.** A small change and the fastest. After a power cut an icon file can be empty or cut short. `IconCache` checks only the file's time, so a broken icon would stay until its app changes. The cache would have to throw away an icon that does not decode and draw it again.
2. **A SQLite database.** Whole icons after any crash. `CachedIcon` holds a path today, and staleness uses the file's time, so both change. Reads in parallel need more than one connection.
3. **Leave it.** The cost comes only with the first fill and with new apps.

## Open questions

- How long does the first fill take in the app, and which part of it is the flush? Without this number none of the options is worth the work.
- Does the macOS flush cost as much? The numbers above are from Linux.
- Does a user notice the first fill at all?

## Relations

- Relates to: [Retention cleanup can delete favicons that are still referenced](01KWG1Z574BRZA6N2FFJNHVG9F-retention-cleanup-can-delete-favicons-that-are-still-referenced.md), which moves the favicons into a database
