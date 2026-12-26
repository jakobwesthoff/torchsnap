---
title: "Call Amphetamine directly in the awake gadget instead of through a backend trait with one implementation"
kind: refactor
component: gadgets
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Call Amphetamine directly in the awake gadget instead of through a backend trait with one implementation

The awake gadget reaches its only keep-awake mechanism, Amphetamine, through a trait object: `KeepAwakeBackend` with boxed futures, a selection function and backend-neutral request and status types. There is one implementation and no fake of the trait in the tests. The abstraction was written for backends that do not exist yet.

## Finding

- `gadgets/app-torchsnap-awake/src/backend/mod.rs` (151 lines): `KeepAwakeBackend` (line 96) with `status`, `start`, `stop`, `entry_icon`; `BackendFuture`, "boxed so the trait stays usable as `dyn`" (line 40); `select_backend() -> Option<Rc<dyn KeepAwakeBackend>>` (line 132); `SessionRequest`, which "mirrors the launcher-parsed `query::StartRequest` but lives at the backend boundary so the query grammar and the backends stay independent". The module doc names the intended others: "a future native `caffeinate`, an `IOKit` assertion, a Windows power request".
- `gadgets/app-torchsnap-awake/src/backend/amphetamine.rs:181`: the one implementation, a unit struct.
- The trait census of 2026-11-29 finds no test implementation; the tests drive the gadget through the SDK's fake host commands (they import the Amphetamine scripts from the backend module).
- The neutral types are not neutral: `SessionKind::External` is documented as "a session Amphetamine started and manages on its own".

## Why it is worth less than it costs

A second backend would be a real feature with its own decisions (the repository has `docs/research/native-keep-awake.md` and an open todo about safeguards). When it comes, the right boundary will be clearer than it is now, and the trait can be cut then in an hour. Until then the gadget pays with `Rc<dyn>`, a boxed future per call, a mirrored request type and a layer a reader has to pass through to find three AppleScript calls.

## Proposal

Fold `amphetamine.rs` into plain functions (`status`, `start`, `stop`, `icon`) that the gadget calls. `select_backend` becomes `amphetamine::installed() -> bool`. Drop `SessionRequest` in favour of the query's `StartRequest`, or keep one of the two.

What would be lost: nothing a user sees. A second backend later needs the boundary drawn again.

## On the way

Found in the cleanup review of 2026-12-26, both in `gadgets/app-torchsnap-awake/src/lib.rs`, and independent of the decision about the trait:

- `build_spec` has an `unreachable!` for `Query::NoMatch`, which `query` filters out before. If `query::parse` returned `Option<Query>`, the variant and the panic would go.
- `active_descriptor` and `replaces_descriptor` differ only in their first word. One function with that word as an argument is enough.

## Effort and risk

Small. `gadgets/app-torchsnap-awake/src/` only; its tests keep driving the gadget through the fake host.

## To assess

- A second backend is wanted: `01M9FYQ1RDCQDH2Q8JNNBHEEZ4` (Add a keep-awake backend for the Awake gadget on Linux) plans one for Linux behind this boundary. It is not designed yet. If it comes, the trait earns its place and this todo is dropped, so decide the Linux backend first.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. Drop it if a second keep-awake backend is designed. When this was written none was planned; the Linux backend was filed on 2026-12-10.
