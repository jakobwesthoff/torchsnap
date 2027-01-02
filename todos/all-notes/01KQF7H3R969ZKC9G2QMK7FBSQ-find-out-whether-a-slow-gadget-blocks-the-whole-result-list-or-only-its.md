---
title: "Find out whether a slow gadget blocks the whole result list or only its own row"
kind: investigation
component: backend
origin: incident
---

# Find out whether a slow gadget blocks the whole result list or only its own row

When the open-url gadget was ported to WASM (commits `72615b6`, `286f724`), its search called a host import that could wait two seconds or more on the network. As observed in use, the entire result list stayed empty during that wait, not only open-url's row, and later searches stayed empty too, even after the query was cleared and changed. The cause was never found. It matters because gadgets have separate instances with separate locks, so a slow one should cost only its own row.

That particular stall is gone: no host import blocks a gadget's call on the network any more, and open-url waits for its lookup in a task (`look_up` in `gadgets/app-torchsnap-open-url/src/lib.rs`). A gadget whose own `search` computes for long can still hold its instance, so the question stays open for that case.

## What the code says

Read on 2026-12-26, not measured:

- `GadgetHost::run_search` (`crates/torchsnap-gadget-host/src/search/run.rs`) sends the catalog batch before it starts any query gadget. `search_catalogs_static` matches the entries every gadget already published and calls no guest, so a gadget that holds its lock does not slow it down.
- Every query gadget then runs as its own `spawn_blocking` task of a `JoinSet`, and its results go to the `ResultSink` as its task ends. Only two messages wait for more than one gadget: the definitive word that no inline view comes waits for the gadgets that may offer one (`finish_inline`), and `SearchMessage::Done` waits for all.
- The launcher merges each batch as it arrives (`apply_message` in `crates/torchsnap-app/src/windows/launcher/view.rs`, `apply_batch` in `results.rs`), with no gate on completion.

By reading, only the slow gadget's own row is late.

## Questions that remain

1. **Reproduction.** Give a test gadget a `search` that computes for several seconds, type a query in the running app, and note from the console's timestamps when the other gadgets' rows appear, such as the calculator for `=2+2` or the app launcher for part of an app's name.
2. **The next keystroke.** `WasmGadgetInstance` holds `Mutex<Store>` during a call (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`), and `newest_search` with `search_order` makes an outdated search return early once it gets the lock. Check what a second and a third keystroke do while the first still holds it: whether the slow gadget's later searches come back, and whether the waiting calls take blocking threads the other gadgets need.
3. **What the user sees.** Check that the launcher paints the rows it has before `Done` arrives.

If the other gadgets' rows appear on time, the matter is contained to one gadget and this todo closes with that finding. If the list stays empty, there is a gate the reading missed, and it needs a todo of its own.
