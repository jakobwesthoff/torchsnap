---
title: "Refuse a tree with too many markdown links, and make the markdown parse cache prove its worth or go"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, performance, error-handling]
---
# Refuse a tree with too many markdown links, and make the markdown parse cache prove its worth or go

The host parses the markdown nodes of a view's tree before the launcher draws them. Two things in that step go against how trees are treated elsewhere. A tree with more links than the cap is repaired: the later links silently lose their target and a warning is written. And every parsed node is kept per session with a blake3 hash of its source, so that a node whose text did not change is not parsed again.

## Finding

`crates/torchsnap-gadget-runtime/src/view_markdown.rs` (204 lines):

- The cap: `take_permitted` (from line 60) counts links across the nodes of a tree against `Caps::HOST.markdown_links()` (200 by the test `links_past_200_keep_their_text_without_a_target`). Past the cap it builds a copy of the document without the surplus targets (`keep_links`) and pushes the warning "A view's tree has more than 200 links; the later ones keep their text without a target". `gadgets/gadget-ui-host/src/report.rs` (`markdown_links`, around line 77) documents the cap the same way.
- The cache: `MarkdownIntake::parsed` is a `Mutex<HashMap<SessionId, HashMap<String, Parsed>>>`; `Parsed` holds the hash, the document and its links. Each call hashes every markdown source, reuses the entry of the same path when the hash matches, parses otherwise, and replaces the session's map with the nodes of the newest tree. `forget` removes a session's map when it ends. One test covers it (`an_unchanged_node_is_not_parsed_again`).
- A view sends its tree only when it changed (the SDK compares a fingerprint, `gadgets/gadget-sdk/src/views.rs`, around line 439), so the cache helps in one situation: a tree that changed somewhere else while a markdown node stayed the same.

## Why it is worth less than it costs

The cap as a repair: the spec's rule for trees is that the host repairs nothing. A tree over the node cap is refused; a second picture under a key is reported. A tree with 201 links is an author's mistake of the same kind, and the author learns of a refusal sooner than of links that stopped working from the 201st on.

The cache: it saves a parse of a markdown text, which for texts of the size a view shows is a small fraction of a millisecond, at the price of a hash of the same text, a lock, a table per session with its cleanup, and the rule that the table always mirrors the newest tree. When the picture decode cache was questioned (asqr round 82), the answer was that a cache has to prove its worth by a test of the time it saves. This one has no such test.

## Proposal

- Count the links in the tree's check and refuse a tree past the cap with the rule named, like any other cap. `keep_links` then serves only links the gadget may not open, which is a permission and stays.
- Measure the parse of the largest markdown a tree may carry. If it is far below a frame, delete the cache: `MarkdownIntake` becomes a function, `forget` and the per-session table go. If it is not, keep it and add the test that shows the saving.

What would be lost: a view with more than 200 links shows nothing until its author removes some, where today it shows text. And, without the cache, a parse per changed tree per markdown node.

## Effort and risk

Small. `view_markdown.rs`, the tree check in `gadget-ui-host`, their tests, the limits table of the developer guide. The open todo `01M842TK3EJEXFYBNRXMHP9GT9-lay-out-a-large-markdown-view-within-one-frame-on-the-real-text-system.md` is about laying markdown out, not parsing, and stays.

## To assess

- How large may one markdown node be, and how long does comrak take for it? That number decides the cache.
- Is "more than 200 links" a case where showing the text without targets was chosen on purpose (a long release note, for example)?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small.
- Holds, with one correction: the links are counted at host intake, where the markdown is parsed, not in the gadget-ui-host tree check (which does not parse markdown). So the refusal has to be raised from `take_permitted`'s caller, and `keep_links` is changed, not merely left for permissions.
- Measure the parse of the largest markdown a tree may carry before deciding the cache.
