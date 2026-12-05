---
title: "Cut the command permission to a binary and its argv until a gadget needs a working directory, environment or path arguments"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security, capabilities]
---
# Cut the command permission to a binary and its argv until a gadget needs a working directory, environment or path arguments

Found in the simplification review of 2026-11-29. The `[[permissions.command]]` model lets a rule grant a working-directory root the call may choose below, environment variables the call may set with a constraint each, `path-under` arguments, variables inside fixed values, and per-rule ceilings for timeout, output and stdin. Each of these opens a way for gadget-controlled files to reach a program as configuration, so the host guards each with the "writable areas" checks. About 8 100 lines of code and tests serve the model. The one gadget that runs commands (awake) uses a bare binary name, one `literal` and one `regex` argument, and none of the rest.

## Finding

Line counts on 2026-11-29: `crates/torchsnap-caps/src/command.rs` 1626 and `command_tests.rs` 2999; `gadgets/gadget-manifest/src/permissions/command.rs` 814 and `command_tests.rs` 800; `crates/torchsnap-gadget-source/src/argv_matcher.rs` 401 and tests 588; `path_safety.rs` 309 and tests 412; `gadgets/gadget-manifest/src/vars.rs` 210 (shared with filesystem patterns).

The parts that exist for features nobody uses:

- Guest working directory: `CommandPermissionDef::cwd`, `check_guest_cwd` (`command.rs` around 763-826), `prepare_rule_root` and `rule_cwd_denied` (827-869).
- Guest environment: `CommandPermissionDef::env`, `check_env_overrides` and `checked_path_value` (1057-1137).
- Path arguments: `ArgvConstraint::PathUnder`, `argv_matcher::path_under_arguments`, the `Scope::Argument` half of `WritableAreas` (`command.rs` 529-667) and `check_rule_locations`/`check_fixed_value` (674-762) at load.
- Per-call limits chosen by the guest within rule ceilings: `CommandOptions::timeout_ms`/`max_output_bytes`, `resolve_timeout_ms`, `resolve_max_output_bytes`, the rule fields `timeout-ms-max`, `max-output-bytes`, `max-stdin-bytes`, and how the install review shows them (ADR 0095 (resolve a command rule's program at each call, refuse openers and show a rule's limits in the install review), todo `01M84JKR9A235DNRV2GGC55SCT-show-the-old-limit-when-an-update-raises-or-lifts-a-command-rules-limit.md`).
- The install review's wording of all of the above in `crates/torchsnap-install/src/permission_groups.rs` (ADR 0066 (bind command grants to what the install review shows): "the review describes a command rule's working directory and variables as written").
- Docs: ADR 0040 (WASM plugin command API), ADR 0066 (bind command grants to what the install review shows), ADR 0095 (resolve a command rule's program at each call, refuse openers and show a rule's limits in the install review), ADR 0098 (bound what a gadget guest may use) "Commands", `docs/api/gadget-development.md`.
- The user: `gadgets/awake/manifest.toml` (one rule: `osascript`, `literal "-e"`, one `regex`).

## Why it is worth less than it costs

Each option serves a gadget that does not exist yet: one that runs a tool in a directory the user picked, with variables of its choosing, on paths it passes. Those are also the options that make the security reasoning hard; the writable-areas rules exist because a working directory, an environment value or a path argument could point a program at a file the gadget wrote. Nothing is released (ADR 0096 (evolve the gadget interfaces additively: a new minor before 1.0 is a hard cut)), so the model can grow again, with its checks, when a gadget asks for it.

## Proposal

