---
title: "Decide whether open-url uses cached metadata for explicit-scheme URLs"
kind: investigation
component: gadgets
horizon: someday
---
# Decide whether open-url uses cached metadata for explicit-scheme URLs

The open-url gadget (`gadgets/open-url/`) looks up website metadata with a blocking call for
every input. Splitting the lookup mode by URL kind (blocking for bare
domains, cached for explicit schemes) could cut per-keystroke latency, but
there is no data showing that the latency matters yet.

## Context

The open-url gadget currently uses
`website_metadata::lookup_blocking` for every metadata fetch. This is
the right starting point: simpler code and a single mental model.

There's a potential refinement worth investigating once the
gadget is in production and we have a feel for the actual UX:
**split the lookup mode by URL kind**, because the two cases
have meaningfully different correctness contracts.

## The asymmetry

The gadget treats the two
input forms differently in the result-construction path:

| User typed | Behaviour |
|---|---|
| `https://example.com` (explicit scheme) | Show result; on metadata `Unreachable`, render with fallback (domain as title, `globe-alt` icon) |
| `example.com` (bare domain) | Show result *only if* host says reachable; on `Unreachable`, **suppress entirely** so typo'd words ending in `.com` don't litter results |

The bare-domain suppression is load-bearing UX: the PSL check
catches `hello.notarealtld`, but `valid-tld-but-doesnt-exist.com`
only fails at the network layer, so the metadata lookup is
*part of result validity*, not just decoration.

For the explicit-scheme case the metadata lookup is purely
chrome (icon + nicer title). The result renders either way.
That's the friction point: blocking on metadata when the result
is going to render no matter what is paying network latency
for icing.

## Proposed split (Option B)

```rust
let mode = if had_explicit_scheme {
    // Result will render regardless, metadata is decoration.
    LookupMode::Cached
} else {
    // Result existence depends on reachability, must wait.
    LookupMode::Blocking
};
```

For the cached/explicit-scheme path, on `Pending` or `Empty`,
fall back to the hero-icon path (mirrors bangs).

## Why deferred

- **No data yet.** We don't know whether the per-keystroke
  latency on explicit-scheme URLs is actually noticeable in
  practice. Most users typing `https://...` pause naturally,
  and the cache hit rate after the first lookup is ~100%.
- **Adds branching.** Two modes, two fallback strategies, more
  test surface. Worth it only if the UX win is real.
- **Simplicity wins for v1.** The current gadget uses one lookup
  mode for every input. Option B changes behaviour (in a
  defensible direction, but still a change) and should be
  evaluated on its own merits later.

## Revisit when

- Reports of perceptible lag on per-keystroke open-url
  rendering
- A general push to reduce blocking host calls in the
  search loop (e.g. if other per-keystroke gadgets start
  hitting blocking host imports)
- Cache eviction policy changes that increase cold-cache
  rate (currently the in-memory cache has effectively
  infinite TTL within a session)

## References

- `gadgets/open-url/`: the gadget, with a single
  `lookup_blocking` call site in `src/lib.rs`
- `gadgets/gadget-sdk/src/website_metadata.rs`: wrapper exposing
  both `lookup_cached` and `lookup_blocking`

## Relations

- Relates to: [Add a `!` prefix mode with a bang browser to the bangs gadget](01KN82BMJ3Y706TME2PRSA7D2B-add-a-prefix-mode-with-a-bang-browser-to-the-bangs-gadget.md), which uses `lookup_cached` because its metadata is purely decoration (the bang result exists unconditionally); useful contrast
