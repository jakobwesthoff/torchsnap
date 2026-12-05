# Splitting the core into crates (2026-11-25)

The core was split into a family of crates with a fixed layering
(ADR 33). Production lines per crate, approximately:

| Crate | Lines |
|---|---|
| base | 583 |
| console | 2,128 |
| storage | 1,857 |
| settings | 842 |
| host-api | 2,970 |
| images | 965 |
| network | 1,775 |
| gadget-source | 921 |
| caps | 2,394 |
| gadget-runtime | 10,833 |
| builtin-gadgets | 2,900 |
| gadget-host | 3,890 |
| updates | 2,472 |
| control | 967 |
| install | 2,451 |

Shared test helpers moved to `torchsnap-test-support`; ten crates of the
family have a `test-support` feature. The platform traits that the core
used (application lookup, scripts, a clipboard type check) moved behind
traits the app implements, so no crate of the family links `objc2`.

Found on the way: four `--exact` test paths of tests that spawn
themselves silently matched nothing after the move, which is worth
checking at any future move.
