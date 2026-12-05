---
title: "Require `api` in a gadget manifest and stop reading the API version out of import names and wasmtime's error text"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design, error-handling]
---
# Require `api` in a gadget manifest and stop reading the API version out of import names and wasmtime's error text

A manifest may leave out `[gadget] api`, the version of the gadget API the component was built for. For that case the host recovers the version from elsewhere: from the names of the component's imports and exports, and from the text of wasmtime's link error. `cargo torchsnap build` stamps `api` into every manifest it packages, and all eight gadgets of the repository declare it. A manifest without `api` could simply be refused with a message that names the field.

## Finding

- `gadgets/gadget-manifest/src/api.rs`: the field is optional ("a manifest without it loads as before and still gets the linker message", module doc lines 5-12); `check` passes a manifest that declares nothing ("the host cannot tell", lines 225-229). `from_linker_error` and `mismatch_in` (lines 185-224) search a text for `torchsnap:gadget/` or `torchsnap:host/`, cut out the interface name and the version after `@` and judge it.
- Three callers use that text search:
  - `crates/torchsnap-gadget-runtime/src/bridge.rs:1356-1368` formats the whole error chain of a failed instantiation (`format!("{error:#}")`) and searches it.
  - `crates/torchsnap-gadget-runtime/src/interface_gate.rs:97-103` runs it over each import name, with a comment on why only exact package names may reach it ("finds a package name anywhere in a message").
  - `crates/torchsnap-gadget-runtime/src/runtime/exports.rs:59-71` (`foreign_api_export`) runs it over export names.
- Two fixture gadgets exist for the path: `crates/torchsnap-gadget-runtime/tests/fixtures/old-api-gadget` ("built for gadget API 0.1 that declares no api") and `newer-api-gadget` ("imports a gadget API newer than this host's and declares no api"). `api_tests.rs` names the linker path about 20 times.
- `api.rs` also carries the rules of a future 1.0 (`judge`: "from 1.0 on a minor adds to the one before", and the third message form "this Torchsnap runs 1.0 to 1.4"), while both packages are 0.12 and ADR 26 makes every minor a hard cut until then.
- ADR 0026 records the optional field and the fallback (lines 25-29, 53-58).

## Why it is worth less than it costs

The case: an archive whose manifest has no `api`. Only a hand-packed archive can be one, since the author tool writes the field. For it the host keeps a parser of another library's error text, which changes when wasmtime rewords its message, and three call sites with their own guards. The author of such an archive gets a better answer from "the manifest declares no `api`; build the gadget with `cargo torchsnap build`" than from a version guessed out of an import name.

A second case hides behind the first: a manifest that declares the host's `api` while its component imports another version. That is a broken build. The interface gate already refuses every import name it does not know, so such a component fails with the import named.

## Proposal

Make `api` a required field of `[gadget]`: a manifest without it fails the load with its own message. `check` takes `&str`. Delete `from_linker_error`, `mismatch_in`, `foreign_api_export`, the mismatch branch of `classify` and the text search in the bridge, and the two fixture gadgets with their tests. A versioned import of another track is then an unknown import like any other name the gate does not know; its message can say "this host provides `torchsnap:host` 0.12".

Leave the 1.0 rules out until 1.0 exists: `judge` is `declared == host` and the message has two forms (older, newer).

What would be lost: the friendly message for an archive without `api`, and for a component that contradicts its own manifest.

## Effort and risk

Small to medium. `gadget-manifest` (`api.rs`, the `GadgetDef` field, error texts), the three runtime sites, two fixtures, `tools/gadget-tool` (its stamp already writes the field), ADR 0026 (amendment), `docs/api/gadget-development.md`, the manifest fixtures in `gadgets/released-api/manifests/`. The API check against the released copy may flag the manifest rule as a break; ADR 26 allows it before 1.0.

## To assess

- Does any test fixture or example manifest outside the eight gadgets rely on a missing `api` (the minimal fixtures of `torchsnap-gadget-source::test_helpers`)? They would all need the line.
- Is the message for a newer gadget ("update Torchsnap") still reached for every real case when only the declared `api` is judged? It should be, since a gadget built with a newer SDK declares the newer `api`.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium.
- Holds, with one cost the todo misses: none of the 37 fixture manifests under `crates/torchsnap-gadget-runtime/tests/fixtures/` declares `api` (`minimal-gadget` included), so all of them gain the line, plus the `torchsnap-gadget-source` test helpers. Effort is medium for that reason, still mechanical.
- Leave the 1.0 rules out of `judge` until 1.0, as proposed. Removes the fixtures `old-api-gadget` and `newer-api-gadget`, which also helps 01M8MJKY64.
- Check the minimal manifests of `torchsnap-gadget-source::test_helpers` and the released-api manifest fixtures: all need the line. Amend ADR 0026.

## Found in the check of 2026-11-29 (verify batch 02)

None of the 37 fixture manifests under `crates/torchsnap-gadget-runtime/tests/fixtures` declares `api`, so requiring it breaks every fixture loaded through the manifest parser, not only the two api fixtures. The gadget-source test fixtures were not checked.
