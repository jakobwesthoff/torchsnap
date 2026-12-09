---
title: "Keep what is wrong with a gadget in one status record instead of four stores"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Keep what is wrong with a gadget in one status record instead of four stores

The host keeps four separate stores of "what is wrong with gadget X": enable failures, crash notes, the gadget's own problem note and the host's notes by kind. Three of them are the same struct written three times, all four announce the same event, and the app reads them through four port methods into four maps. One record per gadget would carry the same facts.

## Finding

`crates/torchsnap-gadget-services/src/host_api/gadget_status.rs` (415 lines on 2026-12-05):

- `EnableFailures` (lines 31-74), `CrashNotes` (lines 86-128) and the `notes` half of `ProblemNotes` (lines 168-172, 272-292) are each a `Mutex<BTreeMap<GadgetId, String>>` with an `on_change: OnceLock<Box<dyn Fn()>>`, and each repeats `set_on_change`, `record`, `clear`, `snapshot`, `lock` and `announce` with the same bodies.
- `ProblemNotes` holds a second map `host: Mutex<BTreeMap<GadgetId, BTreeMap<HostNoteKind, String>>>` for the host's notes (`Pictures`, `SqlWorker`, `SlowCall`), with its own set, clear, snapshot and a `clears_on_start` rule per kind.
- `StatusAnnouncer` (lines 133-152) is a fourth `on_change` holder with no data.
- `crates/torchsnap-gadget-host/src/lib.rs:1597-1609` wires all four `on_change` hooks to the same call, `services.emit(HostEvent::GadgetStatusChanged)`.
- `GADGET_ENABLE_FAILURES_CHANGED` (line 27, "Emitted to every window") is a leftover of the Tauri event bus; nothing reads it.

On the app side, `GadgetsPort` has `enable_failures()`, `crashes()`, `problems()` and `host_notes()` (`crates/torchsnap-app/src/ports/gadgets.rs:72-90`), the adapter forwards each (`adapters/gadgets.rs:177-193`), `GadgetsModel` keeps four maps and reads all four again on every change (`models/gadgets.rs:136-139`), and the fake port implements the four with setters (`test_support/gadgets.rs`). `failed_gadgets` and `crashed_gadgets` in the model are the same function over two maps (`models/gadgets.rs`, `failed_gadgets` at 282 and `crashed_gadgets` at 322).

## Why it is worth less than it costs

The stores grew one at a time, and each new one copied the previous. The doc comment of `CrashNotes` gives the one real reason for a separation: turning a gadget off clears its enable failure, and a crash writes exactly that switch, so the crash cause must survive the clear. That is a rule about which field a transition clears. It does not need a second store.

The cost: about 200 lines of repeated store code, four locks, four hooks, four port methods with four fake setters, and every reader has to know which of four places a text may be in. A fifth kind of note would add a fifth of everything.

## Proposal

One store, `GadgetStatus`, with one lock and one `on_change`: per gadget id a record with `enable_failure: Option<String>`, `crash: Option<String>`, `problem: Option<String>` and `host_notes: BTreeMap<HostNoteKind, String>`. The transitions become methods that say what they clear (`started`, `turned_off`, `crashed`), which puts the rules now spread over `lifecycle.rs` and the doc comments in one place. `StatusAnnouncer::announce` becomes a method of the same store. The port gets one `status() -> BTreeMap<String, GadgetStatusRecord>` and the model one map. Delete `GADGET_ENABLE_FAILURES_CHANGED`.

Smaller alternative: keep four maps but make the three string stores one generic `NoteStore` and one shared hook. Saves the repetition, keeps four port methods.

What would be lost: nothing a user sees. The four small types currently make it impossible to clear a crash note through an `EnableFailures` handle; with one store that is a matter of calling the right method.

## Effort and risk

Medium. `gadget-host` uses the stores in about 30 places (`lib.rs`, `lifecycle.rs`), the runtime holds `HostNotes` handles (bridge, SQL storage, slow-call report) that can stay as a thin handle on the new store. The tests of `gadget_status_tests.rs` (347 lines) and the lifecycle tests state the clear rules and must still pass in meaning. No pixels, no WIT.

## To assess

- Are there transitions where two of the texts must be shown together and in a fixed order, which the single record should then define?
- Should the launcher's rate-limited `GadgetNotes` (`crates/torchsnap-gadget-runtime/src/gadget_notes.rs`) stay apart? It is a different thing (a passing notice, not a state), so probably yes.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium.
- Holds; `GADGET_ENABLE_FAILURES_CHANGED` has no reader. One detail for the design: `host_notes` returns texts ordered by `HostNoteKind`, so the record keeps that order.
- Take the one-store proposal, not the generic `NoteStore`: the transitions (`started`, `turned_off`, `crashed`) are the point. `GadgetNotes` stays apart, as the todo says.
