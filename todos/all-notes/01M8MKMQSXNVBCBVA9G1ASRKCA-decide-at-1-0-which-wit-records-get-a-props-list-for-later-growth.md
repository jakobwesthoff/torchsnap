---
title: "Decide at 1.0 which WIT records get a props list for later growth"
kind: improvement
component: gadget-sdk
status: needs-discussion
horizon: someday
origin: review
tags: [gpui-rewrite, review-2026-11-29, api-design]
---
# Decide at 1.0 which WIT records get a props list for later growth

ADR 0096 (evolve the gadget interfaces additively) planned that every WIT record that may grow ends in `props: list<prop>`, a list of named, untyped values, so that a 1.x host can add data that a gadget built against an older 1.x minor ignores. Before 1.0 every minor is a hard cut, so the lists bought nothing, and the first real data went into them as untyped strings (the visible range of a collection, the dropped image keys). They were removed from API 0.12 on 2026-11-30, and that data now travels in typed fields (`collection-state.visible`, `host-state.images-missing`).

The idea stays for 1.0: when the packages freeze their shape, decide whether a props list (or another growth mechanism) goes onto the records that are meant to grow, and which records those are. Jakob wants to discuss it again then; he is not sure the idea is the right one.

## What the removed design looked like

- `interface tree` held `variant value { text, int, float, flag, texts, ints, floats, data }` and `record prop { name: string, value: value }`; 22 records ended in `props: list<prop>` (15 in `torchsnap-gadget.wit`, 7 in `deps/host/host.wit`), and `close-info` held nothing else.
- The extension record (`ui-types.extension`) keeps the same eight value kinds for its arguments as `extension-arg` and `extension-value`; that is the shape a props list would take again.
- ADR 0096 and ADR 0104 ("No property lists before 1.0") record the current rule: before 1.0 new data takes typed fields.

## Questions for the discussion

- Which records are expected to grow after 1.0 (requests, view state, effects, subscriptions)?
- Props lists, or optional typed fields added in a minor with a version rule (WIT has no optional record fields, so a minor that adds a field is a break for older gadgets)?
- How the released-API check (`gadgets/released-api`) treats the release that adds them.

## Decisions

- Jakob, asqr round 95, 2026-11-30: remove the props lists now and carry new data in typed fields; keep the idea as a todo for 1.0 and discuss it again then.

## Revisit when

The gadget packages are prepared for 1.0 (the readiness step for third-party gadgets).

## Relations

- Relates to: [Drop an unknown effect extension alone and send effects as one flat list](01M8MJE9TWBWNP3P38MYFD1TAX-drop-an-unknown-effect-extension-alone-and-send-effects-as-one-flat-list.md), the other growth mechanism of ADR 0096 (evolve the gadget interfaces additively)
