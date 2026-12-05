---
title: "Recognise an inline view picture by its content, not by where its bytes are in memory"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, performance]
---
# Recognise an inline view picture by its content, not by where its bytes are in memory

Found while building fix step 4b of the primitives review (2026-11-29,
`30bbbd8b`). The launcher keeps decoded pictures so it does not decode
them again. For the inline view above the results the key of that cache
is the address of the picture's byte buffer (`Arc::as_ptr` in
`crates/torchsnap-app/src/windows/launcher/content_images.rs`, the
`ContentKey` hash and the `holds` check), not its content. If the gadget
sends the same picture again with its next inline view and the host puts
the bytes into a new buffer, the launcher does not recognise it and
decodes it again; the card shows the placeholder for a moment on every
update.

## First check

Whether this happens at all: does the host reuse the byte buffer of an
unchanged picture between two inline views, or build a new one each
time? If it reuses it, the address key works and this todo can be
closed with that finding.

## Suggested fix

If the buffers are new each time, key the cache by the content (a hash of
the bytes, computed once when they arrive) instead of the address. Test:
two inline views with equal picture bytes in different buffers decode
the picture once.

## Decisions

- Jakob, 2026-11-29 (asqr round 81): file it. Round 82: asked whether
  the cache is needed at all. It is: it keeps decoded pictures between
  frames and enforces the per-gadget limits (64 MiB, 32 Mpx/s). Round 83
  ("test"): write the test of the first check now, right after step 5a;
  if it fails, change the key to the content; if it holds, close this
  todo.
