# 127. Share the gadget manifest rules between the host and the SDK's test harness

Date: 2026-11-21

## Status

Accepted

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

Amends [17. Formalize plugin ID as canonical identifier for all
subsystems](0017-formalize-plugin-id-as-canonical-identifier-for-all-subsystems.md)
(a refused id names the id to use; reverse-domain ids are written with
hyphens)

## Context

The host read a gadget's `manifest.toml` with `Manifest::parse` in
`torchsnap-core`. The SDK's `testing` feature read the same file as a
plain TOML table and took only `[settings]`, the `[shortcuts]` defaults,
`[permissions]` and the `[storage.sql]` migrations from it. A gadget's
tests passed with a manifest the host refuses at load: a bad cron
schedule, a settings page the host refuses, a path outside the gadget, a
bad `api` or `level`.

The parse accepted unknown keys in every table, so a misspelt permission
such as `sql_storage = true` read as no permission. `version` was free
text, though install compares versions as semantic versions to tell an
update from an older version. A refused gadget id named the character
that was wrong and nothing else.

## Decision

**One crate holds the manifest rules.** `torchsnap-gadget-manifest`
(`gadgets/gadget-manifest/`, a member of the gadgets workspace) holds
the schema, `Manifest::parse` and every check it runs, the error types
that word a refusal, the settings page model, the `${...}` path
variables and the path guard. It is native only, empty on WebAssembly,
and depends on no other `torchsnap-*` crate (the crate rules of ADR
0073 and `tests/architecture/dependencies.rs`). Core re-exports it under its old
module paths and keeps what only the host does with a manifest: the
rules for the prefixes a gadget names in code, the capability requests
built from its tables, and finding the manifest error in a failed load.

**The SDK's test harness parses as the host does.** `testing::start`
and `Fakes::load_manifest` call `Manifest::parse` and
`Manifest::check_gadget_api`. A refused manifest fails them with
`the host refuses <dir>/manifest.toml: `, the line the Gadgets page
shows, and the rest of the error on further lines. That line comes from
`chain::refusal_line`, which `LoadFailure::reason` calls too. The fakes
take the grants from the parsed manifest, with HTTP origins in the form
the host compares.

**An unknown permission key refuses the manifest.** A key that
`[permissions]`, one of its tables or a `[[permissions.command]]` rule
does not know is a TOML error naming the key.

**An unknown key at the top warns.** A key of the manifest's root or of
its `[gadget]` table that the host does not read is listed in
`Manifest::unknown_keys`. The host loads the gadget and writes one
warning per key to the gadget's console, and the SDK's test harness
prints the same line. Keys inside the other tables are not looked at. A
manifest for another gadget API is read no further than its header, so
none of its keys is judged.

**`version` is a semantic version.** The parse checks it with the
header, for every gadget API. Install's version relation is an update,
the same version or an older one; it has no case for versions it cannot
order.

**Gadget ids keep their rule and name the id to use.** An id is
lowercase letters, digits and hyphens, with no hyphen at either end; two
hyphens in a row are allowed. A refused id names the id the author most
likely meant: accents and ligatures folded to plain letters, lowercase,
every other character a hyphen, no hyphen at either end (`app.calc` to
`app-calc`, `plügin` to `plugin`). A reverse-domain id is written with
hyphens, such as `app-torchsnap-calculator`; a dot stays refused.

**Entry ids and `tasks`.** Schedule, shortcut and settings item ids and
view names follow one rule, lowercase letters, digits and inner hyphens, and
the parse refuses an id outside it and two items of one page with one id. The
SDK's test harness refuses a view name outside the rule when the gadget
starts. A manifest with `[[tasks]]` is refused like `[gadget] prefixes`,
with a message that names `[schedules.<id>]` (ADR 130).

## Consequences

- A gadget's own tests fail on everything `Manifest::parse` refuses, in
  the host's words. They do not check what the host checks later, at
  load: the compile of `[permissions.filesystem]` read patterns, the
  shape of the prefixes in code, the presence and size of the wasm, icon
  and migration files, the interface gate and the argv rules of a
  command.
- An installed gadget whose manifest breaks one of these rules no longer
  loads, and a banner on the Gadgets page names the problem. The banner
  offers Uninstall: the archive stays as a backup until the restart, so
  Undo restores it, and the gadget's data goes at the next start as for
  any uninstall. Installing a new version over it keeps the gadget's data
  and keeps the old archive as the backup, so Undo restores that archive.
- The gadgets lockfile holds the crate's dependencies (cron, globset,
  regex, url, semver, unicode-normalization and theirs) for native
  targets.
