---
title: "Settings changes are delivered to disabled gadgets"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [logging]
---
# Settings changes are delivered to disabled gadgets

`GadgetHost::handle_setting_changed` in `crates/torchsnap-gadget-host/src/lib.rs` dispatches `gadgets.<id>.<key>` changes without checking whether the gadget is active: `deliver_setting_change` hands the change to the slot's dispatcher, whose `SlotChange::Setting` arm in `GadgetSlot::submit` calls `setting_changed` whether or not the slot is `running`. A disabled WASM gadget then logs `bug: setting_changed(<key>) dispatched on disabled gadget` at error level (`WasmGadgetBridge::log_dispatched_while_disabled` in `crates/torchsnap-gadget-runtime/src/bridge.rs`; a crashed gadget gets a debug line instead) for every change. Found on 2026-10-21 in the review of the settings dispatcher fix, read in the code. Still so on R3's branch `rw-r3async` (2026-11-20), where `setting_changed` queues an `Event::Setting` on the gadget's lane and takes the log branch when there is no lane.

## Impact

Log noise that reads like a host bug; no wrong behaviour, since the bridge refuses the call.

## Suggested fix

Skip setting delivery for an inactive slot and test it; decide whether a gadget should get the changed values when it is enabled again (a WASM gadget reads its settings in `Gadget::start` today, as the template gadget does). A test in `crates/torchsnap-gadget-host/src/lib.rs`: with the slot not running, a `gadgets.<id>.<key>` change reaches no `setting_changed` and writes no record.
