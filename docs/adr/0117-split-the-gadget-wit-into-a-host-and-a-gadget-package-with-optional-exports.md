# 117. Split the gadget WIT into a host and a gadget package with optional exports

Date: 2026-11-20

## Status

Accepted

Amends [56. Version the WIT contract and both gadget SDKs in lockstep](0056-version-the-wit-contract-and-both-gadget-sdks-in-lockstep.md) (two WIT packages, each with its own next minor)

Amended by [122. Take search prefixes from gadget code and remove the 0.7
gadget interfaces](0122-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md)

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

## Context

The gadget API was one WIT package, `torchsnap:gadget@0.3.0`. Its world
exported `lifecycle`, `search`, `messaging` and `tasks`, so every gadget
had to implement all of them. `lifecycle` also carried setting changes
and shortcut presses, and `execute` answered with a closed `post-action`
enum that could not grow. The interface gate recognised only names in
the `torchsnap:gadget/` package.

## Decision

The API is two packages, both at `0.11.0`:

- `torchsnap:host` holds the 14 services a gadget imports (`logging`,
  `clipboard`, `sql-storage`, `frecency`, `settings`, `opener`, `requests`,
  `http`, `filesystem`, `assets`, `command`, `platform`, `path-resolver`,
  `website-metadata`) and the type-only `props`. It lives in
  `gadgets/gadget-sdk/wit/deps/host/`.
- `torchsnap:gadget` holds `tree`, `ui-types`, `catalog`, `ui-host`,
  `lifecycle`, `gadget-events`, `query` and `ui`, and the `gadget` world.

Until the third-party release, each step that changes a package's WIT
takes that package's next `0.x` minor, and the gadgets and fixtures in
the repository are rebuilt with it. `HOST_GADGET_API` is the `major.minor`
both packages share. `old-api-gadget` stays on the old WIT as the test
that a gadget of another API is refused.

Only `lifecycle` (`enable`, `disable`) is required. The host loads
`gadget-events`, `query` and `ui` when the component has them. It checks
each present interface on its own and names the interface in the error
when its types differ. A call for an export the component lacks is a
no-op for events and an empty answer for `query`.

`gadget-events.update` and `ui.update` answer with one list of `effect`
values per command (`dismiss`, `close-view`, `open-view`, `open-settings`,
`show-message`, `set-query`, `select`, `rerun-query`, `report-problem`,
`clear-problem`, `extension`). The host honours each effect for the entry
point it came from, drops the others and writes one warn record per call
that dropped some. `website-metadata`'s `favicon` is an optional asset
reference, since `torchsnap:host` may not use `torchsnap:gadget` types.

The interface gate judges every import by package and interface. It
skips `wasi:` imports only. It lets through the type-only `props` and
`logging`, `platform`, `assets`, `requests`, `settings` and `frecency`. It
requires the capability of the same name for the other eight host services
(`clipboard`, `sql-storage`, `opener`, `filesystem`, `path-resolver`, `http`,
`command`, `website-metadata`) and refuses every other name. A versioned
`torchsnap:*` import of another `major.minor` is reported as an API mismatch
before its name is judged.

## Consequences

- Gadgets built for `0.3` fail to load with the "rebuild" message.
- A test reads every import of the world from the WIT files and fails
  when the gate does not classify one.
- Interface names in the world must avoid WIT keywords.
