---
title: "Work out what the clipboard history needs to become a WASM gadget"
kind: investigation
component: gadget-host
status: needs-discussion
horizon: next
origin: review
tags: [gpui-rewrite, review-2026-11-29, api-design, capabilities]
---
# Work out what the clipboard history needs to become a WASM gadget

The clipboard history is the last gadget compiled into the app. It is to become a WASM gadget like every other one, and the code that only serves native gadgets goes with it. This todo holds what is known about the move: what a WASM gadget has for it today, what is missing, the options with a recommendation, what the move of the App Launcher and System Settings taught, and what has to be decided and measured first. Its result is a plan with an ADR.

Read in the code on 2026-12-29, unless a line says otherwise. Paths without a crate are in `crates/torchsnap-builtin-gadgets/src/clipboard/`.

## What the history does, and what a WASM gadget has for it

| Part | In WASM today | Missing |
|---|---|---|
| Notice that the clipboard changed | no | an event or a subscription |
| Read its content and marks | no, `clipboard` only writes | a read call, a permission, a line in the install review |
| Copy an entry back, marked as Torchsnap's own write | yes (`write` with `own-write`, ADR 0075) | nothing. Return is the user action it needs (ADR 0077) |
| Text, HTML, RTF and file lists in SQL | yes, with FTS5 and triggers | a Linux path that is not UTF-8 |
| Original images | as an SQL value of up to 16 MiB | a place for larger ones |
| Preview of a large image | no | a host call, or decoding in the guest |
| List, search, detail pane | yes, `HistoryView` is written against the crate the SDK re-exports | nothing |
| Retention, settings page, shortcut, catalog row | yes, the calculator does the first two in WASM | nothing. It would be the first bundled gadget with a `[shortcuts]` table |
| "Did not start" when the desktop has no clipboard service | yes, if starting the watch can fail inside `start` | the new capability has to report it |
| The user's existing history | no | a step at app start |

The gadget does not paste into another application. "Copy to Clipboard" writes the clipboard, moves the entry to the top when the setting is on, and closes the launcher. So no capability for simulated key presses is needed. The view has no links, so it needs no `opener` permission either.

### Watching

`enable()` calls `SystemClipboard::watch` with a callback that runs on a thread of `torchsnap-clipboard` and gets the whole change, every format with its bytes and marks. macOS sends no notification, so the crate asks for the change count every 500 ms. Linux sends events.

A change marked as concealed, as password managers do, and Torchsnap's own write are dropped in the crate before the content is read (`crates/torchsnap-clipboard/src/marks.rs`). The bytes of a password never reach Torchsnap. The move has to keep this: the host never hands a concealed change to a gadget, whatever the gadget asks for.

The crate also knows the marks `transient`, `auto_generated` and `source_app`, of which the adapter `crates/torchsnap-app/src/adapters/clipboard.rs` drops the first two. A new event or record should carry all three from the start, since a field added to a WIT record later is a break.

### Storing

- The database is `sql/clipboard.sqlite3` with entries, contents and an FTS5 table. Images and other formats over 256 KiB are files under `files/`, named by their blake3 hash.
- The limits a guest meets: 16 MiB for one SQL result, 256 MiB for the database (up to 4 GiB with `[storage.sql] max-size`, which the install review names), 256 MiB of memory, 48 MiB of data in one call to the host, 8 MiB for one picture of a view.
- The crate reads up to 64 MiB per format on Linux. No limit was found for macOS.
- `search_history` in `storage.rs` selects the whole `display_text` of every entry, up to 128,000 characters each, and shortens it afterwards. In a guest, about 130 very long entries would pass the 16 MiB limit and the list would fail. The query needs a `substr`.
- The view reads every entry again on each open, keystroke and change. In a guest each row also crosses from the host.

### Previews

A PNG of at most 2048 pixels a side and 8 MiB goes to the view as it is. A larger one is decoded and scaled on the host's image pool (`preview.rs`), so that a hostile file can hang a thread of the pool but not the gadget's lane. A screenshot of 6016 x 3384 is 81 MB once decoded.

### Data on disk

The host opens `sql/storage.sqlite3` for a WASM gadget. Without a step in between, the history starts empty and the old files stay on the disk, with everything the user copied.

Both sides count migrations in `user_version`, so a renamed database should open with none pending if the gadget ships the same migrations (not tried). The rename has to take the `-wal` and `-shm` files along. `move_renamed_gadgets` in `crates/torchsnap-install/src/renamed_gadgets.rs` runs at the right time, before any gadget starts.

A gadget can probably read its old images with `read = ["${gadget-data}/files/**"]` (the manifest check accepts it, not tried). It cannot delete them, so the host has to.

The gadget id `app-torchsnap-clipboard-manager`, the row id `clipboard-history` and the shortcut id `open-clipboard` have to stay. Then the usage history, the settings, the shortcut and the on/off switch survive without a migration.

## Options

The recommendations below come from reading the code. None of them is decided.

### How a change reaches the gadget

