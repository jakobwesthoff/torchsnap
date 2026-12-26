---
title: "Keep the CI cache from deleting build output older than a week after a dependency change"
kind: chore
component: project
status: needs-discussion
origin: discussion
tags: [ci, performance]
---
# Keep the CI cache from deleting build output older than a week after a dependency change

After a change of `Cargo.lock` or the toolchain, `Swatinem/rust-cache@v2` restores the newest older cache and then deletes every build output in it that is older than a week. When most of the cache is that old, `just fullcycle` runs almost cold in CI: 50 to 61 minutes instead of about 33. The workflow is `.github/workflows/ci.yml`, whose three jobs `fullcycle`, `visual` and `portable` all use the action.

## Finding

Read in the action's source at `v2` (commit `d1527c8f`, 2026-12-26):

- `src/restore.ts`: when the restored key is not a full match, it calls `cleanTargetDir(workspace.target, [], true)` for each workspace.
- `src/cleanup.ts`: with that last argument (`checkTimestamp`) the cleanup removes the entries of `build`, `.fingerprint` and `deps` whose modification time is more than a week back.
- No input of the action turns this off.
- A failed run saves no cache (`cache-on-failure` is `false` by default), so the run after it starts from the same old cache.

Measured on the `fullcycle` job's `just fullcycle` step (runs up to 2026-12-26):

| Cache | Duration |
|---|---|
| full match | 32 to 33 min |
| partial match, most outputs kept | 27 to 35 min |
| partial match, two runs almost cold | 50.7 and 61.0 min |

The longest whole job took 67.3 minutes. The jobs have a limit of 100 minutes, so such a run finishes and saves its cache. That the cleanup caused the two slow runs is inferred from the source and the times, not proven from their logs.

The size of the cache is no problem: 11.8 GB in 9 entries on 2026-12-26, 4.2 GB of them current. GitHub removes the superseded entries itself, after 7 days without use or once the limit (10 GB by default) is passed.

## Options

- Leave it. The cost is up to half an hour more for the first run after a dependency change, when the cache is older than a week.
- Refresh the modification times of the target directories. The cleanup runs inside the action's restore step, so this has to happen before the cache is saved, or the restore has to be done by something else. Whether cargo still takes the outputs as fresh afterwards has to be checked.
- Use `actions/cache` directly for the target directories, with our own rule for what is deleted. Without a cleanup the cache grows with every dependency change.

Two smaller settings save space but do not help against the cold runs: `save-if` limited to `main`, so pull requests cannot push out its entries, and no cache for the `portable` job (about 1 GB).

## Open questions

- Is the time worth a cache rule of our own?
- Do the logs of the next slow run show that the cleanup removed most of the target directory?

Any change here can only be tested with runs on GitHub. They need pushes, and those need the maintainer's word.