A rule is `binary` plus `argv` constraints (`literal`, `enum`, `regex`, `any-string`, `rest`). The program runs in the empty per-spawn directory with the minimal environment the host builds today; the host's fixed timeout and output caps apply (10 s and 4 MiB, or one fixed larger pair); stdin is bounded by one host constant. Remove `cwd`, `env`, `path-under`, the per-rule limit fields, the guest's `timeout_ms`/`max_output_bytes`/`cwd`/`env` options in the WIT and the SDK (next API minor), `WritableAreas` with everything that feeds it, and their review wording and tests. Keep: argv matching, the opener refusal, program resolution (ADR 0095 (resolve a command rule's program at each call)), the spawn directories, the kill sequence.

Alternative, smaller: keep the rule-side `cwd` (fixed by the rule, not chosen by the call) and drop only the guest-chosen parts; that keeps one configuration path and its check.

What breaks: nothing bundled. A future gadget that needs `git -C <dir>` or an env variable gets the feature back with its own decision.

## Effort and risk

Large in lines, medium in risk: the removal is mechanical, but the security tests must be read to see which protections stay meaningful (the per-spawn directory and the minimal environment do; the writable-area checks go with the options that needed them). Check the WIT change against `gadgets/released-api`, the install review screenshots, and the Linux/Windows confinement todo (`01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`), which gets much smaller.

## To assess

- Is a third-party gadget with commands planned for the first release (a git or Homebrew gadget, the "gadget-bundled executables" todo)? Which of the options would it need?
- Does the variable syntax in argv `literal`s (`${gadget-data}` and friends) have to stay for any bundled use? (awake uses none.)

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds: the line counts match and the only `[[permissions.command]]` rule is awake's (`osascript`, `literal "-e"`, one `regex`).
- A fact in Fable's addendum does not hold: only awake runs commands. bangs and zerotier pass HTTP timeouts, not command timeouts. So keeping the call's `timeout_ms` protects awake alone; the "behaviour change for three gadgets" argument shrinks to one.
- The two views: Opus cuts to binary plus argv in one go; Fable cuts in two steps (first the call-chosen `cwd`, `env`, `stdin` and their rule fields; `path-under` decided apart). I find Fable's split stronger: step one removes the subtle rules (link resolution, value replacement) and nothing anyone uses, while a path argument bound to a root is the first thing a real third-party command gadget would ask for.
- Question for Jakob: cut the command permission now to binary plus argv (both steps), or only step one and keep `path-under` until a gadget needs it?
- WIT change of the next minor; do before the 0.12 snapshot if taken. Order before naming step N7a (it shrinks the command twin there) and before 01M8MK4R98.

## Relations

- Relates to: [Refuse a command call that two rules accept at run time instead of guessing rule overlap from the manifest](01M8MK4R98A788JVFC0NMA6THD-refuse-a-command-call-that-two-rules-accept-at-run-time-instead-of.md), the other half of the command rule model

Found by Opus in the review of 2026-11-29 (simplification).

## Also found by Fable

I filed the same finding a few minutes later, narrower, and folded it into this one (my note `01M8MKK202...` is deleted). I agree with the direction. Where I see it differently:

- I would cut in two steps and stop after the first if it feels far enough. Step one: the three options a call chooses, `cwd`, `env` and `stdin`, with the rule fields `cwd`, `env` and `max-stdin-bytes`, `check_guest_cwd`, `prepare_rule_root`, `check_env_overrides`, `checked_path_value` and the `Scope::Configuration` half of `WritableAreas`. These are the parts with the subtle rules (link resolution against a root, canonical replacement of values, no path separators in pattern-checked values). Step two is `path-under` arguments with the rest of `WritableAreas`. An argv constraint that binds a path to a root is the one piece I expect the first real third-party command gadget to ask for, so I would decide it apart.
- The per-rule ceilings (`timeout-ms-max`, `max-output-bytes`) are a rule a gadget's author writes to limit the same author's calls. Their only reader besides the clamp is the install review. I agree they can go. But I would keep the call's own `timeout_ms`, clamped to the host maximum: awake, bangs and zerotier pass a timeout today (`rg timeout gadgets/<gadget>/src`), and a fixed 10 s for every command is a behaviour change for them, where the other removals change nothing bundled.
- Evidence I counted for my note: of the 2 999 lines of `command_tests.rs`, 233 name `cwd` or `env`; 16 lines of `gadgets/gadget-manifest/src/permissions/command.rs` and 27 lines of the install review's two files name `cwd`, `env` or `stdin`.
- The base that stays is worth one sentence in the docs, since it is the actual protection: a command runs in an empty directory made for that spawn, with `HOME` and `TMPDIR` of its own, a fixed `PATH` and only locale and time zone inherited (`command.rs`, the "Environment" comment around lines 1040-1049).
