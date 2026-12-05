---
title: "Write warnings and errors of the gadget runtime to the log file while the console is off"
kind: bug
component: gadget-host
impact: high
origin: implementation
tags: [gpui-rewrite, logging, error-handling]
---
# Write warnings and errors of the gadget runtime to the log file while the console is off

Found on 2026-11-17 by the rw-errorrest agent while it added host-side logging of capability errors, and checked by the lead in the code at gpui-rewrite 2299f1bb. A warning or an error that the gadget runtime in core records through its `Log` handle reaches neither `torchsnap.log` nor stderr while the developer console is off. ADR 0091 says the release log file takes the warn and error records "of every target", whether the console is on or off; for this part of the host that does not hold.

## Problem

- ADR 0084 (`docs/adr/0084-*.md`, lines 93 to 95): the gadget runtime in core (`wasm/`, the loader, the gadget host, the capabilities) writes through a `Log` handle from the collector, and "`log` macros are not used in these paths".
- ADR 0091 (`docs/adr/0091-*.md`, lines 21 to 24) sends the `warn` and `error` records of the `log` crate to the file, and its Consequences (lines 53 to 60) add a second mirror for guest records only: `Collector::record_guest` (`crates/torchsnap-core/src/console/collector.rs:376`) hands warn and above to `file_mirror` before it checks whether the console is on.
- Records from a `Log` handle go through `Collector::push` (`collector.rs:351`), which returns at once when the console is off (`if !self.is_enabled() { return; }`). No mirror sees them.

So a failing capability, a gadget that cannot load or a host-side error in the WASM runtime leaves no trace in a packaged app unless the user had the console on, which is the case ADR 0091 was written for ("a failure in the field ... leaves no trace").

## Suggested fix

Give host records of warn and above the same path guest records have: in `Collector::push` (or in `Log::write` before it), hand them to `file_mirror` before the enabled check, with a line in the style of the guest one (for example `<time> <LEVEL> host[:<gadget>]: <message>`), and to the debug stderr mirror. Info and below stay console-only. Amend ADR 0091 with a new ADR (it is accepted), since its Consequences name guest records as the only second entry.

## Tests

- With the console off and a file mirror set, a `Log` handle's `warn` and `error` reach the mirror, `info` does not (each case on its own).
- With the console on, the record reaches both the ring and the mirror once.
- A gadget-attributed handle (`for_gadget(id)`) puts the gadget id into the mirrored line.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
