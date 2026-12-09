---
title: "Link an operation to the operation that caused it, to show causal chains as a tree in the console"
kind: feature
component: backend
horizon: someday
origin: discussion
tags: [logging]
---
# Link an operation to the operation that caused it, to show causal chains as a tree in the console

The console groups the records of one call by its operation (`Record::op`) and, once the thread key is built, the records of one long-lived thing by its thread (`request:12`, `session:3`). What neither shows is which call caused which: that a timer tick started an update call, which made a request, whose completion ran another call. A parent link per operation (`parent=#41`) would let the console show those causal chains as a tree. Jakob chose on 2026-12-02 to build the thread key first and to keep this for later.

## What it would take

Facts from `crates/torchsnap-base/src/console/` and the investigation of 2026-12-02 (logbook `design/linked-records/findings.md`, summarised here):

- **The field** costs the same as the thread key: one optional `parent: Option<OpId>` on the operation's record, next to `op`.
- **The value** is the extra work. A thread key is the name of the thing, known wherever the thing is touched. A parent is the op id of whoever caused the call, so it must be stored with the thing when the cause happens and fetched when the late call starts. `Instance::update` and the `ui_*` calls create and drop their `Operation` inside, so callers do not have the op id today; each causal chain needs that state.
- **Only operations have parents.** Many records of the chains are free-standing (lane, task, effect-drop, update and install warnings); they take part only through the operation they are written under.
- **The view**: a tree needs the descendants over several levels (a transitive filter), indentation, and a rule for a parent that has already left the ring buffer, where the tree breaks. A thread does not break that way.
- What a parent adds over the thread key is only the branching: who caused whom. The order inside a thread is already given by time.

Rough size: the thread key's field, filter and chip, plus stored parents per chain and the tree view; two to three times the thread key.

## Decisions

- 2026-12-02, Jakob, asqr rounds 143 and 145: thread key now, the parent link later as this todo. The thread key stays unchanged when the parent link is added.

## Revisit when

The thread key is in use and a causal chain turns out to be hard to follow by time order within a thread.
