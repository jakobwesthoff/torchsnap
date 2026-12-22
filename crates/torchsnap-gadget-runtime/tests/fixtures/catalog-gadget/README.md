# Catalog Test Gadget Fixture

Test-only WASM gadget that publishes its catalog through the
`catalog.publish` import. Its trees are built by hand from the generated
bindings, not through the SDK, so the host is tested against what any
component can send. It declares no permissions: `catalog` is open to
every gadget.

| Call | What the guest publishes |
|---|---|
| `enable` | one entry, the same as app-torchsnap-hello-world's `Say Hello` |
| `search("replace")` | one entry with the key `replaced` |
| `search("clear")` | an empty `ts.results` tree |
| `search("refuse")` | a tree whose root is `ts.inline` |
| `search("flood")` | 100 lists in a row; the last holds `flood-99` |
| `search("trap")` | nothing, the call traps |
| `setting-changed` of `publish_key` | one entry keyed by the value |

Every other call is a no-op copy of the minimal gadget.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
