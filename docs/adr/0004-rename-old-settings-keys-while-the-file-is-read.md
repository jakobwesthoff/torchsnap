# 4. Rename old settings keys while the file is read

Date: 2026-03-24

## Status

Accepted

## Context

Torchsnap keeps its settings in the file `settings.json`, each value under
a name, its key (ADR 3). Torchsnap 0.16 wrote these keys in camelCase, such
as `mascotMode`. Later releases use snake_case, so they look for
`mascot_mode`.

A user who updates from 0.16 still has the old file. Without further help
Torchsnap would find none of the renamed keys and start with the defaults,
and the user's settings would be lost.

## Decision

**Torchsnap renames old keys while it reads the file,** before any other
code sees the settings. So the old names are known in one place, and the
rest of the app uses only the new ones. The file itself has the new names
after the next save.

Each set of renames is a routine, called a migration, with a file of its own
in `settings/migrations/` of `torchsnap-base`. The name of the file says
what it renames and from which version: `host_keys_0_16` renames the
settings of the app, `gadget_keys_0_16` those of the bundled gadgets. The
list `MIGRATIONS` in `mod.rs` has them in the order in which they run.

All migrations run each time the file is read, so a migration has to leave
a file alone that is already migrated. When a file has both the old and the
new key, the value of the new one stays and the old key is dropped.

One kind of rename does not happen here. When the id of a gadget changed,
its settings move together with its data, in a step of their own at start
(ADR 163). The migrations run before that step, so they name the gadgets by
their old ids, such as `calculator`.

## Consequences

- Somebody who goes back to 0.16 after the new version has saved finds the
  defaults for all renamed settings, as 0.16 does not know the new names.
- To remove a migration, delete its file, its `mod` line and its line in
  `MIGRATIONS`.
