---
title: "Fix three validator flaws in the model crate found in the night review"
kind: bug
component: gadget-sdk
origin: review
tags: [gpui-rewrite, rewrite-review, security]
---
# Fix three validator flaws in the model crate found in the night review

The adversarial review of 2026-11-21 found three flaws in `gadgets/gadget-ui` (the model crate the host and the SDK share), verified at gpui-rewrite ca345752. Ledgers in the logbook: `plans/night-review-ledger.md` (S1, S4), `plans/api-review-ledger.md` (SA7).

## Problems and agreed fixes

1. **(S1) Two nodes of one tree can share a path.** The synthetic "... N more" node that replaces children over the container limit gets the path `{path}/more` (`gadgets/gadget-ui/src/validate.rs:680-686`), which a real child keyed "more" also gets, since `path_segment` (validate.rs:838-849) escapes only `%`, `/` and `#`. The invariant "no two nodes of one tree share a path" (valid.rs) breaks, and the renderer keys node state by path. Fix: the cut node's path is `{path}/#more` (or `/#more` at the root); a key "#more" escapes to "%23more", so the segment stays unspellable. Test: a container over the limit with a child keyed "more" has distinct paths.
2. **(S4) A link can show one host and open another.** `is_host_name` in `gadgets/gadget-ui/src/link.rs` (~:76-95) accepts all-alphanumeric dotted names such as `16843009`, `0x7f.1` or `0177.0.0.1`, which URL parsers (WHATWG, the macOS opener) read as IPv4 addresses (1.1.1.1, 127.0.0.1), so the shown "Opens <host>" names another host. Fix: when the last label is all digits or 0x plus hex (the WHATWG "ends in a number" test), accept only a canonical dotted-quad (four decimal labels 0-255, no leading zeros, no 0x), which link.rs accepts today; refuse every other form with `LinkError::Host`. Tests: accept 192.168.1.1 and 1.1.1.1; refuse 16843009, 0x7f.1, 127.1, 0177.0.0.1, 1.2.3.256, 1.2.3.04.
3. **(SA7) Refusals an author can trigger say nothing actionable.** TooDeep names a wire-table node index (validate.rs:303-309), the node-count refusal (:91) names no subtree, and RequiredNodeUnusable (:558-561) says only "{path}: a required node is unusable" while its cause went into a diagnostic that is dropped when the walk returns Err (:529-541). Fix: the path in the depth and node-count texts ("the subtree at <path> brings the tree past 2000 nodes"), the cause appended to the required-node refusal ("required node of kind X is unusable: unknown kind / needs vocabulary level N"). Tests for each text.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