1. **The host reads as today, keeps the change and sends an event with an id. The gadget takes the content with that id (recommended).** It is the shape of a finished request (`completed`, then `take`). No copy is lost while the kept ones fit, and the rule for concealed content stays where it is. The host needs a bound for how much it keeps.
2. An event without content, then a read of the clipboard. Nothing large waits in the host, but a second copy in between replaces the first, and on Linux the content is read twice from its owner.
3. An event with the content. Up to 64 MiB would wait in the lane's queue and land in the guest's memory without a choice.
4. The gadget asks on a timer. It wakes twice a second for ever and still loses copies.

A call in `start` that begins the watch and can fail gives the "did not start" card without further work.

### Where images are stored

1. **Everything in SQL, images up to 16 MiB (recommended if larger ones turn out to be rare).** No new interface and no files to sweep. Larger images are left out or kept scaled down. Deleted space stays in the database file until a `VACUUM`.
2. A capability that writes the gadget's own files. It keeps today's layout, but brings a quota, a sweep and path checks for one user.
3. The host keeps the content and the gadget gets a reference. That leaves half a clipboard history in the host.

### Preview of a large image

Measure decoding in the guest first. If the 6016 x 3384 screenshot takes under a second, the gadget can scale each image once when it stores it, and no interface is needed. If not, a host call that scales a PNG on the image pool, with `start` and `take`, reuses `preview.rs`.

### Who may read the clipboard

1. **Only bundled gadgets, checked by the host at load (recommended for now).** `gadgets/bundled.toml` already reserves their ids. It can open up later without a change for the gadget. The price is a permission that not every gadget can ask for, a class ADR 0100 avoided.
2. Any gadget, with a permission and a review line such as "reads everything you copy". This is the rule for every other permission. One careless click gives a foreign gadget every copied text, and with `http` it can send it away.
3. Only gadgets that carry a signature of ours: our own, or third-party ones we reviewed. Jakob raised this on 2026-12-14 as one possible way. It needs keys, a review process and a way to revoke.

ADR 0019 wants signing reconsidered once an import widens a gadget's reach beyond what the permissions bound. This import is the first candidate, so its ADR has to answer that. In each case the permission is separate from `clipboard = true`, which allows writing, so that no existing gadget gains a right. Reading follows no user action, so it is an exception to the 30 seconds of ADR 0077, as dark mode is (ADR 0103).

### What happens to the existing history

1. **Rename the database at start, let the gadget move the old images into SQL, then delete the old files in the host (recommended if images must survive).** Images over the limit are lost.
2. Rename the database and drop the images. The text survives with little code.
3. Start empty and delete the old folder. Entries expire after 30 days by default, so the loss is bounded.

## What the move of the App Launcher and System Settings taught

- **The interface first, beside the old code, then the swap in one commit.** `launchables` came with WIT, manifest key, review line, capability, adapter, SDK wrapper, test fake, ADR and docs. The gadget and the removal of the native one followed together.
- **Slow host work is a `start` and a `take`, and the host bounds it.** The SDK shows one awaited call. For `launchables` that bound is one list of a kind at a time.
- **Test fakes must judge like the host.** The fake for `launchables` treated a finished list as a user action, which the host does not. A fake for the clipboard event needs the same check.
- **Limits come from a measurement with a real WASM gadget.** An answer of 512 rows took 3.1 ms, one of 10,000 rows 69 ms.
- **Behaviour tests move to the gadget, and one test runs the real component in the host** (`crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs`).
- **Tick off the native gadget's tests one by one.** A review of the test changes since 0.17.0 found checks that got lost when a gadget moved, without anyone deciding it. Before the native clipboard is deleted, list each of its tests with the new test that covers the same behaviour, or with the reason why none is needed.
- **Run the tests of every crate that depends on the change.** The App Launcher's swap broke a test in `torchsnap-install`, which the run had left out. The name "Clipboard" is reserved there through `NATIVE_GADGET_LABELS` today and through `gadgets/bundled.toml` after the move.
- **Say what the user loses.** A crash turns a WASM gadget off until it is restarted, and the first start after an update compiles it. The history records no copies in that time.
- **A removal round afterwards pays off.** Several reviewers looked only for code that nobody used any more (ADR 0108).

The swap also touches the docs gallery and the screenshot tests, which use a prepared history (`seeded.rs`). A test can write a prepared database into the gadget's home before the start.

## What goes with the last native gadget

