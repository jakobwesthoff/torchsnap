---
title: "Drop a result action's show-message through the counted gadget effect record"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, rewrite-review, logging]
---
# Drop a result action's show-message through the counted gadget effect record

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F1, step U1). A `show-message` effect from a result action is the one effect that escapes the counted, gadget-named drop record of the host: the launcher drops it with a plain log line per effect.

## Problem

`crates/torchsnap-core/src/gadget_host.rs`, `apply_effects` (around lines 210-213), keeps `Effect::ShowMessage` at `EntryPoint::Result` for the launcher, so it reaches the app's `convert_effects` (`crates/torchsnap-app/src/adapters/launcher.rs` around 233-251), whose fallback arm writes one `log::warn!` per effect ("Dropped the show-message effect: the launcher cannot show it"): no count, no gadget id, no entry point, no `gadget.effect` console record. Commit `4b373a97` collapsed repeated drops so a gadget answering with thousands of effects does not fill the console, and design 6.5 says every drop writes a warn record naming the effect and the entry point; neither holds here. Read in the code, 2026-11-20.

SDK gadgets are not affected: the SDK maps `show_message` from a result action to `Err` until the launcher has a message line (`gadgets/gadget-sdk` `adapter.rs` around 53-73, decided for R1). A component built on the raw WIT can answer `execute` with a list of `show-message` effects bounded only by the 48 MiB hostcall fuel, about a million elements.

## Impact

One Enter can write up to a million log-file lines that name no gadget, and the gadget author's console shows nothing.

## Suggested fix

Until the launcher has a line for messages, `apply_effects` drops a result action's `show-message` through the counted `gadget.effect` record (its text says the launcher has no line for it yet), so only `Dismiss` and `OpenView` reach `convert_effects`, whose fallback counts once.

R3 (merged after the reviewed range) and the footer warn level decided on 2026-11-20 may have changed this path or given messages a line: check the current code first.

## Test

A gadget_host test: many `show-message` effects of a result action write one `gadget.effect` record with a count and the gadget id (red today: no console record and one log line per effect). Adjust the launcher test that pins one warn per effect (`launcher.rs` around 405-424).
