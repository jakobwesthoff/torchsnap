---
title: "Let the user change a gadget's prefixes in Settings"
kind: feature
component: gadget-host
status: needs-discussion
horizon: next
origin: discussion
tags: [ux, api-design, config]
---
# Let the user change a gadget's prefixes in Settings

Raised on 2026-12-15 in the review of a draft of the host internals doc. A
gadget's prefixes are fixed in its code today, and when two gadgets claim the
same prefix the host decides who gets it. A gadget should only propose its
prefixes, and the user should always be able to change a gadget's prefix in
Settings, so a clash between two gadgets is something the user resolves.

## Today

- Search prefixes come from code: `Gadget::PREFIXES`, a list, reported by
  `query.describe` (`gadgets/gadget-sdk/src/gadget.rs`; ADR 0047). A manifest
  with `[gadget] prefixes` is refused (ADR 0047). A gadget can already
  declare several search prefixes.
- A view has at most one prefix, `View::PREFIX`
  (`gadgets/gadget-ui/src/view.rs`).
- Shape rules for a prefix: non-empty, at most 8 characters and 16 bytes,
  starts or ends with a symbol, no duplicate within a gadget
  (`check_shape` in `crates/torchsnap-gadget-runtime/src/manifest/prefix_rules.rs`).
- The bundled gadgets' prefixes are a table in `gadgets/bundled.toml`,
  reserved whether or not those gadgets run. A gadget that does not ship may
  not claim a prefix that starts with a bundled one (`check_against_bundled`);
  it is refused after its start and torn down (ADR 0047).
- Two running gadgets with the same prefix: `prefix_owners`
  (`crates/torchsnap-gadget-host/src/lib.rs`) gives it to a bundled gadget,
  then to the one that started first (ADR 0044, "Prefixes"). The loser keeps
  its other prefixes.
- `claimed_prefixes` reads only the gadget's search prefixes and its views;
  no setting changes them.
- Settings list each prefix of a running gadget, read-only, with the owner
  when the gadget lost it (`prefix_sections` in
  `crates/torchsnap-app/src/windows/settings/pages/gadget.rs`, `PrefixClaim`
  in `crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`).
- A gadget learns which prefix matched (`QueryRequest::matched_prefix`).
  Of the in-tree gadgets only the template reads it, and it only tests whether
  one matched.

## Goal

A gadget proposes default prefixes, possibly several, which the host
registers. In Settings the user can change any prefix of any gadget, so a
clash never has to stay.

## Open questions

- What the user may do: replace a prefix, add one, remove one, remove all.
- Where the user's prefixes are stored: a host-owned settings key outside
  `gadgets.<id>.*`, which belongs to the gadget, and how it survives a
  gadget update that changes its defaults.
- Which shape rules a user's prefix follows: those of `check_shape`, or
  others.
- What happens to the reservation in `gadgets/bundled.toml` once the user's
  choice overrides it: whether it still holds for gadgets' own proposals.
- Whether the tie rule still matters once the user can resolve a clash
  (see the relation below).

## Decisions

- 2026-12-15, Jakob: gadgets propose default prefixes, possibly several,
  which get registered; the user can always change a gadget's prefix in
  Settings, so the user resolves collisions.
- 2026-12-17, Jakob: a user's prefix that clashes with another gadget's is
  refused in Settings, naming the gadget that owns it.
- 2026-12-17, Jakob: the user's choice goes before the reservation of the
  bundled prefixes, and the user can change the bundled gadgets' prefixes
  too.
- 2026-12-17, Jakob: whether a view proposes several prefixes is decided
  later; `View::PREFIX` stays one for now.
- 2026-12-17, Jakob: `matched_prefix` carries both prefixes, in a type of
  its own that comes with the user-set prefixes:

  ```rust
  pub struct MatchedPrefix {
      /// The prefix as the user typed it, as set in Settings.
      pub typed: String,
      /// The gadget's own proposal it stands for, one of
      /// `Gadget::PREFIXES`; equal to `typed` while the user kept it.
      pub proposed: String,
  }
  ```

  `QueryRequest::matched_prefix` becomes `Option<MatchedPrefix>`. The WIT
  record carries two fields instead of one, a change of the gadget API.

## Relations

- Relates to: [Give a shared prefix to the gadget loaded first instead of the one that started first](01M8MJK84WK6PFW85Q61PVNKKH-give-a-shared-prefix-to-the-gadget-loaded-first-instead-of-the-one-that.md), the tie rule a user's choice would make less important
- Relates to: [Stop the hello-world prefix from shadowing bang queries](01KWH1GBEW1FXHC5PA8V3SDA6C-stop-the-hello-world-prefix-from-shadowing-bang-queries.md), a clash the user could resolve themselves
