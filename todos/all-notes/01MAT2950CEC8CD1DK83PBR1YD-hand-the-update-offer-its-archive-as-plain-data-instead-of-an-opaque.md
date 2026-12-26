---
title: "Hand the update offer its archive as plain data instead of an opaque token"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification]
---
# Hand the update offer its archive as plain data instead of an opaque token

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

`Offer` (`crates/torchsnap-updates/src/backend.rs`) hides the archive URL and signature behind `token: Arc<dyn Any + Send + Sync>`. `FeedBackend` (`engine.rs`) puts a private `FeedToken { target: Target }` in and downcasts it in `install`, with a `ForeignOffer` error for an offer of another backend. There is one backend (ADR 0025), so that case cannot happen.

## Proposal

`Offer` gets `archive: Target`, the existing `feed::Target { url, signature }`, not optional. `Offer::new` takes it, and the fakes (`state_tests.rs`, `torchsnap-app/src/test_support/update.rs`) pass dummy data. Delete `FeedToken`, `ForeignOffer`, `Offer::token`, the two tests of the token in `backend_tests.rs` and the two tests of a foreign offer in `engine/tests.rs`. Remove the sentence about a later Sparkle backend from the module comment, or keep it and accept that such a backend fills the field with what it has.

About 70 lines fewer. ADR 0025 asks that the state machine and the window never see engine types; a URL with a signature that they pass through unread keeps that. The `UpdateBackend` trait stays, since the fakes use it.

Against it: a second backend with no archive URL would want the field optional again.

## Done when

No `dyn Any` is left in `torchsnap-updates` and the engine and state tests pass.

Effort: small.
