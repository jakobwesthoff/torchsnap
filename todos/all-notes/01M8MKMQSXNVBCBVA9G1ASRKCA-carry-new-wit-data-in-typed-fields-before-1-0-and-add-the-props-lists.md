---
title: "Carry new WIT data in typed fields before 1.0 and add the props lists of growing records only at 1.0"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Carry new WIT data in typed fields before 1.0 and add the props lists of growing records only at 1.0

Found in the simplification review of 2026-11-29. ADR 0096 (evolve the gadget interfaces additively) has every WIT record that may grow end in `props: list<prop>`, a name-value list where a later minor can add data without breaking older gadgets. There are 31 such lists (16 in `torchsnap-gadget.wit`, 15 in `deps/host/host.wit`), and 119 places in Rust fill them with `Vec::new()`. Before 1.0 every minor is a hard cut (the same ADR 0096), so the lists buy nothing yet, and the first real data already went into them as untyped strings: the host sends a collection's visible range as props `visible-start` and `visible-count` and the dropped image keys as `images-missing`, which the SDK parses back by name.

## Finding

- WIT: `gadgets/gadget-sdk/wit/torchsnap-gadget.wit` (`record prop` at 24, `props` at 92, 121, 145, 161, 167, 183, 192, 237, 283, 297, 305, 334, 361, 369, 392 and one more) and `gadgets/gadget-sdk/wit/deps/host/host.wit` (`record prop` at 31, 15 `props` fields).
- The props in use, all pre-1.0: host side `crates/torchsnap-gadget-runtime/src/runtime/instance.rs` (around 1290-1318) builds `Prop { name: "visible-start", value: Value::Int(..) }`, `"visible-count"` and `"images-missing"` (`Value::Texts`); SDK side `gadgets/gadget-sdk/src/views.rs` reads them with `int_prop` and `texts_prop` (568-640). `docs/Gadget-Architecture/02-data-types.md:443-444` documents them as props.
- 119 occurrences of `props: Vec::new()` across `crates/` and `gadgets/` (`rg -c 'props: Vec::new\(\)'`), for example `gadgets/gadget-sdk/src/command.rs` (`From<CommandOptions> for wit::CommandOptions`).
- ADR 0096 (evolve the gadget interfaces additively), "Records that may grow end in `props: list<prop>`" (around lines 107-109).

## Why it is worth less than it costs

The case the lists serve, a 1.x host adding data that a gadget of an older 1.x minor must ignore, cannot happen before 1.0: a gadget of another minor does not start. Until then the lists cost a field in every record and every conversion, and they invite exactly what happened with the visible range: data that has a fixed type travels as a named, untyped value that both sides must spell the same and that the compiler does not check.

## Proposal

Two steps, the first independent of the second:

1. Move `visible-start`/`visible-count` into `collection-state` as a typed field (`visible: option<range>` or two `u32`) and `images-missing` into `host-state` as `list<string>`, in the next API minor. Delete `int_prop`, `texts_prop` and the prop building in `instance.rs`.
2. Remove the `props` fields from all records until the readiness step for third-party gadgets (when the packages go to 1.0), and add them then, in the release that freezes the shape. Amend ADR 0096 (evolve the gadget interfaces additively) to say when the lists appear.

Alternative: keep the lists (step 2 not taken) but write a rule in ADR 0096 (evolve the gadget interfaces additively) that pre-1.0 data goes into typed fields, and do step 1.

What breaks: every gadget rebuilds against the next minor, as every minor does before 1.0. The released-API check (`gadgets/released-api`) compares against the last released copy; the release that adds the lists back at 1.0 is a planned break.

## Effort and risk

Step 1 small, step 2 medium (mechanical across the WIT, bindings, SDK and host conversions; the compiler finds every site). Check `just api-snapshot` and the API check, the SDK's view tests that drive the excerpt and the image resend, and the architecture docs.

## To assess

- Does Jakob want the props lists in place from the first pre-release so that the 1.0 shape is exercised early, or is "add them at 1.0" acceptable?
- Is the `extension` case of the event, effect and subscription variants (same ADR) in the same position? The related todo about effect extensions touches it.

## Lead's pre-assessment (2026-11-30)

- Verdict: decide for step 2; step 1 is do (small) either way.
- Holds partly: the count is wrong. The check finds 22 `props: list<prop>` fields (15 in `torchsnap-gadget.wit`, 7 in `host.wit`), plus one `args: list<prop>`, not 31. The 119 `props: Vec::new()` sites are right.
- Question for Jakob: keep the props lists in the WIT from the first pre-release so the 1.0 shape is exercised early, or remove them now and add them at 1.0? I lean to removing: before 1.0 a minor is a hard cut, and the one real use so far went into untyped strings.
- Step 1 goes in the WIT batch before the 0.12 snapshot with 01M8MJE9TW and 01M8MM1567.

## Relations

- Relates to: [Drop an unknown effect extension alone and send effects as one flat list](01M8MJE9TWBWNP3P38MYFD1TAX-drop-an-unknown-effect-extension-alone-and-send-effects-as-one-flat-list.md), the other growth mechanism of ADR 0096 (evolve the gadget interfaces additively)

Found by Opus in the review of 2026-11-29 (simplification).
