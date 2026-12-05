# 137. Remove the manifest level key

Date: 2026-11-25

## Status

Accepted

Amends [93. Declare the gadget API in the manifest and check it before a gadget starts](0093-declare-the-gadget-api-in-the-manifest-and-check-it-before-a-gadget-starts.md) (the `[gadget]` table has no `level`)

## Context

ADR 93 gave the `[gadget]` table of a manifest an optional `level`, a positive
integer naming the UI level the gadget uses. Level 1 was the only level the host
had, and a higher one was refused like a newer API. `cargo torchsnap build`
wrote `level = 1` into a manifest that had none, and a manifest tool test
required `api` and a `level` in every manifest under `gadgets/`.

ADR 136 removed the version-skew layer of the UI tree, including `HOST_LEVEL`
and its refusals. A gadget built for a newer host fails at load through the
manifest's `api` check.

## Decision

The `[gadget]` table has no `level` key. The host reads none, checks none and
refuses none, `cargo torchsnap build` writes none, and the manifest schema, the
`all-keys.toml` corpus entry, the manifests under `gadgets/` and the released
copy in `gadgets/released-api/` carry none. The check of a manifest against the
host is the `api` check of ADR 93.

## Consequences

- `HOST_GADGET_LEVEL`, `check_level`, `ManifestError::InvalidLevel` and the
  tool's `DEFAULT_LEVEL` are gone.
- The tool test over the repository's manifests requires `api` in every one and
  no key the host does not read.
