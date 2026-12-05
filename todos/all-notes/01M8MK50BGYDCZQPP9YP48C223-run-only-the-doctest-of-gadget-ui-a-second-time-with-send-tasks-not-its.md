---
title: "Run only the doctest of gadget-ui a second time with send-tasks, not its whole suite"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, performance]
---
# Run only the doctest of gadget-ui a second time with send-tasks, not its whole suite

`just test-gadgets` runs the tests of `torchsnap-gadget-ui` twice: once in the gadget workspace's run and once more with the `send-tasks` feature. The feature changes one type alias and one marker trait in `cmd.rs`, and the only test whose outcome depends on it is a doctest. A second run of the doctests alone keeps that check and skips recompiling and rerunning the 123 unit tests.

## Finding

- `just/quality.just`, `test-gadgets`, second line: `cd gadgets && cargo test -p torchsnap-gadget-ui --features send-tasks --target <host>`.
- `gadgets/gadget-ui/src/cmd.rs` (from line 260): under `send-tasks`, `Work<T>` gains `+ Send` and `MaybeSend` requires `Send`. Nothing else in the crate reads the feature (`rg send-tasks gadgets/gadget-ui`).
- `TaskBounds` in the same file carries a `cfg_attr` doctest: `compile_fail` with the feature (a future holding an `Rc` across an await is refused), a passing doctest without it. That doctest is what the second run exists for.
- The root workspace builds the library with `send-tasks` anyway (`torchsnap-gadget-runtime`, `-caps`, `-builtin-gadgets`, `-host-api`, `-gadget-host` and `-core` turn it on), and clippy lints it there. The unit tests contain no `Send` assertion (`rg Send gadgets/gadget-ui/src/*_tests.rs` finds none).
- Cost in the gate log `20261129T214206-image-key-full.log` (Linux logbook): the second invocation compiled `torchsnap-gadget-ui` again for 4.85 s (line 10250-10251), then ran 123 tests in 0.15 s and the doctest in 0.03 s.

## Why it is worth less than it costs

The 123 unit tests behave the same with and without the feature, since the feature only adds a bound the compiler checks. Running them twice catches nothing the first run misses. The cost is small: about 5 s of compile whenever `gadget-ui` changed.

## Proposal

Replace the second line with `cargo test -p torchsnap-gadget-ui --features send-tasks --doc --target <host>`, and adjust the recipe's comment ("and the model crate's once more as the host builds it") to say it checks the `Send` bound's doctest.

What would be lost: a unit test that compiles only without `Send` would no longer be caught under the feature. The root workspace never compiles gadget-ui's tests, so such a test would go unseen; it would also never run anywhere it matters, since the host does not run gadget-ui's tests.

## Effort and risk

Small: one recipe line and its comment. `tools/tests/` may hold a test that mirrors the recipe text (see todo `01M8MJVCWRFEPEMEW0D6A00WVQ`); check with `rg send-tasks tools/tests`.

## To assess

- Is 5 s per gadget-ui change worth touching the recipe for, or does it go with the next edit of `test-gadgets`?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: one recipe line. Ride along with the next edit of `test-gadgets`.
