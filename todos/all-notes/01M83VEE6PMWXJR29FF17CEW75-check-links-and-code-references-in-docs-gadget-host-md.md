---
title: "Check links and code references in docs/gadget-host.md"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, tooling]
---
# Check links and code references in docs/gadget-host.md

The docsland report (2026-11-21) found that nothing checks the gadget docs for broken links or stale code references. The author docs are on the docs site, whose build checks its internal links. The repository keeps `docs/gadget-host.md`, how the host runs gadgets. `just lint-gadgets-docs` (`just/quality.just`) runs `cargo doc` over the gadget crates with rustdoc warnings denied and reads no file under `docs/`, so a markdown regression in `docs/gadget-host.md` passes every gate.

## Scope

Add a check, run by `just fullcycle` (through `just lint` or its own recipe), over `docs/gadget-host.md`:

- Relative links resolve to a file, and a `#anchor` resolves to a heading of the target.
- Code references in backticks that name a repository path (`crates/...`, `gadgets/...`) point at an existing file.
- Symbol references are the hard part; decide whether to check that a named symbol occurs in the named file, or to leave symbols to review.

Shell script under `tools/` with `shellcheck` (`just lint-shell` finds scripts by extension and shebang), or a small Python tool with tests like `tools/tests/test_generate_licences.py`. Look for an existing markdown link checker that runs offline before writing one.

## Done when

A broken relative link and a missing path in a doc make a gate fail, with a test that pins both, and the docs pass the check.
