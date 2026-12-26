---
title: "Keep an update failure as a typed value instead of an erased error"
kind: refactor
component: backend
impact: low
origin: review
tags: [cleanup, error-handling]
---
# Keep an update failure as a typed value instead of an erased error

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

`Phase::Failed` (`crates/torchsnap-updates/src/state.rs`) holds `error: SharedError` beside `step: FailedStep`. `failure_sentence` and `failure_detail` (`lib.rs`) get the type back by downcasting to `CheckError`, then `InstallError`, with a fallback to the raw chain. The fallback exists for the two errors the machine builds itself (`abandon_check`, `abandon_install`). The step is set by hand beside the error at every site.

## Proposal

    pub enum Failure {
        Check(Arc<CheckError>),
        Install(Arc<InstallError>),
        Interrupted(Run), // Check or Install
    }
    impl Failure { fn step(&self), fn sentence(&self), fn detail(&self) }
    Phase::Failed(Failure)

`step()` is `Check`, `InstallError::step()` or, for an interrupted install, `Download` as today. `Interrupted` words the two sentences the machine has now, so users see no change. `Failure` needs the equality `SharedError` gives `Phase` today.

Readers to adapt: `windows/update/body.rs`, `words.rs`, `mod.rs`, `update/commands.rs` (`update.status`), `models/update.rs`. About 40 places name `Phase::Failed`, many of them tests that build a failure from a string and would build a real `CheckError` or `InstallError`. `state_tests.rs`, `commands_tests.rs` and the update window tests hold the behaviour.

Against it: lines stay about even, and tests can make any failure from a string today.

## Done when

`torchsnap-updates` has no `downcast_ref` on a failure and no step stored beside an error that already knows it.

Effort: medium.
