---
title: "Make both gadget packages 1.0.0 with the additive-only promise"
kind: feature
status: blocked
component: gadget-sdk
origin: discussion
tags: [gpui-rewrite, api-design, security, migration, testing]
---
# Make both gadget packages 1.0.0 with the additive-only promise

Both packages `torchsnap:host` and `torchsnap:gadget` are at 0.12.0, and each 0.x minor refuses the gadgets of the previous minor. This item declares 1.0.0, the first compatibility promise: within a major only additions are made, so a gadget built for 1.0 runs on every 1.x host without a translation layer.

The compatibility check, the released copy in `gadgets/released-api/`, the release guard, the version rule with the "needs a newer Torchsnap" refusal, the `other(string)` case of every error variant, the hostile-gadget fixture and the levels table are in place (ADR 26, ADR 16). What remains is the declaration.

## Scope

- Declare 1.0.0 through one `R6 major` entry in `gadgets/released-api/accepted-breaks.toml` against the last 0.x release. From 1.0 an entry against a release fails, so a later major first changes the guard.
- Build a gadget for 1.0.0 and keep it as a frozen fixture, with a test that loads it on a host of a later minor.
- Bring back the rule that from 1.0 a gadget of an older minor of the same major runs: `api::judge` in `gadget-manifest` compares the declared `api` with the host's by plain equality while the API is 0.x (ADR 0056).
- Give the SDK crates semver, which they do not have while the WIT is at 0.x.
- Put the levels table and the credentials rule (a secret is a `secret` setting, drawn and stored by the host) into the author documentation in torchsnap-docs `next`.

## Open questions

- Values the architecture marks as first values and to be tuned against the bundled gadgets before the promise: the caps of the tree validator, the 48 MiB hostcall fuel, the 16 MiB `filesystem` read cap, the 2 s search skip, the 4 view levels, the inline score range.
- The licences of `unicode-segmentation`, a confusables crate and `comrak` were not verified for the promise.

## Done when

- Both packages are 1.0.0 through one `R6 major` entry, and `just test` passes against the new released copy.
- A test loads the frozen 1.0 gadget on a host of a later minor, and a gadget that imports a newer `torchsnap:host` minor than the host's is refused with "needs a newer Torchsnap".
- The author documentation carries the levels table and the credentials rule.
- `just fullcycle` green; `CHANGELOG.md` entry under `[Unreleased]`.

## Relations

- Part of: [Finish the declarative gadget API and gadget UI rebuild](01M7V7NPYBDJYBJDA0HGQHS6R5-finish-the-declarative-gadget-api-and-gadget-ui-rebuild.md)
- Depends on: [Ask for a user action before a gadget opens a link or writes the clipboard](01M85WC9TS49CWANJ3KVGMXJYB-ask-for-a-user-action-before-a-gadget-opens-a-link-or-writes-the.md)
- Depends on: [Give gadget views actions of their own in the footer](01M85WCRF6QN5KDEGX6H0GDN4V-give-gadget-views-actions-of-their-own-in-the-footer.md)
- Depends on: [Gate insecure_tls behind a manifest grant for HTTP gadget requests](01M4HJW32ME6CWYC1QPX7YJ5NR-gate-insecure-tls-behind-a-manifest-grant-for-http-gadget-requests.md)
