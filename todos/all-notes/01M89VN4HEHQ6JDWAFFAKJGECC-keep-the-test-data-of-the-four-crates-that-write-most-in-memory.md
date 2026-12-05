---
title: "Keep the test data of the four crates that write most in memory"
kind: refactor
component: gadget-host
origin: discussion
tags: [testing, gpui-rewrite]
---
# Keep the test data of the four crates that write most in memory

Running the tests, without building them, writes to the SSD: their temporary directories, SQLite databases (each commit with an fsync) and gadget files land in TMPDIR. Measured on 2026-11-25 at eedb3c8cb with the machine otherwise idle, one run of every test of both workspaces wrote 1.63 GB in 74 s. Four crates are 78 % of it: torchsnap-gadget-runtime 0.50 GB, torchsnap-app 0.31 GB, torchsnap-settings 0.28 GB, torchsnap-storage 0.18 GB per run. Repeat loops multiply it: ten runs of `bridge::tests` (238 tests) wrote 2.76 GB.

## Approach

1. Measure per module in those four crates (the test binaries built, one module filter per run, the SSD counter per run) to find which tests write and what: SQLite databases, plain files, or something else.
2. Per source, pick the means that keeps the test as strong as it is:
   - SQLite in memory for tests that check logic and not the file behaviour (see the related todo on an in-memory constructor for SqlStorage; it lists the tests that must stay on disk: persistence, file layout, WAL, reopening).
   - SQLite without fsync for tests that need a file but not its durability. Only as a real setting of the storage layer that production also passes (its production value is today's), never as a test-only branch: the test hooks rounds of 2026-11-24 and 2026-11-25 removed such back doors.
   - A file system seam with an in-memory implementation for tests that only read and write plain files, where that is clearer than a temporary directory.
3. Measure again with the same runs; the per-run GB of the four crates is the result.

A RAM disk for the whole build output was tried on 2026-11-25 and dropped (a full gate run filled 12 GB and the Mac started swapping); this todo keeps the data out of the file system instead.

## Relations

- Relates to: [Add an in-memory constructor to SqlStorage for tests](01M1KD7A5VTV5AWHDT1AMSZ2DR-add-an-in-memory-constructor-to-sqlstorage-for-tests.md)
