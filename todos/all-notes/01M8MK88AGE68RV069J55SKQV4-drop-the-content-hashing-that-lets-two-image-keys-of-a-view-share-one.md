---
title: "Drop the content hashing that lets two image keys of a view share one buffer"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, memory]
---
# Drop the content hashing that lets two image keys of a view share one buffer

When a view call brings image bytes, the runtime's intake hashes every new buffer with blake3 and looks it up in a per-session index of weak pointers, so that the same picture sent under two different keys, or sent as a key and also named as a package file, is held once. Since a key now names one picture for a whole session and a resend is recognised by the key, the index serves only that double-send case. The launcher hashes the same bytes a second time for its decode cache.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Finding

`crates/torchsnap-gadget-runtime/src/view_images.rs` (read at `HEAD`):

- `ContentIndex = HashMap<[u8; 32], Vec<Weak<[u8]>>>` and `IntakeState::content` per session (lines 29, 57 to 60).
- `ImageIntake::shared` (187 to 203): hash, prune dead weak pointers, compare byte for byte against every live buffer with that hash ("so even a hash that collides never swaps one image for another"), keep or return the held one. Called for every new key (161) and every package file read (252).
- `Hasher = fn(&[u8]) -> [u8; 32]`, the `hash` field and `with_hasher` (37 to 41, 49, 96 to 100): an injectable hash so a test can force a collision.
- What already settles a key's identity without the index: `IntakeState::sent` (61 to 64) keeps, per key, the buffer a call sent and the one handed on. A resend of the same allocation is taken as is (131 to 135), other bytes under a known key replace its picture and warn once (since `95919f6ab`, around lines 128 to 150).

The launcher then hashes again: `crates/torchsnap-app/src/views/content_images.rs`, `Digests::of` (lines 99 to 111), blake3 over the buffer by its address, for the decode cache's key.

## Why it is worth less than it costs

The case: one view session holds the same bytes under two keys. A gadget that does that pays twice against its own image budget (`MAX_LIVE_IMAGE_BYTES`), which is a cost to the gadget alone and visible to its author as "my second image does not fit". For it, every image of every view is hashed on arrival (up to 8 MiB each), a weak-pointer index is kept and pruned, and a test seam exists for hash collisions of a function whose collisions nobody will see.

## Proposal

Remove `content`, `shared`, `Hasher` and `with_hasher`. A new key's buffer is handed on as it came; a package file's buffer as it was read. `sent` and `conflicts` stay and carry "one key, one picture".

What it loses: two keys with equal bytes count twice against the session's budget, and the launcher decodes them once anyway, as its cache goes by content.

If the launcher's cache should not hash either, that is a second question: within a view session `(session, ImageSource)` now identifies the bytes, so the digest is needed only for a search's inline view, whose answers bring the same picture in new buffers. I leave that out here because the cache's worth was measured for the inline case (asqr round 83).

## Effort and risk

Small. `view_images_tests.rs` loses the sharing and collision tests. The image key rule change that was uncommitted on 2026-11-29 has landed (`95919f6ab`), so this can start.

## To assess

- Is there a gadget, bundled or planned, that sends one picture under several keys on purpose (a thumbnail grid with repeats)? Then the sharing has a user and stays.
- Should the session-held package files (`held`) and the keys count against one budget as today? Unchanged by this.

Found by Fable in the review of 2026-11-29 (rendering).

## Also found by Opus

I read the intake on my own before this todo landed and first judged
the index worth keeping, for one case: the clipboard history holding the
same picture in two entries, each sent under its own key
(`clip-<id>`, `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs`
line 655). Checking that case against the code changes my view, and I
now agree with the proposal:

- The clipboard store refuses a second entry with the same content: a
  unique index on `content_hash` (`clipboard/schema.rs` line 41), and a
  duplicate copy bumps the existing entry
  (`storage_tests.rs` line 423,
  `a_duplicate_bumps_the_existing_entry_without_writing_files`). So two
  keys with equal bytes do not arise there.
- The clipboard view shows one picture at a time, the detail's preview
  (`view.rs` lines 507 to 512), so even a repeat would not be held twice
  for long.
- No other bundled gadget or the SDK sends `ImageSource::Key` images
  (`rg 'ImageSource::Key'` over `gadgets/*/src` and the built-in
  gadgets finds only the clipboard).

What I would keep from the index's job, if anything: the byte-for-byte
comparison in `sent` that tells a resend from "other bytes under a known
key" (around lines 128 to 150). It needs no hash, as the slice comparison
checks the length first. One thing to add to the assessment: a package
file and a key with equal bytes (the `shared` call at line 252) is the
second case the index merges; I found no gadget that does that either.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds; only the clipboard sends `ImageSource::Key`, and its store refuses duplicate content. Keep the byte comparison in `sent`, as Opus says.
- The image-key correction in `view_images.rs` that this waited for has landed (`95919f6ab`).
