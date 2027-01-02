# The released gadget API

This directory holds the gadget API as the last release shipped it: the
WIT files, the manifest schema, and the manifests of every gadget and
test fixture at that time. Users keep gadgets installed across updates,
so a gadget built for one release should keep loading in the next. The
copy here is what lets the tests notice when a change would stop that.
You'll end up here when `just test` refuses a change to the gadget API.

## How it fits together

Every `just test` compares the live contract with this copy, in
`crates/torchsnap-gadget-host/tests/api_compatibility`. A change that an
old gadget would notice is a break, and the test fails on it. You can
make one on purpose by raising the version, and a few findings also take
an entry in `accepted-breaks.toml`.

Before 1.0 the rules are looser. At 0.x, Torchsnap only loads a gadget
built for its own minor version, so a new minor already refuses every
gadget of the previous one. A new minor before 1.0 is therefore a clean
cut, and the check asks for no entries across it. An entry left over
against the release before the cut fails, so remove it.

The copy changes only with a release. The release commit runs
`just api-snapshot`, which copies the live contract here, and
`release-build` refuses to build when the copy and the live contract
differ.

## What counts as a break

When the check fails, it lists each break it found as a finding: the
rule the change breaks and the path of the item, such as
`R3 torchsnap:host/clipboard/clipboard-error`. The rules are these:

- `R1`: an interface is gone.
- `R2`: a function is gone or has another signature.
- `R3`: a named type is gone or has another shape. A type is compared
  with the interface that defines it.
- `R4`: an interface that gadgets export gained a function. The host
  looks up every function of such an interface when it loads a gadget,
  so a gadget built before the function stops loading. Grow an export
  with a new interface instead.
- `R5`: the world lost an import or an export.
- `R6`: the versions.
  - `R6a`: the two WIT packages carry different versions.
  - `R6b`: the live version is below the released one.
  - `R6c`: the contract changed, and the version stayed the same.
  - `R6 major`: the live version has another major, such as 1.0 after
    0.x.
- `M1` to `M4`: the manifest schema may only grow in ways an old
  manifest doesn't notice, and every manifest in the corpus still
  parses.

## Changing the gadget API

> [!IMPORTANT]
> Every change to the WIT files or the manifest schema needs a higher
> `major.minor` in both WIT packages, even an addition. The check
> enforces this as rule `R6`.

If your change only adds something, raise the minor version and you're
done.

If it breaks something and the copy is at 0.x, raise the minor version.
The check then treats it as a clean cut and asks for no entries. The
step to 1.0 is the one exception. Its finding `R6 major` needs an
entry, which declares the new major version on purpose.

A break can't pass within one minor version, such as for a patch
release. Every change of the WIT or the schema there is also the finding
`R6c`, which no entry accepts. Apart from `R6 major`, an entry is for
`M4` with an unchanged schema: a manifest of the copy that the host
stopped accepting. Add one entry per finding to `accepted-breaks.toml`:

```toml
[[break]]
released = "0.16.0"   # the release the break is made against
finding = "M4 manifests/gadgets/app-torchsnap-calculator.toml"   # one item, as the check names it
reason = "why the break is worth it"
```

An entry covers the finding it names and everything below that path.
It has to name at least the item its rule reports on, so a whole package
or interface can't be accepted at once. An entry that accepts nothing is
stale, and the check fails on it. Entries against older releases stay as
history.

From 1.0 on, a break means a new major version. The check refuses
entries against a 1.x release, so that step starts with changing the
check itself.

## Further reading

- `crates/torchsnap-gadget-host/tests/api_compatibility` holds the check
  and its rules in code.
- "Making a release" in [docs/releasing.md](../../docs/releasing.md#making-a-release)
  lists the snapshot among the steps of a release.
