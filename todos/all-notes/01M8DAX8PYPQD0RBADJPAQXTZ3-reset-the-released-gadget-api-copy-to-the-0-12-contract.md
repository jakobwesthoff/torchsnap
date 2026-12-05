---
title: "Reset the released gadget API copy to the 0.12 contract"
kind: chore
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Reset the released gadget API copy to the 0.12 contract

Step 4.2 of `docs/spec/gadget-ui-plan.md`: the copy in
`gadgets/released-api/` becomes the live 0.12 contract with an empty
`accepted-breaks.toml`, and the fallback of the release check in
`just/release.just` (the commit that added `accepted-breaks.toml`, read
when the previous tag has no copy) points at the commit of that reset.
Step 4.1, the removal of the API 0.11 node kinds, their builders, their
validator rules and the launcher code that drew them, landed in
`8640c595`.

## Now

- `gadgets/released-api/accepted-breaks.toml` holds 55 entries, three of
  them for 0.12.
- `gadgets/released-api/README.md`, "The release": the release commit runs
  `just api-snapshot` and commits the result with the version bump. Its
  "The list of accepted breaks" says entries against older versions stay
  as history, which an empty file does not keep; settle which holds with
  the reset.

## Done when

- The copy in `gadgets/released-api/` is the live 0.12 contract, its
  `accepted-breaks.toml` is as settled above, and the fallback in
  `just/release.just` names the commit of the reset.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Blocked by: the release commit of the next version, which runs `just api-snapshot`