- The crate `torchsnap-builtin-gadgets` with its port, `register_builtin_gadgets`, `listed_metadata`, `report_builtin` and `NATIVE_GADGET_LABELS`.
- The native view host: `crates/torchsnap-gadget-services/src/host_api/views/native.rs` and `crates/torchsnap-gadget-runtime/src/native_ui.rs`, about 1,080 production and 2,220 test lines. It is a second implementation of the view loop the SDK runs for a WASM view.
- The feature `send-tasks` of `gadgets/gadget-ui`, which four host crates turn on. It makes a task's future `Send` and costs a second test run in `just/quality.just`.
- The second path in `crates/torchsnap-gadget-host/src/lib.rs`: the fields `native` and `native_views_wait` of `GadgetSlot`, `follow_native_views`, `stop_native_views`, and the special cases in `disable_slots_within` and `disable_slot`.
- The clipboard's host job for the retention. `register_host_job` stays, as the website metadata uses it.
- Much of the `Gadget` trait (`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`). `ui()` is the clipboard's alone. The bridge alone overrides `abort_start`, `abort_calls`, `disable_by`, `set_crash_hook`, `set_host_notes`, `set_effect_sink`, `may_offer_inline` and `answers_root_query`. The trait can shrink to what the bridge needs, or the host can hold the bridge type directly.

`ui-host.notify`, with which a gadget tells its own views that something changed, stays. The calculator, the App Launcher, System Settings, the dictionary and the SDK's jobs call it. The App Launcher does so from its `query`, whose answer cannot name views to wake. Its use from host threads ends with the native views.

## Suggested order

1. Measure and try what the next section lists, and settle the questions for Jakob.
2. The interface: permission, event, take, SDK with its fake, review line, ADR (it amends ADR 0019, 0075 and 0077).
3. The preview call, if the measurement asks for it.
4. The gadget in one commit, with the native one out and the step for the old data in.
5. The native view host, `send-tasks` and the trait's leftovers out, with an ADR that amends ADR 0005, 0008, 0015, 0044 and 0046. Its text could be: "A gadget is a WASM gadget." Lost is the freedom to write a quick gadget in the app itself.
6. A removal round. `README.md`, the crate READMEs, ADR 0056 and the docs site name the native history and need a look.
7. The website, on its `next` branch: torchsnap-web: `web/src/landing/gadgets/EcosystemPillars.astro`.
   - "Most of Torchsnap's own bundled Gadgets are written the same way you'd write one" becomes "All of".
   - "All those bundled Gadgets are written the way you'd write your own, and there's nothing a third-party Gadget can't reach for that a built-in one can" is not true while the history is native. After the move its first half is. The second half and "No side door" become true only if any gadget may ask to read the clipboard. If only bundled gadgets may, reword both.

## Open questions

For Jakob:

- Who may read the clipboard?
- Must the existing history survive, with images or as text only?
- May an image over 16 MiB be left out?

To measure, with a real WASM gadget:

- Opening the view and typing with 1,000, 10,000 and 100,000 entries. The native view call takes 0.44 ms at 100,000 entries without the reload.
- Storing a short text and a PNG of 15 MiB, from the event to the row.
- Decoding and scaling a PNG of 6016 x 3384: time and memory.
- The first start after an update, and the memory of the instance.
- How often real histories hold images over 16 MiB.

To try:

- The renamed database opens with the same migrations and no pending one.
- `${gadget-data}/files/**` lets the gadget read an old image.
- The FTS5 table with its triggers passes the checks on a gadget's schema.
- Two copies within 50 ms, and a copy during a view call, both arrive.
- After a crash the watch ends, and **Restart** starts it again.

## Decisions

- 2026-11-30, Jakob: every native gadget is to become a WASM gadget where that is sensibly possible, fairly soon. The clipboard history is one of them, and the native view host is not kept for it. It may turn out that it cannot be done.
- 2026-12-14, Jakob: `write` takes every format and the marks `own-write` and `concealed`, in part so that this move can use it. Built (ADR 0075). Reading stays closed until this todo.
- 2026-12-14, Jakob: transient and automatically generated copies are recorded, and the source application is stored.
- 2026-12-27, Jakob: any gadget may ask for app commands, with one review line each, against the recommendation to keep them for bundled gadgets. This was about app commands, not about reading the clipboard.
- 2026-12-29, Jakob: the website's sentences on the bundled gadgets stay as they are until this move and change with it.
- 2026-12-29, Jakob: code that only native gadgets use is kept as simple as the one left allows, since they are on the way out.

## Relations

- Relates to: [Reload only changed clipboard entries instead of every entry](01M8HXFQYGQPNQTP76FNA7EHFQ-reload-only-changed-clipboard-entries-instead-of-every-entry.md), easier after the move, or needed for it if the reload is too slow in a guest
- Relates to: [Show images from a gadget's own files once a capability writes them](01M7XKCARH8ASZE1RDR7XY3CEV-show-images-from-a-gadgets-own-files-once-a-capability-writes-them.md), the second option for storing images
- Relates to: [Run only the doctest of gadget-ui a second time with send-tasks, not its whole suite](01M8MK50BGYDCZQPP9YP48C223-run-only-the-doctest-of-gadget-ui-a-second-time-with-send-tasks-not-its.md), pointless after the move
- Relates to: [Give the host tests one scripted native gadget instead of seventeen gadget types](01M8MKGJDDGRM9FFHTXNDYD8J3-give-the-host-tests-one-scripted-native-gadget-instead-of-seventeen.md), pointless after the move
