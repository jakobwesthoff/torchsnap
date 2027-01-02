---
title: "Make both gadget packages 1.0.0 with the additive-only promise"
kind: feature
status: blocked
component: gadget-sdk
origin: discussion
tags: [gpui-rewrite, api-design, security, migration, testing]
---
# Make both gadget packages 1.0.0 with the additive-only promise

Both packages `torchsnap:host` and `torchsnap:gadget` carry the version of the current API, which `gadgets/gadget-sdk/wit/` names (the released copy is in `gadgets/released-api/wit/`), and each 0.x minor refuses the gadgets of the previous minor. This item declares 1.0.0, the first compatibility promise: within a major only additions are made, so a gadget built for 1.0 runs on every 1.x host without a translation layer.

The compatibility check, the released copy in `gadgets/released-api/`, the release guard, the version rule with the "needs a newer Torchsnap" refusal, the `other(string)` case of every error variant, the hostile-gadget fixture and the levels table are in place (ADR 65, ADR 64, ADR 32). What remains is the declaration.

## Scope

- Declare 1.0.0 through one `R6 major` entry in `gadgets/released-api/accepted-breaks.toml` against the last 0.x release. From 1.0 an entry against a release fails, so a later major first changes the guard.
- Build a gadget for 1.0.0 and keep it as a frozen fixture, with a test that loads it on a host of a later minor.
- Bring back the rule that from 1.0 a gadget of an older minor of the same major runs: `api::judge` in `gadget-manifest` compares the declared `api` with the host's by plain equality while the API is 0.x (ADR 63).
- Give the SDK crates semver, which they do not have while the WIT is at 0.x.
- Put the levels table and the credentials rule (a secret is a `secret` setting, drawn and stored by the host) into the author documentation in torchsnap-docs `next`.
- Do one docs pass over the gadget API as it then stands: check the author documentation (torchsnap-docs, `src/content/docs/development/`) and `docs/gadget-host.md`, which describes the host for contributors, for what users and gadget authors see.

## Publishing the SDK on crates.io

Until 1.0 a gadget outside the repository takes the SDK by git at the Torchsnap release tag, `torchsnap-gadget-sdk = { git = "https://github.com/jakobwesthoff/torchsnap", tag = "v<version>" }`, and installs the tool with `cargo install --git ... --tag v<version> cargo-torchsnap`; `gadgets/com-example-template/` and the author docs (torchsnap-docs: `src/content/docs/development/your-first-gadget.mdx`) say so, with a note that the SDK comes to crates.io with 1.0. Publishing it there needs:

- a `description` on `torchsnap-gadget-sdk`, the only crate of the set without one, and `repository`, `readme` and `keywords` on all of them;
- `publish = false` removed from `torchsnap-link`, `torchsnap-ui-kit`, `torchsnap-gadget-ui`, `torchsnap-gadget-ui-host`, `torchsnap-gadget-sql`, `torchsnap-gadget-manifest`, `torchsnap-gadget-sdk` and `cargo-torchsnap`;
- the tests that read files outside their crate kept out of the published crates, for example with `exclude`: `gadgets/gadget-sdk/tests/version_lockstep.rs`, `gadgets/gadget-manifest/src/api_tests.rs`, `gadgets/gadget-ui-host/src/primitive_check_tests.rs`;
- docs.rs target metadata;
- `cargo package` with verification for each crate, not tried yet;
- a publish recipe that publishes the crates in dependency order;
- the template's and the docs' git lines replaced by version requirements.

All eight names were free on crates.io on 2026-12-08 (`cargo info`). A published version cannot be removed, only yanked.

## Open questions

- `clip-format` in `host.wit` is a closed enum of five formats: text, HTML, RTF, files and image. From 1.0 a new case breaks every built gadget. Does it get an open case such as `other(string)`? With one, a clipboard history could also keep a format it does not know and paste it back.
- These limits are first values. Tune them against the bundled gadgets before the promise: the limits of a tree (ADR 181), the 48 MiB hostcall fuel and the 16 MiB read cap (ADR 112, ADR 113), the 500 ms after which a search leaves out a busy gadget (ADR 107), the 4 view levels (ADR 8), 8 sessions per gadget (`MAX_SESSIONS`), 16 timers and 16 sleeps (`MAX_TIMERS`, `MAX_SLEEPS`), 4 running and 32 waiting network requests (`MAX_RUNNING_NETWORK_REQUESTS`, `MAX_WAITING_NETWORK_REQUESTS`) and the inline score range 0 to 1 000 (`MAX_INLINE_SCORE`). A limit that is loosened later breaks no gadget. One that is tightened does.
- The licences of `unicode-segmentation`, a confusables crate and `comrak` were not verified for the promise.

## Done when

- Both packages are 1.0.0 through one `R6 major` entry, and `just test` passes against the new released copy.
- A test loads the frozen 1.0 gadget on a host of a later minor, and a gadget that imports a newer `torchsnap:host` minor than the host's is refused with "needs a newer Torchsnap".
- The author documentation carries the levels table and the credentials rule.
- `just fullcycle` green; `CHANGELOG.md` entry under `[Unreleased]`.

## Relations

- Depends on: [Give gadget views actions of their own in the footer](01M85WCRF6QN5KDEGX6H0GDN4V-give-gadget-views-actions-of-their-own-in-the-footer.md)
- Depends on: [Gate insecure_tls behind a manifest grant for HTTP gadget requests](01M4HJW32ME6CWYC1QPX7YJ5NR-gate-insecure-tls-behind-a-manifest-grant-for-http-gadget-requests.md)
