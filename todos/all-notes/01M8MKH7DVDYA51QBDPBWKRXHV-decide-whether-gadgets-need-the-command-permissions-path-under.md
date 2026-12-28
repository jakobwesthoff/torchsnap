---
title: "Decide whether gadgets need the command permission's path-under arguments and per-rule limits"
kind: investigation
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-2026-11-29, security, capabilities]
---
# Decide whether gadgets need the command permission's path-under arguments and per-rule limits

The simplification review of 2026-11-29 proposed cutting the `[[permissions.command]]` model down to a binary and its argv. Jakob decided on 2026-11-30 to keep the model, including the working directory (`cwd`), environment (`env`) and stdin, since gadgets may want them later. He is not sure about two features: the `path-under` argument constraint and the per-rule limits. This todo explains both so a later session can start from the code and decide whether they stay, shrink or go.

## What `path-under` is

A rule lists one constraint per argv position. `path-under` is one of the kinds (beside `literal`, `enum`, `glob`, `regex`, `any-string` and `rest`). The manifest writes it as `{ kind = "path-under", root = "<directory>" }`, where the root may use the variables `${home}`, `${xdg-config}`, `${xdg-data}` and `${gadget-archive}`. `CommandPermissionDef` and `ArgvConstraint::PathUnder` are in `gadgets/gadget-manifest/src/permissions/command.rs`.

What a rule with `path-under` lets a gadget do: pass the program a path of its own choosing at that position, as long as the path lies under the root. Example: `binary = "git"`, `argv = [{ kind = "literal", value = "-C" }, { kind = "path-under", root = "${home}/Projects" }, { kind = "literal", value = "status" }]` lets the gadget run `git -C <any directory below ~/Projects> status`. The program runs outside the gadget's sandbox with the user's rights, so the gadget decides which files below the root the program touches, within what the rest of argv allows. Without `path-under` a path can only reach the program through `literal` or `enum` values the manifest fixes, or through `regex`, `glob` and `any-string`, which match text and not locations.

The checks that guard it:

- Matching (`crates/torchsnap-gadget-services/src/gadget_source/argv_matcher.rs`, `position_matches`): the argument must be absolute and contain no `..` component. Then `path_safety::canonical_under_root` resolves symlinks along the deepest existing part of the path and requires the result to lie under the canonical root. A dangling symlink on the path is refused, so is any I/O failure. A path that fails any step does not match, and the call is denied as matching no rule.
- Load time (`check_rule_locations` in `crates/torchsnap-gadget-services/src/caps/command/writable_areas.rs`, and manifest validation): the root and the paths in fixed values must not lie in an area the gadget can write (the app data directory, every gadget's `gadget-home/<id>/`, installed packages, the host's stores). A manifest root with `${gadget-data}` or `..` is rejected.
- Call time (`command/mod.rs`, around the `path_under_arguments` loop): the path the call passes must not lie in or contain those writable areas either, checked by `WritableAreas::deny_touching`.
- Install review: the rule is shown, and `any-string` positions are marked "Any arguments".

The reason for the writable-area checks: a file the gadget wrote must not reach a program as configuration (a `.git/config`, a dotfile), because that would turn a harmless command into one that runs gadget-chosen code. The same checks exist for `cwd` and `env`, which is why the review counted them together, about 8 100 lines of code and tests serve the whole model (`command.rs`, since split into `caps/command/`, 1626 plus tests 2999 in the `caps` module of `torchsnap-gadget-services`, `argv_matcher.rs` 401 plus 588, `path_safety.rs` 309 plus 412, the manifest side 814 plus 800, counted 2026-11-29). Nothing bundled uses `path-under`: the only command rule is awake's (`osascript`, one `literal`, one `regex`).

## What the per-rule limits are

A rule may carry `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes` (`RuleBounds` in `argv_matcher.rs`). A call chooses its own `timeout_ms` and `max_output_bytes` in `CommandOptions`; the host clamps them (`resolve_timeout_ms`, `resolve_max_output_bytes` in `command/mod.rs`):

- Defaults: 10 s and 4 MiB per stream. Host maxima: 30 minutes and 64 MiB.
- A rule's `timeout-ms-max` and `max-output-bytes` lower the maxima for calls matching that rule. A call asking for more is clamped, not refused.
- `max-stdin-bytes` refuses a call whose stdin is larger. Stdin cannot be cut, as the program would read other input than the gadget sent. Without it the rule sets no stdin ceiling of its own.
- A zero value is refused at manifest parse time.
- The install review shows each limit to the user (ADR 0021).

So a rule's limits are written by the gadget's author to bound the same author's calls, and the user reads them in the review. The host's own caps apply with or without them. Awake sets none and relies on the 10 s default.

## If `path-under` stays or goes

For a `path-under` argument the matcher resolves the path and drops the result. `prepare` then asks `path_under_arguments` for the positions and resolves each path again. If `path-under` stays, `matches` should return the resolved arguments, so that the path that was checked is the one that is passed on. If it goes, so does this code.

## Open questions

- Is a third-party gadget with commands expected soon (a git or Homebrew gadget, the "gadget-bundled executables" todo)? Would it need a path argument bound to a root, or would a fixed directory in `cwd` do?
- Is a path argument checked against a root worth the writable-area rules it drags in, or should a gadget that needs it ask for the feature when it exists? Torchsnap 0.17.0 released the gadget API with it. Before 1.0 a new minor of the API is a clean cut (`gadgets/released-api/README.md`), so removing it takes such a minor, and the feature can come back later with its own decision.
- Do the per-rule limits earn their review lines, or are the host's caps and the call's own options enough?
- If `path-under` goes, the WIT's `path-resolver` interface (made to build argv strings that satisfy it) needs a second look.

## Decisions

- Jakob, asqr round 95, 2026-11-30: keep the command permission as it is for now; `cwd`, `env` and stdin stay since gadgets may want them. `path-under` and the per-rule limits are to be discussed in a later session, as he is unsure what `path-under` is, whether it is useful and whether it is risky.

## Relations

- Relates to: [Refuse a command call that two rules accept at run time instead of guessing rule overlap from the manifest](01M8MK4R98A788JVFC0NMA6THD-refuse-a-command-call-that-two-rules-accept-at-run-time-instead-of.md), the other half of the command rule model
