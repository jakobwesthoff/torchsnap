---
title: "Decide an install once per confirmation and let a staged archive remove itself"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification]
---
# Decide an install once per confirmation and let a staged archive remove itself

When the user confirms an install, the installer works out twice whether it is allowed, and the second time checks less. The file of a queued archive is removed by hand in each place that ends a request. One reviewer in the cleanup review of 2026-12-26 found this. It was read in the code and not tried.

## Today

`decide` in `crates/torchsnap-install/src/queue.rs` combines `decide_install`, `name_problem`, `platform_problem` and `command_rule_problem`. `InstallQueue::confirm` calls it under the lock on the pending changes and then, under the same lock, calls `install_staged` in `lib.rs`. That function calls `decide_install` and `name_problem` again, but not the checks of the platform and of the command rules. Nothing can change between the two, and `confirm` is the only production caller. The second decision protects nobody, and a reader has to find out why it is weaker.

`StagedArchive::discard` is called in `process` (the request is gone), twice in `confirm` (with `mem::replace` to get the value out) and in `dismiss`. The doc comment says dropping a `StagedArchive` leaves the file in place because a queued request may still need it. But the queued request owns the value.

## Proposal

`decide` returns what was accepted or why not, and `install_staged` takes what was accepted:

```rust
enum Accepted {
    Fresh,
    Replace { previous: Manifest, relation: VersionRelation },
}
struct Refusal { reason: String, detail: Option<String> }

fn decide(...) -> Result<Accepted, Refusal>
fn install_staged(paths, registered, pending, staged: &StagedArchive, accepted: Accepted) -> ...
```

`install_staged` then cannot be called with a refused install. `StagedArchive` gets a `Drop` that removes its file, and `discard` goes.

## Watch out for

- `InstallDecision` is also what `build_review` in `review.rs` turns into the review, and the app's `docs_review.rs` uses it. If the new type spreads beyond `queue.rs` and `lib.rs`, keep `InstallDecision` and only pass its accepted part on.
- With `Drop`, a normal quit removes the files of queued requests. The start sweeps the directory anyway (`StagingArea::sweep`), so nothing is lost.
- The helper `install_via` in the crate's tests calls `install_staged` directly and relies on its own decision. It has to go through `decide`, which some tests of a refusal then check in the right place.
- A failed `publish` must leave the request as it is handled today.

`queue_tests.rs` (`confirming_a_rejected_review_is_refused`, `dismissing_removes_the_request_and_its_staged_copy`) and `staging_tests.rs` hold the behaviour. The `Drop` part can be done alone.

Against it: the double check costs nothing at run time, and `install_staged` is safe to call from anywhere today.

Effort: small.

## Relations

- Relates to: [Return nothing from install and uninstall, since the app discards the IPC-era result structs](01M8MK6F1Q9ZZ00Z15VCK9BGHQ-return-nothing-from-install-and-uninstall-since-the-app-discards-the.md), which changes what `install_staged` returns. Doing both together saves a round through the tests.
