---
title: "Find the console records that belong together but cannot be found from one another"
kind: investigation
component: gadget-host
horizon: next
origin: discussion
tags: [logging, gpui-rewrite]
---
# Find the console records that belong together but cannot be found from one another

Every console record carries the operation it was written under (`Record::op`, an `OpId` from `Collector::next_op_id`, `crates/torchsnap-console/src/record.rs` and `log.rs`), and the developer console filters by it (the operation chip, for example "operation #5"). That links the records of one operation. It does not link work that spans several operations: a gadget's request was started in one guest call and its completion arrives as an event of a later `gadget.update`, and until 2026-12-01 nothing in the console tied the two (since then the starting call's record names the request as `requests=#12`, so a search for the number finds both ends; the direct pointer is the related todo).

Jakob, 2026-12-01 (asqr round 141): "ich dachte dafür sind diese nummern felder da um zusammenhängende einträge zu finden... schau mal ob das an anderen stellen nicht auch passieren sollte und schreib da mal nen todo für morgen zu".

## To find out

Go through what the console records and list every chain of records that belongs together across operations but has no shared number a reader can search or filter by. Candidates to check, not yet verified:

- a gadget's timers and schedules: the record that set a timer and the `tick` event that fires it;
- view sessions: opening a view, its `gadget.ui.update` records, and its close;
- the install queue: a request, its review, its staging and its result;
- updates: the check, the download, the install and the restart;
- a settings save that is retried;
- a trap or crash and the call that led to it (the crash note);
- a capability call (HTTP, clipboard, shell command) and the guest call that made it.

For each: is there already a shared number (an operation, a request, a session, a job id)? If not, what number exists that could be written on both ends, and is it as cheap as the request number was (a field on records that exist, no new state)?

## A general mechanism (Jakob, 2026-12-01, chat)

"maybe we should think about a generalized system in the logging system to track such threads of operations somehow easily and cleanly by having a generalized registry for something like that and therefore allowing to somehow build up tree like operation structures in the end a first version could be just grouping by identifier number or something". So the investigation also brings options for one mechanism in the console (a thread or correlation id to group by as a first version, a parent operation per operation for trees later, or a registry of named threads), with what producers and the console view would need and how the first version grows into trees without rework.

## Result expected

A short list for Jakob with the chains, what links them today, and the proposed field per chain, plus the options for the general mechanism with a recommendation, so he can decide what to build.

## Relations

- Relates to: [Let a completed request in the console name the operation that started it](01M8SQYJATW97ZBS3EYDN6A37J-let-a-completed-request-in-the-console-name-the-operation-that-started.md)
