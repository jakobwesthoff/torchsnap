# The released gadget API

This directory holds the gadget API as the last release shipped it. Every
`just test` compares the live contract with it
(`crates/torchsnap-core/tests/api_compatibility`), so a change that breaks
a gadget built for the release is refused, or accepted on purpose in
`accepted-breaks.toml`.

| Path | What it holds |
|---|---|
| `wit/` | a copy of `gadgets/gadget-sdk/wit/`, both packages |
| `vocabulary.json` | a copy of `gadgets/gadget-ui-host/vocabulary.json`, the JSON Schema of the tree's roots and the placement rules |
| `trees/` | a copy of `gadgets/gadget-ui-host/corpus/`: hand-written trees the live host has to decode |
| `manifest-schema.json` | a copy of `gadgets/gadget-manifest/manifest-schema.json` |
| `manifests/` | a corpus: the manifest of every gadget and every test fixture, and `all-keys.toml` |
| `accepted-breaks.toml` | the breaks made on purpose |

The copy is the seed until the first release from this branch ships: the
contract at version 0.10.0, as the commit that added this directory had it.
`just api-snapshot` replaces `wit/`, both JSON files and `manifests/` with
the live ones. It leaves this README and the list alone, and refuses when
the live contract breaks the copy without an entry in the list.

## Changing the gadget API

### What counts as a break

The check names a finding as `<rule> <path>`, for example
`R3 torchsnap:host/clipboard/clipboard-error`.

- `R1` an interface is gone. `R2` a function is gone or has another
  signature. `R3` a named type is gone or has another shape. A type is
  compared with the interface that defines it, so a `use` that points at
  another interface's type of the same name is a change.
- `R4` an interface the world exports has a function the release lacks. The
  host looks up every function of an exported interface when it loads a
  gadget, so a gadget built before the function stops loading. Growth
  of an export is a new export interface.
- `R5` the world lost an import or an export.
- `R6` the versions: both WIT packages carry one `major.minor`, the live
  one is not below the released one, and any change of the WIT, the
  vocabulary or the manifest schema comes with a higher `major.minor`. A
  new major is the finding `R6 major`.
- `V1` to `V4` the vocabulary of the gadget UI may only loosen: types and
  fields stay, closed sets and the kinds of a tagged enum only grow, a field
  added to a released type is optional, a root stays an object, and a kind's
  placement (where it may stand, how many, whether it needs a key, how many
  children) never tightens. A copy in an older file format cannot be
  compared and is the one finding `V1 format`.
- `M1` to `M4` the manifest schema may only grow in ways an old manifest
  does not notice, and every manifest of the corpus still parses with the
  current parser.

An addition that passes the check still needs a higher minor. At 0.x every
minor refuses the gadgets of the previous minor, since the runtime matches
an import of a 0.x package only to the same minor. The check and the list
record the structural breaks, not that refusal.

### The list of accepted breaks

One entry per item:

```toml
[[break]]
released = "0.10.0"                              # the release the break is made against
finding = "R2 torchsnap:gadget/search/search"    # one item, as the check names it
reason = "why the break is worth it"
```

- An entry accepts the finding with the same rule whose path is the entry's
  or starts with the entry's path and a `/`.
- It names the item its rule reports on, at least: the interface for `R1`
  and `R4`, the function for `R2`, the named type for `R3`, the world item
  for `R5`, the kind or property for `V`, the key path for `M1` to `M3` and
  the manifest file for `M4`. A package or an interface cannot be accepted
  wholesale.
- An entry for the released version that accepts no finding is stale and
  fails.
- A version rule is met by a bump and cannot be accepted. `R6 major` can,
  against a release before 1.0 (the declaration of 1.0).
- An entry against a release from 1.0 on fails: from there a break is a new
  major, which first changes this guard.
- Entries against older versions stay as history.

### The release

The release commit runs `just api-snapshot` and commits the result with the
version bump. `release-build` refuses a copy that differs from the live
contract, and checks the live contract against the copy the previous tag
shipped. A tag from before this directory existed has none, so the check
reads the copy of the commit that added this directory instead.
