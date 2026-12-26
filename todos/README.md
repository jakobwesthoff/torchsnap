# Todos

This directory is an [ntropy](https://ntropy.westhoffswelt.de) vault
holding the deferred work of Torchsnap: bugs, features, refactors and
open questions. Each todo is one Markdown note in `all-notes/`, named
`<ULID>-<slug>.md`. The ULID is the todo's permanent identity.
`by-component/` and `by-tag/` are views, derived symlink trees that git
ignores.

Run every command with the vault pinned and `-n`, from anywhere in the
repository. There is no `.ntropy-vault` pointer file on purpose, so
ntropy commands for other vaults keep working inside this repository.

## Format

```yaml
---
title: "Settings watcher drops a write during reload"
kind: bug
component: backend
status: blocked     # requires a Depends on or Blocked by line
impact: high
horizon: next
origin: review
tags: [concurrency]
---
```

- `title` (required): always double-quoted. It names the concrete subject
  and the change or problem, in sentence case; no prefix such as a kind,
  component or ticket label goes before it. The H1 repeats it.
- `kind` (required): `bug` (wrong today, even if unconfirmed),
  `feature` (new capability), `improvement` (better for users or
  operators, not wrong now), `refactor` (restructures code, no
  behaviour change), `docs`, `chore` (no behaviour or logic change:
  dependencies, build, CI, comments, manual release checks),
  `investigation` (a question to settle by research or by the user's
  decision), `plan` (coordinates todos that point at it). When several
  fit, take the first of bug, feature, improvement, refactor, docs,
  chore; `plan` and `investigation` win over those, and a plan wins over
  an investigation.
- `component` (required): one value from the list below.
- `status`: `needs-discussion` (the direction is unsettled; discuss
  before anyone works on it) or `blocked` (waits on another todo or an
  outside event). Absent means ready. `needs-discussion` wins when both
  apply.
- `impact`: `critical` (loses data, breaks core use, or an exploitable
  security hole), `high` (degrades a core feature, fails often, or
  hardens a security boundary), or `low` (polish). Absent means normal.
- `horizon`: `next` or `someday`. Absent means normal backlog. A
  `someday` todo ends with a `## Revisit when` section naming what
  brings it back, or "No trigger known; reconsider at the next sweep."
- `origin`: the first that fits of `incident`, `review`, `upstream`,
  `implementation`, `discussion`, `request`, `idea`; absent means not
  recorded.
- `tags`: topics from the list below.

Values are written exactly as listed. Defaults are never written: no
`status: ready`, no `impact: normal`, no `horizon: backlog`. Never add
`id`, `created`, `modified` or another date field; the ULID carries the
creation time.

The body opens with a paragraph that stands alone. Relations to other
todos go in a final `## Relations` section, one line per target:
*Depends on*, *Part of* and *Relates to* link `[Title](<ULID>-<slug>.md)`,
where the filename is
`basename "$(ntropy --vault "$VAULT" search -n -p <ULID>)"` and the
target must already exist; a todo in another repository is written as
plain text, `<repository> todo <ULID> (<title>)`. *Blocked by* names an
outside event in plain text. A relation is written on the dependent
side only: the todo that depends on, is blocked by, or is part of
another carries the line; *Relates to* goes on the todo with the larger
ULID; a plan never lists its steps. A todo with a *Depends on* line to
an existing todo, or a *Blocked by* that still holds, has
`status: blocked`. Code comments and docs refer to a todo by its
filename without a path, `<ULID>-<slug>.md`; when a todo is retitled
and reconcile renames it, those citations change with it
(`rg -i <ulid>` finds them).

Code references name the repo-relative path and the symbol. Line
numbers in older todos drift as the code changes, so find the code
again before acting on one.

## Components

- `gadget-host`: everything a gadget runs in and against, its memory
  footprint and its architecture: the WASM runtime and the host API
  (`crates/torchsnap-gadget-runtime`), registration, lifecycle and
  dispatch (`crates/torchsnap-gadget-host`), the host-gadget contract,
  the capabilities and gadget sources (`host_api`, `caps` and
  `gadget_source` in `crates/torchsnap-gadget-services`), install and
  uninstall (`crates/torchsnap-install`), and the rule crates in `gadgets/`
  the host uses: `gadget-manifest`, `gadget-sql`, `gadget-ui`,
  `gadget-ui-host`
- `gadget-sdk`: the SDK for gadget authors, Rust in `gadgets/gadget-sdk/`
  (which owns the WIT world in `gadgets/gadget-sdk/wit/`), the released
  API in `gadgets/released-api/` and the gadget template in
  `gadgets/com-example-template/`
- `backend`: Rust host code outside the gadget runtime: storage
  (`crates/torchsnap-storage`), settings and the console records
  (`settings` and `console` in `crates/torchsnap-base`), the control API
  (`crates/torchsnap-control`), HTTP and website metadata, images and
  icons (`network` and `images` in `crates/torchsnap-gadget-services`),
  updates (`crates/torchsnap-updates`), Markdown
  (`crates/torchsnap-markdown`), errors and paths
  (`crates/torchsnap-base`), and the bridge and models in
  `crates/torchsnap-app`
- `ui`: the GPUI side: the component crate `crates/torchsnap-ui` and the
  windows of `crates/torchsnap-app` (launcher, settings, console,
  welcome, update), shared UI infrastructure
- `gadgets`: work on a single gadget, WASM (`gadgets/<id>/`) or built-in
  (`crates/torchsnap-builtin-gadgets`), and ideas for gadgets that do
  not exist yet; the gadget is named in the title
- `platform`: OS-specific bugs and integrations (macOS, Linux, Windows),
  `crates/torchsnap-platform`, the clipboard backends in
  `crates/torchsnap-clipboard` and the adapters over them in
  `crates/torchsnap-app/src/adapters/`
- `project`: build, CI, release, repository-wide docs, product
  decisions, the workspace's architecture rules
  (`crates/torchsnap-architecture`) and the shared test helpers
  (`crates/torchsnap-test-support`); only when no other component fits

## Tags

- `macos`, `linux`, `windows`: tied to one platform. Not needed under
  `component: platform` when the title names the platform.
- `security`: a vulnerability, hardening, or a trust boundary.
- `privacy`: data exposure or disclosure.
- `capabilities`: gadget capabilities and their permissions.
- `concurrency`: races, locking, async ordering.
- `error-handling`: how failures are reported or recovered.
- `performance`: speed and latency.
- `memory`: memory footprint.
- `testing`: tests and test infrastructure.
- `ux`: user-facing interaction and presentation.
- `accessibility`: accessibility.
- `dependencies`: third-party dependencies and their upgrades.
- `ci`: continuous integration.
- `tooling`: developer tooling.
- `migration`: large structural moves such as a framework major version.
- `api-design`: shape of an API, host or SDK.
- `logging`: logs and diagnostics.
- `config`: configuration files and options.
- `gpui-rewrite`: part of the rewrite of every UI in GPUI that removes
  Tauri; the plan todo links the rest.
- `rewrite-review`: found in an adversarial review of the GPUI
  rewrite (2026-11-17, 2026-11-20).
- `review-finding`: a finding of a review agent that nobody has assessed
  yet (status `needs-discussion`). It is discussed, assessed and refined
  first, then done or dropped; it is not ready work.
- `simplification`: less complexity: unify what is described twice,
  remove what serves an unlikely case, report an error instead of
  handling a case nobody needs.
- `cleanup`: tidier code, tests, rules or documents without a new
  feature, found by looking for it, such as in the architecture and
  refactoring reviews of 2026-12-26. A todo that would change an ADR or a
  rule of AGENTS.md says so in a section "Changes a decision" or "Changes
  a rule".
- `rendering`: everything the app renders (the gadget UI primitives and
  their renderer, the windows, the components) and how it uses GPUI,
  its setup and its state management.
- `review-2026-11-29`: filed by the six review agents of 2026-11-29
  (simplification, tests, rendering), so the run's findings can be found
  together.

## Related repositories

- `../torchsnap-docs`
- `../torchsnap-web`

## Filing and editing a todo

Never create a note file in `all-notes/` by hand: the ULID must come
from ntropy. Compose the whole note first, including the filenames of
the todos it links, then let ntropy allocate it and write it in the same
Bash invocation, since `new` leaves an empty note until `write` runs.
The title goes to `new` in single quotes (an apostrophe inside becomes
`'\''`, as in `'Don'\''t drop writes'`) and into the frontmatter in
double quotes:

```bash
VAULT="$(git rev-parse --show-toplevel)/todos"
note=$(ntropy --vault "$VAULT" new -n --empty -p 'Settings watcher drops a write during reload')
ntropy --vault "$VAULT" write -n "$note" <<'EOF'
---
title: "Settings watcher drops a write during reload"
kind: bug
component: backend
---
# Settings watcher drops a write during reload

What is wrong, where, and why it matters.
EOF
```

If `write` fails, fix the text and run `write` again on the same note.
To edit a todo, edit the file `ntropy --vault "$VAULT" search -n -p <ULID>`
prints, then run `ntropy --vault "$VAULT" reconcile -n`. Before
committing, `ntropy --vault "$VAULT" reconcile -n --strict` must exit 0.

## Finding work

```bash
VAULT="$(git rev-parse --show-toplevel)/todos"
ntropy --vault "$VAULT" search -n 'not status:blocked and not status:needs-discussion and not horizon:someday and not kind:plan'
ntropy --vault "$VAULT" search -n status:needs-discussion
ntropy --vault "$VAULT" search -n 'impact:critical or impact:high'
ntropy --vault "$VAULT" search -n component:gadget-host
ntropy --vault "$VAULT" search -n -P '<ULID>'     # print one todo
```

## Working on a todo

Bug fixes are test-first: a regression test that fails, then the fix
(see `AGENTS.md`, "Tests and quality gates").

## Closing a todo

A finished todo is deleted in the commit that finishes the work, or,
when the work is already committed, in a commit of its own that names
those commits by short SHA. Before deleting it:

1. Find every reference: `ntropy --vault "$VAULT" search -n "text:<ulid>"`
   for other todos, and `rg -il --hidden --glob '!.git' <ulid>` in the
   repository and the related repositories above.
2. Remove its *Depends on* line from every todo that depends on it, and
   their `status: blocked` when no blocker line remains. If the todo is
   dropped rather than done, re-evaluate each dependent as well: drop
   it, rewrite it, or set `status: needs-discussion` with a Decisions
   line naming the dropped prerequisite. Update or remove other links
   and the docs that mention it.
3. If it has a *Part of* line, update its plan's Steps prose; when no
   other todo has a *Part of* line to that plan, close the plan too.
4. An investigation's findings go into an ADR, the docs or the todos it
   produced; if none fits, ask whether to keep them at all.
5. Delete it with `ntropy --vault "$VAULT" delete -n -f <ULID>`.

Git history is the archive. Work that landed only partly gets the todo
rewritten to cover what remains instead.

## Sweeping for finished work

After a large work package is done, Sonnet or Haiku agents check every
todo for work that has already been done. Todos that are fully done are
deleted as described above. Todos that are partly done are rewritten to
cover only the remaining work.
