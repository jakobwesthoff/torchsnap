---
title: "Delete the search field and the quit answer that nothing reads"
kind: refactor
component: gadget-host
impact: low
origin: review
tags: [cleanup, simplification]
---
# Delete the search field and the quit answer that nothing reads

From the cleanup review of 2026-12-26. Each item was found by one to three reviewers; all were checked by search over `crates/`, `gadgets/` and `docs/` at `24206be76`, nothing was run. One pass, no decision needed.

- `matched_prefix` of `SearchMessage::SearchResults` (`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`). The host sets it at three places in `crates/torchsnap-gadget-host/src/lib.rs`; nothing reads it, tests and the headless example included, and the app's `convert_message` drops it with `..`. Its comment says the launcher uses it. Delete the field, the comment and the half sentence in `docs/gadget-host.md` ("`matched_prefix` set"). The parameter `matched_prefix` of a gadget's `search` is something else and stays.
- `PostAction::Quit` (`crates/torchsnap-app/src/ports/launcher.rs`). `convert_effects` never returns it; only `MockLauncher` (`test_support/mock_launcher.rs`) and its test do. The launcher's arm for it in `windows/launcher/mod.rs` calls `cx.quit()` on a path of its own, beside the real quit in `app_state::quit`. Delete the variant, the arm and the mock's case. If the mock is deleted first (todo about the scripted launcher fake), only the variant and the arm remain.

Effort: small.

## Relations


- Relates to: [Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend](01M8MJYPJG7TX3RC12X34V00ZQ-give-the-launcher-port-one-scripted-fake-instead-of-fifteen-hand.md), which deletes `MockLauncher`
