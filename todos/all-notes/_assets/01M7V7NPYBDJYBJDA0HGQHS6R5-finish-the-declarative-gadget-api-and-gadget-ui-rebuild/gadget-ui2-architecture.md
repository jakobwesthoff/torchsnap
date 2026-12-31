# Gadget UI architecture

What this document says about native gadgets, gadgets compiled into the app,
no longer applies: Torchsnap ships none (ADR 128).

Design round 2: the merged architecture (phase 2, 2026-11-19), with the
fixes of the phase 3 adversarial review (2026-11-20; findings in
`architecture-ledger.md`, changes in `merge-notes.md`, "Phase 3") and
the revision pass of 2026-11-20, which applies the maintainer's answers
to D1 to D4 and Q1 to Q42 and the technical decisions of
`revision-brief.md` (log in `revision-notes.md`), and the final pass
after review 2 (2026-11-20), which applies the agreed fixes of
`review2-ledger.md` and the maintainer's decisions of 02:23 (log in
`final-pass-notes.md`). Section 16 lists what is decided and what is
still open. No code exists for any of it. Every Rust, WIT and TOML
block is a proposal unless a file and line follows it.

Sources: the six parts of this round (`components-draft.md`,
`runtime-draft.md`, `trust-draft.md`, `evolution-draft.md`,
`api-draft.md`, `perf-report.md` and their ledgers, all in
`plans/gadget-ui2/`), the brief with its appended notes, the
maintainer's answers in the logbook's `decisions.md`, and
`revision-inputs.md`. How each conflict between the parts was resolved,
and what the merge dropped or changed, is in `merge-notes.md`.

Path shorthands:

- `RW/` is the rewrite checkout
  `/Users/jakob/Development/github/jakobwesthoff/torchsnap-rewrite/`,
  branch `gpui-rewrite`, HEAD `738a0cb3` when the merge was written; the
  revision pass re-read the citations it added on HEAD `b8c27087`, the
  final pass those it added or touched on HEAD `59274a9e`.
- `LA/` is `RW/crates/torchsnap-app/src/windows/launcher/`, `UI/` is
  `RW/crates/torchsnap-ui/src/`, `CORE/` is
  `RW/crates/torchsnap-core/src/`, `SDK/` is `RW/gadgets/gadget-sdk/src/`.
- `WIT` is `RW/gadgets/gadget-sdk/wit/torchsnap-gadget.wit`, package
  `torchsnap:gadget@0.3.0` (`WIT:9`).
- `WT/` is the locked wasmtime 49.0.5 source,
  `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wasmtime-49.0.5/src/`.
- `GPUI/` is the pinned GPUI, zed `faf8f0b`,
  `~/.cargo/git/checkouts/zed-a70e2ad075855582/faf8f0b/crates/gpui/src/`.
- Part names in brackets, such as [components 9.3], point at the part
  draft and section a statement comes from, where the detail lives.

Code citations come from the parts, whose reviews checked them. The
merge re-read these on HEAD `738a0cb3`: `WIT:9`, `:971-990`,
`CORE/wasm/interface_gate.rs:36`, `RW/crates/torchsnap-core/Cargo.toml:57`,
`CORE/wasm/runtime/engine.rs:65`, `:69`, `CORE/gadget_host.rs:271-280`,
`RW/gadgets/bangs/src/lib.rs:13-18`, `:52-71`, `:516`,
`CORE/gadgets/clipboard/schema.rs:97-105`, `:128-139`,
`CORE/gadgets/clipboard/storage.rs:145`, `:219`, `:452`, `:609`. The
revision pass read on `b8c27087`: `RW/gadgets/calculator/` (all of
`src/lib.rs`, `Cargo.toml`, `manifest.toml`, `migrations/001_init.sql`),
`SDK/lib.rs:85-209`, `WIT:99-129`, `:920-968`, the `Cargo.toml` of
every gadget for `nucleo-matcher`, `CORE/commands/types.rs:353-360`,
and the call sites of blocking imports listed in 14.2.

## 1. Summary

1. **A gadget describes its UI as a tree of generic host components.**
   The host draws it with `torchsnap-ui` components and owns every key,
   focus, selection, scroll, size, colour, the footer and the
   accessibility tree. A gadget never sees a key, a pixel size or a
   colour. No node kind names a use case (section 4).
2. **Typed in Rust, open on the wire.** Authors build a typed tree with
   builders from one shared model crate. On the WIT the tree is a flat
   table of nodes whose kind is a name and whose properties are an open
   list, so the vocabulary grows without breaking built gadgets. A
   machine-readable vocabulary file and a conformance test take over the
   checking that a closed WIT variant would have done (section 5).
3. **Launcher only, for now.** Gadget UI appears in the launcher window
   and nowhere else. Panels (windows of their own) and forms are a later
   option outside the step sequence; Settings stays data, drawn by the
   host from the manifest (section 3).
4. **The inline view.** A search result is always a row. A gadget may
   return, beside its rows, one inline view: a block of display nodes
   with its own frame and height, drawn above the result list and not
   part of it, with actions through the six slots. It is the first
   keyboard stop; Enter runs its primary action, Down moves into the
   list. Each inline carries a score and the highest wins. Only gadgets
   with the `inline-view` permission, shown in the install review, may
   send one. The calculator's `2+2` is such an inline. The same block
   may sit above a view's list, which is how the calculator view keeps
   Enter on the current result (sections 3.2, 4.4).
5. **Views are sessions in the Elm shape.** `open`, `update`, `view`,
   `subscriptions`, `close`, with the view's own typed `Msg`. One guest
   call per batch of events returns the new tree, effects and the
   subscription list. A view's name and prefix, and the gadget's search
   prefixes, are constants in its code, read once by the host when the
   gadget is enabled and checked against the prefix rules; the manifest
   has no title, placeholder or prefix. `search` stays one stateless
   call per keystroke (sections 3, 6).
6. **A small view stack.** A view may open another view; Escape on an
   empty query goes back to the previous one, at most 4 levels deep.
   Dismissing the launcher clears the stack (section 3.3).
7. **One event model.** Everything that reaches a view is an event:
   query, selection, setting, and the view's own messages from actions,
   timers, `notify` and finished tasks. Everything a view wants leaves
   in the result: a tree, effects (one-shot requests about its own
   surface) and subscriptions (standing wishes such as a timer).
8. **Capabilities stay; effects are only about the host's own UI.**
   Capability imports keep their manifest grants and their checks.
   Effects such as `dismiss` or `open-view` touch only the gadget's own
   surface and are bounded by a user-stamp rule (sections 6.6, 8).
9. **Application-level async.** Code that waits runs in a task:
   `Cmd::run(key, async { .. })` when its result lands in a capability,
   `Cmd::task(key, async { .. })` plus `update` when it changes state.
   It awaits capabilities such as `http::fetch_async`. Underneath, a
   request starts through an import that returns at once; its
   completion comes back as an event that a small executor in the SDK
   (about 200 lines) turns into the resumed `await`. No export is async
   and no trait method is an `async fn`. Local capabilities, SQL
   included, stay synchronous (section 7).
10. **Speed is not the problem, size is.** Measured on the shipped engine
    (Winch): about 2.1 us per KB of strings to lift a tree; with seven
    properties per node a 220-node update costs 0.36 ms, a 1 100-node
    update 1.82 ms. Keep one update under about 1 000 nodes and 100 KB
    as a guideline (section 6.10).
11. **Windowing is done by the SDK and the host.** The author writes a
    plain list over the model. The host says with every call which rows
    it shows; the SDK builds only those. The bounds on what crosses are
    enforced, not documented: the inline budget, a window cap, the
    host's refusal caps and the guest bounds (section 6.9).
12. **Trust is structural.** One validator in the model crate runs in the
    host and in the author's tests; the host alone draws the search
    field, the frame and the footer; gadget messages carry the gadget's
    name; session ids carry no authority; actions resolve against the
    tree the user saw, with a dwell rule against swapped content; images
    travel by reference; gadgets get semantic events, never keys. Guest
    bounds (time through an epoch deadline, which the U0 spike showed to
    work under Winch, memory, data) are in place before any gadget draws
    UI (section 9).
13. **Evolution: 0.x until the first promise, then additive only.** Two
    packages, `torchsnap:host` (services) and `torchsnap:gadget` (model
    and exports), both at 0.x minors until the third-party readiness
    step, rebuilt in lockstep with the bundled gadgets. From that step
    on, a major only grows. What will grow is open by design, so adding
    an option never changes an existing type (section 10).
14. **One interface for all gadgets.** Native gadgets implement the same
    `View` trait from the same crate through a core `ViewHost`. Moving
    native gadgets to WASM is not designed; section 15 says what stays
    open for it.
15. **Steps.** Eight UI steps (U0 to U7, a spike first) and six steps for
    the rest of the gadget API (R1 to R6). The decided order puts the
    gadget API rebuild and the migration of every gadget early, so views
    are built once on the final shape; the first view arrives at step 10
    of 13 (section 14.1, O3).
16. **Section 16** lists every decision in one line each. Nothing waits
    for the maintainer; the technical points left open belong to the
    steps that meet them (16.2).

## 2. Binding constraints and principles

### 2.1 Constraints from the maintainer

| Constraint | Source in `decisions.md` |
|---|---|
| The best long-term solution; a complete restructuring is welcome; effort and closeness to the lost Tauri views are no criteria | 2026-11-19 evening |
| Third-party gadgets with their own UI are a goal | 22:41 |
| Older gadgets should keep running as the interface grows; welcome, but not at the cost of the UI focus | 22:41 |
| Generic components; no `emoji-grid`, a grid whose cells get content | 22:56 |
| The speed of the WASM boundary for interactive input needs evidence | 22:56 |
| One coherent gadget API; no special `answer`; show the `View` trait | 22:56 |
| All gadgets on one interface; long term no native gadgets, or as few as possible | 22:56 |
| The gadget API is rebuilt step by step, no scope creep; the plan goes into todos | 22:59, confirmed 23:06 |
| Moving native gadgets to WASM is not designed now; the UI must not make it impossible | 23:05 |
| Windowing of large collections is not author work; the SDK and the host do it | 23:08, 23:12 |
| Application-level async is the main option | 23:11, 23:16 |
| Nothing is implemented before the open questions are cleared | 22:56 |
| Launcher only for now: no panels, no gadget views in Settings | 2026-11-20 01:04, 01:16 |
| No title or placeholder in the manifest; the view's first tree shows what it wants | 00:51, 01:07 |
| No gadget chip and no marker | 01:16, 01:28 |
| Guest bounds before any gadget-drawn UI | 01:16 |
| If not too complex, rebuild the gadget API and the gadgets early, maybe before the UI | 01:29 |

### 2.2 Principles

1. **Host behaviour, gadget content.** The host owns interaction state;
   the gadget says what to show and what each action does.
2. **Generic kinds only.** A node kind exists when it carries host
   behaviour (selection, lazy content, actions) or host-drawn content a
   composition cannot give (formatted time, virtualised text, decoded
   images). Use cases are SDK helpers.
3. **Intent, not pixels.** Sizes are steps and classes the host maps.
4. **Keyboard complete per surface** (ADR 0038). Anything that acts
   hangs off a selection stop: an item, an inline view, a collection's
   empty state.
5. **Small trees.** Records for repeated things, windows for long
   collections.
6. **One interface.** Every gadget builds the same tree with the same
   builders through the same traits.
7. **Decide synchronously, wait in tasks.** Functions the host calls
   answer now; waiting happens in a task.
8. **Nothing that will grow is a closed WIT type.**

## 3. Surfaces

### 3.1 What a surface is, and where gadget UI appears

A surface is a place on screen where the host draws a gadget's tree:
today the launcher's content area, later perhaps a panel window of its
own. The gadget never draws it itself and never learns its pixel size.
For now there is one window with gadget UI, the launcher, and two
places in it:

| Place | Where | Query field | Opened by | Step |
|---|---|---|---|---|
| Inline view | a block above the merged result list, not part of it | the launcher's | `search` returns an `inline` beside its rows | U3 |
| Launcher view | the launcher's content area, in place of the result list | the launcher's | a view prefix, an `open-view` effect from a result's action, a shortcut or another view | U4 |

The inline view is not a session: it has no model, no events and no
messages of its own; its actions run like a result's actions. A launcher
view is a session (section 6). While the launcher is the only surface,
every view is a launcher view and says nothing about where it may
appear; the WIT carries no surface field (10.5 says how one is added
later). Panels and forms are a later option (3.4). Settings pages stay
data that the host draws from the manifest (ADR 0015); they show no
gadget views.

**Names and prefixes come from code.** A view declares its name and an
optional prefix as constants on its `View` impl (11.4); a gadget
declares the prefixes behind which its `search` answers as
`Gadget::PREFIXES` (11.3). The SDK's `define_gadget!` (11.7) reports
the gadget's prefixes through `gadget-events.describe` (from R3) and
its views through `ui.describe` (from U4). The host calls both once,
right after `enable` succeeds and before the gadget takes part in any
query, and keeps the answers until the gadget is disabled. So the host
knows every prefix before it routes a query to the gadget, and no
manifest entry has to agree with the code. Whether the host records
frecency for a view's items comes from the same place, the constant
`View::RECORD_FRECENCY`:

```rust
impl View for CalcView {
    const NAME: &'static str = "calc";
    /// Typing `=` opens this view; the host routes it without calling `search`.
    const PREFIX: Option<&'static str> = Some("=");
    // ...
}
```

The manifest keeps no `[views]` table: no title, no placeholder, no
prefix for a view. Until the first tree arrives the content area shows
the host's empty frame, and after 150 ms the host's busy indicator
(Q7); the view's first tree shows what the view wants, such as a hint
for an empty query. A search prefix keeps today's behaviour (`search`
with `matched-prefix`). Search prefixes live in the manifest's
`[gadget] prefixes` today; the gadgets move them into `PREFIXES` in R3,
and R6 removes the field.

**Prefix rules.** The host checks both answers before the gadget takes
part in any query. A failed check fails the enable, with the reason in
Settings under the gadget's switch, as a failed `enable` shows today:

- A prefix, search or view, is 1 to 8 characters and at most 16 bytes
  after the cleaning of 9.3, not blank, and its first or last character
  is neither a letter nor a digit, so plain typing such as `g` or `pass`
  never routes to a gadget. Today's prefixes `=`, `:`, `!` and `tpl:`
  pass, as does `parcel ` (12.4).
- Within one gadget every prefix is used once, by a view or by
  `PREFIXES`, and every view `NAME` is non-empty and used once.
- A gadget outside `RW/gadgets/bundled.toml` may not hold a prefix that
  starts with a bundled gadget's prefix (`:s` under `:`).

Between gadgets the longest prefix wins, as today
(`find_prefix_match`, `CORE/gadget_host.rs:1781-1801`). Two gadgets
with the same prefix: a bundled one wins, else the one enabled first;
the other still enables and loses only that prefix; its views stay
reachable through actions. Each gadget's Settings page lists the
prefixes it holds, drawn by the host, and shows such a conflict there:
search prefixes from R3, view prefixes from U4.

What the manifest still says about UI is one permission:

```toml
[permissions]
inline-view = true   # may show an inline view above the results; a line in the install review
```

### 3.2 The inline view

A gadget's search response carries its rows and, optionally, one inline
view (11.3):

- **Content.** Display nodes only: the content leaves of 4.2 and
  `stack`, `divider`, `spacer`. No collection, no `detail`, no input,
  no action inside the content. `image`, `markdown` and `code` come with
  U5; before it the validator refuses an inline that holds one. The type
  `ui::Content` (`Node<Never>`) refuses actions at compile time; the
  validator refuses them at run time.
- **Title.** Required. It is the inline's accessible name, what the
  control channel reads, and what the footer and VoiceOver name when it
  is selected.
- **Actions.** The six action slots, as on a row; the entry store
  resolves them as today (`CORE/entry_store.rs:67-72`), and the gadget
  receives the slot's message like a row's.
- **Frame and height.** The host draws it in a frame of its own above
  the list. Its height comes from its content, 56 to 140 points, clipped
  beyond, with `ui::validate` warning above 140 [components 3.4]. The
  value layout of `ui::content::value` is 84 points (Q4). The result
  list takes the rest of the 448-point room in whole rows, at least one.
- **Which one is shown.** At most one per result list. Each inline
  carries a score on the documented range 0 to 1 000 (first value;
  larger values count as 1 000); the highest wins. A tie goes to a
  gadget listed in `RW/gadgets/bundled.toml`, then by gadget id, as
  `cmp_sort_key` orders rows (`CORE/commands/types.rs:353-360`); so a
  gadget from outside the bundle cannot take the calculator's slot by
  sending 1 000 or by an id that sorts first. Only gadgets holding the
  `inline-view` permission may send one; an inline from any other
  gadget is dropped with a warn record. Rows keep their scores and
  their merge as today.
- **Keyboard.** When present, it is the first stop: on each new query
  the selection starts on it, Enter runs its primary action, Down moves
  to the first row, Up from the first row moves back to it, the slot
  keys act on it while it is selected, and the footer shows its slot
  labels.
- **A refresh** (`refresh-search`, R3) that changes the shown inline,
  its owner, key, title, content or slot messages, takes the dwell of
  9.6 like a changed row: an Enter within 400 ms of the change is
  dropped and the footer says "Changed, press again".
- **A tree the host refuses or cannot draw** (a structural error, 9.2,
  or a required node of a newer vocabulary, 5.4) is not shown: the
  footer line names the gadget and the reason, rate-limited like
  `show-message` (9.4), and a `gadget.ui` record is written; the rows
  of that response still show (Q32).

The same block, `ui::inline(..)`, may stand above a view's collection,
where its actions carry the view's messages (4.4). That is how the
calculator view keeps Enter on the current result.

This removes `custom-ui`, `inline-ui`, `view-response` and the rule that
the inline slot goes to the first gadget to finish
(`CORE/gadget_host.rs:1362-1394`).

What crosses the WIT for `2+2` typed without a prefix (the search
response of section 13, in the dump form of section 5.6; messages
shortened):

```text
search-response {
  results: none,
  inline: some(tree:
    ts.inline key="result" title="4" score=1000
              primary=("Copy to Clipboard", "{\"Copy\":{..}}")
              secondary=("Open in Calculator", "{\"OpenCalculator\":\"2+2\"}")
              copy=(none, "{\"Copy\":{..}}")
      ts.stack(vertical)
        ts.text(display) "4"
        ts.text(caption, muted) "2+2"),
}
```

### 3.3 When and how a session opens, and the view stack

| Path | What decides | Activation mode the host records |
|---|---|---|
| a query matches a view prefix | the prefixes from `ui.describe` (3.1), longest match, no gadget code | prefix |
| `open-view` from a result's or the inline's action | the gadget, answering the action | action |
| `open-view` from a shortcut | the gadget, answering its global shortcut | shortcut |
| `open-view` from a view's `update` | the gadget, while the user stamp is current (6.6) | from a view |
| `open-view` of a view that has a prefix, from any of the three above | the gadget, as above | prefix |

The prefix path, typing `=2+2` [runtime 4.3]:

1. The launcher's text handler asks core `route("=")`; core answers
   (calculator, `calc`) from the prefixes read at enable and the
   enabled flags.
2. The port mints a session id, the content area shows the host's empty
   frame, and `ui.open(session, { view: "calc", query: "" })` is queued
   on the gadget's lane.
3. The first tree replaces the empty frame.
4. Each keystroke behind `=` is a `query-changed` event; `search` is not
   called while a view is routed.
5. Deleting the `=`, or typing on until another view's longer prefix
   matches, closes the session; the launcher goes on with the new route
   or a plain search.

The action path (Enter on "Clipboard History"): the action returns
`open-view({ view: "history" })`; the launcher keeps
the result list with its query as the stack's first level (the return
point of todo `01KMPDCMJ1W94GTCNK8VWN8T4S`), clears the field and opens
the session. Escape on an empty query closes the view and restores the
result list and its query.

Any `open-view` of a view that has a prefix, whether from an action, a
shortcut or another view, writes the prefix and the requested query
into the field, `=2+2`, exactly as if the user had typed it (Q5). From
then on the view is a typed prefix view: its activation is prefix,
deleting the prefix closes it, and Escape clears the text after the
prefix, then removes the prefix (9.9). The view stack is cleared and no
return point is kept. (The Tauri build cleared the field instead,
`src/launcher/Launcher.tsx:706-712` on `main`.)

The shortcut path (Cmd+Shift+V with the launcher hidden): the shortcut
returns the same `open-view`; the host shows the launcher on that
session; Escape on an empty query dismisses. A shortcut that opens a
prefix view shows the launcher with the prefix in the field, as above.

**The view stack** (Q39). A view may open another view of its gadget
(`open-view` from its `update`):

- The launcher remembers the current view as a stack level: its request
  (view and argument), the field's text, prefix included, and the
  selected key. It closes that session and opens the new view with the
  request's query, or an empty field.
- Escape on an empty query closes the top view and goes back one level:
  the host opens the remembered view again with its request and puts
  its text back into the field. The previous view is rebuilt, not kept:
  its in-memory model is gone, and its `open` runs again with the
  remembered request and query, so a view must be cheap to reopen. No
  hidden session runs for a view the user cannot see, and a gadget has
  one launcher session at a time.
- The rebuilt view's first tree selects the remembered key if it
  contains it; otherwise the selection follows 4.7 (the inline, else
  `initial`, else the first item) and the key is forgotten. Input from
  the user before that first tree arrives cancels the remembered key.
  So the user sees the same query and, where it still exists, the same
  selection; anything else the model held (a loaded detail, a scroll
  position inside a detail) starts fresh.
- A rebuild is not a user action: its `open` carries no stamp, and the
  host drops every UI effect it returns, `close` included; only
  `show-message` and tasks pass (6.5). An `Err` from it goes on where
  Escape on that view would lead, one more level back or, at the bottom
  of the stack, that level's own Escape, with the error in the footer
  line under the gadget's name; a view that fails to reopen cannot trap
  the user.
- At most 4 view levels above the result list (first value); opening a
  view on a full stack replaces the top one.
- Dismissing the launcher clears the stack; the launcher reopens on the
  plain result list (Q8).
- The level a stack starts from keeps its own Escape: a typed prefix
  view at the bottom removes its prefix, an action-opened view returns
  to the result list, a shortcut-opened view dismisses (9.9).
- The `close` effect does what Escape on an empty query does at that
  level, through the same `escape_outcome` (9.9): back one level where
  a level lies below, the result list included; the prefix removed at a
  prefix view at the bottom; a dismiss at a shortcut-opened view at the
  bottom. Going back
  one level needs no stamp; a `close` that resolves to a dismiss or to
  removing the prefix needs the stamp a `dismiss` needs (6.5).

Limits: one launcher session per gadget at a time; at most 8 sessions
per gadget, counting sessions still closing (9.2).

### 3.4 Later option: panels and forms

Not in the step sequence. A panel would be a window of its own that
stays when the launcher hides, opened only by a user action and drawn
with host chrome; forms (fields with host-held drafts, a submit) would
come with it, since the launcher's one text field is the query. That
step decides how a view states where it may appear, for example a list
that shows in the launcher and also as a pinned panel (10.5 says how
that is added without a break). What it would add besides:
`input-changed` and `visibility-changed` events, a `set-input` effect,
the `form` node with its field records, timers held while a panel is
hidden, `WindowId` carrying data
(`RW/crates/torchsnap-app/src/shell/spec.rs:16-23`,
`shell/registry.rs:62-84`) and the install review line for windows. The
parts describe it in full [runtime 4, components 3, trust 4]; the
questions that hung on it (Q22's forms, Q28, Q29, Q40) are moot until
then.

## 4. The component vocabulary

All from [components 3], with the changes of `merge-notes.md` (the
`card` node is gone, image sources and alt text follow trust, 4.2) and
of the revision pass: the inline view replaces the card item (4.4),
`status` is new (4.2, Q23), and the `form` node waits for panels (3.4).

### 4.1 Layout

| Kind | Purpose | Children | Host state | Maps to |
|---|---|---|---|---|
| `stack` | row or column with `axis`, `gap` step, cross `align` | any | none | `div().flex()` |
| `split` | two panes side by side, `share` for the first (`third`, `two-fifths`, `half`) | exactly 2 | none | new `SplitPane` |
| `scroll` | vertical scroll region, a fill node | exactly 1 | offset; key required | `ScrollView` |
| `group` | titled, bordered group of rows | 1 or more; an empty group is dropped as a repair | none | `Section` (`UI/layout/section.rs:18-76`) |
| `divider` | hairline | 0 | none | 1-point div |
| `spacer` | takes the free main-axis room | 0 | none | `flex_grow` |

`gap` is `none`, `small`, `medium`, `large`: 0, 4, 8, 16 points
(`Metrics::space`, `UI/theme/metrics.rs:58`). `align` is `start`,
`center`, `end`, `stretch`.

### 4.2 Content leaves

| Kind | Fields | Maps to |
|---|---|---|
| `text` | `content`, `style` (`body`, `caption`, `title`, `display`, `mono`), `tone`, `highlights` (UTF-16 offsets), `max-lines` | `StyledText`, `line_clamp` |
| `markdown` | source in the `torchsnap-ui` subset, no images, no HTML; links opened by the host through the gate (9.6) | `MarkdownView` |
| `code` | `text`, `wrap`; a fill node that scrolls itself and draws only visible lines | new `CodeView` over `VirtualList::variable` |
| `icon` | icon reference, `tone`, size `small` (16) or `regular` (20) | `Icon` |
| `image` | `source` (`file`, `asset`, `key`), `alt` (`text(..)` or `decorative`), `fit` (`contain`, `cover`) | new box-fit decode, `img()` on decoded images only |
| `badge` | `text`, `tone` | `Badge` |
| `facts` | list of label and value (`text` or `time`), `tone` | `StatRow` rows |
| `progress` | `fraction` (none is indeterminate), `label` (required) | `ProgressBar` |
| `time` | Unix seconds, `style` (`relative`, `date`, `date-time`); relative times kept current once a minute (Q14) | new `TimeLabel` |
| `empty` | `title`, `description`, `icon`; no action | new `EmptyState` |
| `status` | `text`; at most one per view tree; drawn as a caption line where it stands; the host announces it politely when its text changes (9.10, Q23) | caption `StyledText` plus the announcer |

Tones are `normal`, `muted`, `accent`, `success`, `warning`, `danger`;
no colours, fonts or pixel sizes (Q20). `display` is a new text size for
one prominent value (proposed 28/36), allowed anywhere except inside a
collection item.

### 4.3 The collection, its items and the grid

The one list on a surface the user moves through. Its items are records,
not subtrees, so the host knows each item's height without laying it
out.

```text
collection
  label        accessible name (required)
  layout       rows { size: single | double | triple } | grid { size: small | medium | large, aspect: square | landscape | portrait }
  sections     the section table: per section its title, first item index and item count;
               always sent whole, outside the window; one untitled section is a flat list
  window       total, offset, selected-index, all counted in items (filled by the SDK, 6.9)
  empty        empty state, with an optional labelled primary action (a selection stop)
  initial      key selected when the surface opens or the query changes
  filter       gadget | matcher (the model crate's matcher, run by the host or the SDK, 6.9)
  loading      the host shows progress and keeps the old items

item
  key (unique in the collection), title (required), subtitle?, icon?, keywords,
  title-highlights, subtitle-highlights, the six action slots
  rows layout:  accessories (up to 3 of text, time, badge, icon)
  grid layout:  cell content: icon | image | a small subtree of content leaves;
                without cell content the cell shows the item's icon
```

- **Rows.** An item is a `ListRow` (56 points, `UI/list/list_row.rs:40`)
  plus a right-aligned accessory slot. No custom row content: a row with
  a free subtree would have no known height and no filter text. A list
  may choose one taller row height for all its rows (D5, decided; 6.9):
  `single` 56 points, a title and one subtitle line, the default;
  `double` 76, a title and two lines; `triple` 96, a title and three.
  Different heights within one list come only if a gadget needs them;
  rows are never measured.
- **Grid** (D2, decided as proposed). One cell box for the whole grid
  from `size` and `aspect`. Minimum cell widths: `small` 64, `medium`
  120, `large` 200 points. The host fits as many columns as the width
  allows, 1 to 12; at the launcher's 656 usable points `small` gives 10
  columns, the old picker's 10. Cell content is an icon (an emoji is an
  icon, `entry-icon.emoji`, `WIT:689`), an image or a subtree of content
  leaves clipped to the box; the size class scales an icon. A caption
  line under the grid shows the selected cell's title and subtitle with
  highlights. Up and Down move one cell row and keep the column; Left
  and Right move one cell while the grid has more than one column. Every
  section starts a new cell row.
- **Sections.** Header rows of a fixed height (proposed 28 points). The
  host derives every header row, and in a grid every cell row, from the
  section table, so a page is a sum of known heights also for rows it
  does not hold.
- **Filtering** (Q11, both variants stay). Either the gadget filters:
  it reads `Event::Query` in `update` and builds the list it wants. Or
  it calls `.filter_matcher()` and builds the whole list: the model
  crate's matcher (`nucleo-matcher`, pinned to core's version,
  `RW/crates/torchsnap-core/Cargo.toml:36`, so host and SDK rank alike)
  matches title, subtitle and `keywords`, computes highlights, orders by
  score inside each section and shows its own "No matches". It runs in
  the host when the whole list went inline, and in the SDK before it
  windows otherwise (6.9), so no list size changes what the author or
  the user sees. Gadget highlights on such a collection are dropped as a
  repair. The matcher is reachable in the SDK only through
  `.filter_matcher()` (L6, 6.9); both variants and the bounds on what
  crosses are in 6.9. In a Winch guest one keystroke over 2 000 ASCII
  items costs 0.7 to 1.0 ms and over 10 000 costs 3.5 to 5.3 ms; with
  non-ASCII words in 1 of 5 items, 2 000 take 8 to 9 ms and 10 000 take
  40 to 45 ms. That runs on the gadget lane, off the UI thread, with
  keystrokes coalesced; it is accepted and revisited when a gadget hits
  it (6.9).

An emoji grid is `grid(small, square)` whose items carry emoji icons; a
photo picker is `grid(large, landscape)` with image cells; a colour
palette is `grid(small)` with leaf cells. The clipboard history is a
rows list with a detail pane.

### 4.4 Behaviour nodes

| Kind | What the host does | Children |
|---|---|---|
| `collection` | 4.3 | none; items are records |
| `inline` | a selection stop with the six action slots and a required `title`, drawn in a frame of its own; its height comes from its content (3.2) | display nodes only (`ui::Content`) |
| `detail` | shows the detail tree for the collection's selection: only while the selected key equals the tree's `for` key, else a host loading placeholder; replaced by the collection's empty state when the collection is empty | the detail tree |

**The inline in a view** (L1). The node that `search` returns as its
inline view may also stand in a view, before the collection. There it
is the first stop: the selection starts on it when the view opens and
on each new query, Enter runs its primary action, Down moves into the
collection and Up from the first item moves back. Its actions carry the
view's messages. It is not a collection item, takes no part in the
window arithmetic (6.9), and takes its height from its content, 56 to
140 points. The calculator's current result is an inline above the
history list; its error is an inline with error content and no
actions, still a stop and spoken (it is how a blind user hears "Error:
unexpected end"). One builder in the calculator, `result_inline`, makes
the inline for the search response and for the view (12.1). Plain
display nodes above a collection stay possible as well; they are not a
stop (Q13).

**Detail.** The pane's content comes from the view's model: the view
subscribes to the selection, gets `Selected` once it rests, loads the
detail and renders `ui::detail(key, tree)`. The `for` key keeps the host
from showing one item's detail under another. There is no separate
detail call.

### 4.5 Where each node may appear

| Tree | Collections | `inline` | `detail` |
|---|---|---|---|
| Inline view from `search` | none | the root | no |
| Launcher view | at most 1 | at most 1, before the collection in tree order | at most 1, needs the collection, in a `split` |
| Detail tree, inline content | none | no | no |

The collection's ancestors are only vertical stacks and at most one
`split`, of which it is the first child; never `scroll` or `group`. The
inline's ancestors are only vertical stacks.

There is no cap on what stands above a collection (Q13): the gadget
composes host components as it wants, and the host does not reserve
room for the list. The launcher's content room is at most 8 rows of 56
points, 448 points (`LA/mod.rs:94-96`, `:781-808`; Q9 keeps it), less on
a small work area. Without a `split` the room scrolls as one: a tall
header scrolls out of view as the user moves down the list, and the
host keeps the selected stop visible while the user moves through it.
With a `split`, the list pane scrolls on its own, content above the
`split` takes its natural height, and the surface takes the whole room
from the first render. A document (no collection) takes the whole room
and scrolls.

### 4.6 Left out on purpose

- Free buttons and free links: unreachable by keyboard while focus stays
  in the query field. Markdown links are clickable and host-opened.
- Tabs and a filter control beside the query (later, Q12).
- Forms and input fields: they come with panels, if ever (3.4).
- Colours, fonts, pixel sizes, padding, absolute positioning, z-order,
  overlays, modals a gadget opens, key caps in content.
- Custom drawing, charts, animation: design C stays out.
- Tables with columns (a third collection layout later), nested
  collections, collections in a detail, custom row content.

### 4.7 Keys and identity

- Item keys are required and unique in their collection; the inline's
  key differs from every item key, since both name a selection stop;
  every key is unique among its siblings; `scroll` needs a key. Keys are
  compared after the text cleaning of 9.3 and must be 1 to 128 bytes
  then ("printable" means non-empty after cleaning; ZWJ, VS16 and emoji
  tag sequences are allowed, so an emoji can be a key). A key that is
  empty or too long after cleaning drops its node, as a duplicate key
  does.
- Host state (selection, loaded window, scroll offsets, detail) is found
  by key, never by position, so an unkeyed ancestor that comes or goes
  drops nothing.
- The validator gives every node a **path**: its parent's path plus its
  key, or plus its child index when it has none. Action tables, focus
  and accessibility ids address nodes by path [trust 2.3].
- GPUI ids: a keyed node gets `ElementId::Name(key)`; unkeyed layout
  nodes get no id; host-internal sub-ids use `NamedChild`, so no gadget
  key can alias them (`GPUI/_accessibility.rs:39-56`).
- Selection follows its key across trees; a gone key clamps by index. On
  a new query or on open: the inline when there is one, else `initial`,
  else the first item.
- Data problems are repaired and logged, never refused: a duplicate key
  drops the later item, out-of-range highlights are dropped, a
  non-finite fraction is clamped [components 9.2], an empty `group` is
  dropped, children over the cap of 9.2 are cut with a "... N more" row.
  Refusal is kept for what only code gets wrong (placement, `split`
  arity, missing labels, `scroll` without a key).

## 5. The tree and its wire format

### 5.1 Two shapes of one tree

| Where | Shape | Why |
|---|---|---|
| Author code, SDK, core, renderer | typed Rust: `ui::Node<M>`, `Kind<M>`, records, from the model crate `torchsnap-gadget-ui` | compile-time checks, exhaustive mapping in the renderer |
| The WIT | a flat node table: kind as a name, properties as an open list, children as indices | WIT has no recursive types; kinds and properties must grow without breaking built gadgets |

The model crate lives in `gadgets/gadget-ui/`, depends only on `serde`,
`unicode-segmentation` and `nucleo-matcher` (pinned to core's version,
`RW/crates/torchsnap-core/Cargo.toml:36`, as
`RW/gadgets/emoji-picker/Cargo.toml:14-17` already does, so host and
SDK rank alike), holds the tree, the builders, the matcher filtering of
4.3 (reachable only through `.filter_matcher()`, 6.9), one
`Actions`/`Action`/`Slot` (replacing core's duplicate
`commands::types::{Action, EntryActions, Slot}`,
`CORE/commands/types.rs:75-215`), a hand-written `Icon`, the validator
and the window slicer. The SDK re-exports it; core takes it by path
across workspaces (cargo accepts this: the U0 spike built a stub crate
as a path dependency of core and of the SDK, for the host and for
`wasm32-wasip2`, `plans/rw-u0spike-findings.md` "The model crate"; the
precedent is `src-tauri` taking core, ADR 0033) [components 11.1]. It
grows with the steps: U1 creates it with what results and effects need
(11.2), U3 adds the tree, its builders and the validator, U4 the view
types, U5 windowing.

### 5.2 Why open and not a closed variant

A WIT variant needs the same cases in the same order and a record the
same fields (`wasmtime-49.0.5/src/runtime/component/func/typed.rs:2209-2350`),
and every export type is checked exactly, so a new kind or a new
property on a typed kind record breaks every built gadget
[evolution 1.1, 1.2]. The options [evolution 4.1]:

| Shape | Old gadget on a newer host | New gadget on an older host | Checking | Cost per vocabulary release |
|---|---|---|---|---|
| closed variant, one record per kind (components 11.2) | breaks without an adapter | refused | link time, generated | a major and an adapter |
| typed 1.0 set plus an `extension` case | runs | the extension degrades | link time for the 1.0 set | none for new kinds; a new property on a typed kind is still a major |
| open: kind name plus property list | runs | degrades per node (5.4) | vocabulary file and conformance test | none |

Decision: the open shape for the tree. Kinds and properties both grow,
and only the open shape lets a property be added without a major. The
perf bench measured this shape with properties as name and value strings
(`perf-report.md`, Method: `props: list<prop>`), with the kind as an
enum; string kinds are not measured (section 17).

Events, effects and subscriptions are small sets with structured
payloads. They are typed for the 1.0 cases and end in an
`extension(extension)` case carrying a kind name and a property list;
records that may grow end in `props: list<prop>` (evolution's open-record
rule). A new event or effect kind after 1.0 is an extension kind, never
a new typed case [api 6].

### 5.3 Wire format

```wit
interface tree {
  /// Frozen at 1.0. Growth goes into `props`.
  record node {
    /// A name in the host's vocabulary: "ts.stack", "ts.text", "ts.collection", ...
    kind: string,
    /// Identity among siblings (4.7).
    key: option<string>,
    props: list<prop>,
    /// Indices into `tree.nodes`.
    children: list<u32>,
  }

  record prop { name: string, value: value }

  /// Frozen at 1.0, so it carries what the model needs.
  variant value {
    text(string),
    int(s64),
    float(f64),
    flag(bool),
    /// Slots that hold nodes: accessories, a grid cell, a fallback.
    nodes(list<u32>),
    texts(list<string>),
    /// Highlight positions.
    ints(list<s64>),
    floats(list<f64>),
    /// Binary payloads only.
    data(list<u8>),
  }

  record tree {
    /// Always 0.
    root: u32,
    nodes: list<node>,
    /// Tree-level properties, such as `loading`.
    props: list<prop>,
  }

  /// Image bytes, sent once per session under a key (9.7).
  record image-bytes { key: string, bytes: list<u8> }
}
```

Wire rules, checked in one pass before anything else; a violation
refuses the whole table [evolution 4.2]:

- the root is index 0;
- every node index is referenced at most once across all `children` and
  all `nodes`-valued properties;
- every reference points to a higher index than its referrer.

These make the table a forest by construction and bound expansion (with
shared indices, 31 nodes at depth 30 would expand to 2^30). The host
then walks from the root once to get depth, depth-first order (focus and
reading order) and orphans, which it refuses [trust 2.6].

How the typed model maps: each kind is a node; a record field is a
property (`title: text`, `score: int`, `title-highlights: ints`); an
item's slots are properties (`action.primary.label: text`,
`action.primary.command: text`), so a new slot is a new property name,
not a WIT field [evolution 5.1]; an item is a `ts.item` node under its
collection, or under a `ts.results` root in a search response (13);
accessories and grid cells are `nodes` properties pointing at subtrees;
section headers are `ts.section` nodes in the collection's index space;
an inline is a `ts.inline` node with its title, score and slots as
properties and its content as children. The property names come from
the vocabulary file; this document does not fix them.

### 5.4 Degradation, `level` and the vocabulary file

- **Properties.** The host ignores an unknown property and logs it to the
  gadget's console; a known property with a wrong value type is dropped
  with a diagnostic; a missing required property makes the node invalid.
  Each property is classed `decorative` or `must-understand`; the SDK
  builder of a must-understand property also emits `requires-ui: int`
  with that property's level, so an older host treats the node as
  unresolved instead of drawing it without its guard.
- **Kinds.** A node is usable when its kind is known, its properties are
  valid and its `requires-ui` is at most the host's level. An unusable
  node takes its `fallback` (a `nodes` property with one index), else is
  `Failed` when it carries `required: flag(true)`, else is dropped. A
  `Failed` child makes its parent unresolved.
- **A view the host cannot draw** (Q32) is refused, never shown in part
  or replaced by rows. Where it is known at load, the gadget is
  refused with the reason in Settings under its switch: a `level` above
  the host's (below). At run time, a tree whose root is unresolved puts its
  session into the host's error state, with the gadget's name and the
  reason in the footer line; an inline view's unresolved tree is not
  shown, and the footer line names the gadget and the reason (3.2).
  Every such case writes a `gadget.ui` record.
- **Effects** in an extension are validated as a list before any runs; an
  unknown kind aborts the list unless it carries `optional: flag(true)`.
- **`level`.** A manifest field, the minimum vocabulary level the gadget
  needs, author-declared and stamped by the build tool only when absent.
  The host supports levels `1..=M` and refuses a higher one with the
  ADR 0026 wording. At 1.0 everything is level 1, so no gadget sends a
  fallback yet; the host's handling of `fallback`, `requires-ui` and
  `required` exists from 1.0 because an older host must know it.
- **The vocabulary file**, machine-readable beside the WIT, lists every
  kind, property, effect and event with type, default, class, `since`
  level and fallback. SDK builders and the host's decoder are generated
  from it or checked against it by a test; a conformance test encodes a
  tree from every builder and decodes it on the host with zero
  diagnostics. This replaces the link-time check a closed variant gave.

### 5.5 Building and checking a tree in Rust

```rust
use torchsnap_gadget_sdk::prelude::*;   // brings `ui` and the view types

let node: ui::Node<Msg> = ui::vstack()
    .gap(ui::Gap::Small)
    .child(ui::text("Today").title())
    .child(ui::text("3 parcels on the way").caption().muted())
    .when_some(error, |stack, message| stack.child(ui::badge(message).danger().key("error")))
    .into();
```

- `ui::validate(&node)` for a view's tree, and `ui::validate_inline(&inline)`
  for a search response's inline, return the structural
  errors, repairs and warnings, with the host's caps (9.2).
- `ui::dump(&node)` writes an indented text form with keys and derived
  ids for snapshot tests.
- `ui::fit(&node, room)` reports what the layout rules would cut at a
  room height.

### 5.6 The calculator's inline view on the wire

The inline of 3.2, as the SDK encodes it (property names illustrative,
the messages shortened):

```text
nodes[0] { kind: "ts.inline", key: "result",
           props: [("title", text "4"), ("score", int 1000),
                   ("action.primary.label", text "Copy to Clipboard"), ("action.primary.command", text "{\"Copy\":{..}}"),
                   ("action.secondary.label", text "Open in Calculator"), ("action.secondary.command", text "{\"OpenCalculator\":\"2+2\"}"),
                   ("action.copy.command", text "{\"Copy\":{..}}")],
           children: [1] }
nodes[1] { kind: "ts.stack", props: [("axis", text "vertical")], children: [2, 3] }
nodes[2] { kind: "ts.text",  props: [("content", text "4"), ("style", text "display")] }
nodes[3] { kind: "ts.text",  props: [("content", text "2+2"), ("style", text "caption"), ("tone", text "muted")] }
```

## 6. The runtime protocol

### 6.1 Model, update, view

Inside a session the shape is The Elm Architecture [runtime 3.2]:

- `open(context, request) -> (Model, Cmd)` builds the model;
- `update(&mut Model, context, Event) -> Cmd` changes it;
- `view(&Model) -> Node` describes the whole view;
- `subscriptions(&Model) -> Sub` says what the view listens to.

Per guest call the SDK runs the author's `update` once per waiting
event, in order, with a task's message right after the completion that
finished it, then `view` and `subscriptions` once, and returns all
three (7.2). The host gets a complete description per step that it can
validate, cap, diff by key, keep as the last good one and snapshot for
the control channel (`CORE/control/snapshot.rs:18-28` has empty
`inline_view` and `gadget_view` fields waiting). Only events and a few
numbers go into the guest: passing a 1 100-node tree into the guest
costs 0.59 ms, the costlier direction, so the protocol never hands the
model or the tree back [perf, conclusion 8].

### 6.2 Who owns which state

| State | Owner | The gadget learns of it by | The gadget changes it by |
|---|---|---|---|
| Model | gadget | it is its own | `update` |
| Query text and caret | host | `Query` | `set-query`, under the stamp rule (Q6) |
| Selection (an item or the inline) | host, by key | `Selected`, if subscribed | `select`, under the stamp rule |
| Which rows are shown | host | never; the SDK reads it (6.9) | not at all |
| The view stack | host (3.3) | `open` of the view it goes back to | `open-view`, `close` |
| Scroll, focus, hover | host | not at all | not at all |
| Tasks (futures) | gadget, in the SDK executor (native views: core's runtime, 11.8) | their messages | `Cmd::task`, `Cmd::run`, `Cmd::cancel` |
| Requests and timers | host | completions, ticks | awaiting, the subscription list |

After the host applied or dropped a `set-query` or `select`, it reports
the resulting state as an unstamped `Query` or `Selected`, so a gadget
never mirrors its own request.

### 6.3 Sessions

- **Ids.** The host mints a `session-id` per gadget: a monotonic counter
  for that gadget, never reused while the process runs, mapped by the
  host to its own global key. The id carries no authority (9.5).
- **Open.** `open` runs on the gadget's lane. The content area shows the
  host's empty frame at once, and the busy indicator after 150 ms
  (6.12); nothing in it is gadget-specific until the first tree. `Err`
  opens nothing and the host shows the text in the footer line with the
  gadget's name (9.4).
- **A refused tree** keeps the last good tree with the host's error
  state; the session stays open; the next call says so with `resend`.
  For a new query the host shows the error state, never the previous
  query's tree.
- **Close.** The host closes a session when its view leaves the screen
  (Escape, dismiss, another view opened on top or the stack going back,
  3.3), when the routed prefix no longer matches, on the `close`
  effect, and when the gadget is disabled, crashes or reloads. Close is
  a notification: the host has already marked the session closed and
  cancelled its requests and timers. The SDK drops the session's tasks,
  then runs `View::close`.
- **Dismiss.** A launcher session does not survive dismissing the
  launcher; the view is gone on reopen (Q8, as today's reset,
  `LA/mod.rs:415-421`).

### 6.4 `update`, events and coalescing

```text
open(session, open-request)             -> result<view-update, string>
update(session, list<event>, host-state) -> result<view-update, string>
close(session)
host-state  { resend, collection: option<collection-state>, props }
view-update { render: option<tree>, images, effects, subscriptions, wake, props }
```

| Event (WIT) | Rust | Sent when | Coalesced |
|---|---|---|---|
| `query-changed(text)` | `Query` | the launcher's text after the prefix changed | yes |
| `selection-changed(key?)` | `Selected` | a subscribed selection came to rest on another stop (an item or the inline) or none; also the first after open and after a tree moved it | yes |
| `action(message)` | `Msg` | the user ran an action slot | no, a barrier |
| `tick(key)` | `Msg` (the timer's message) | a subscribed timer fired | yes, per key |
| `setting-changed(key, value)` | `SettingChanged` | a subscribed setting changed, after the gadget scope saw it | yes, per key |
| `message(text)` | `Msg` | `notify` queued it | no, a barrier, bounded |
| `completed(request)` | none; the SDK resumes the task | a request a task of this session waits on is done | no, a barrier |

Ordering [runtime 6.1]:

- Events of one session reach the gadget in the order they happened.
- A coalescable event replaces a pending one of the same key only when
  that one sits after the last barrier, and it replaces it in place;
  otherwise it is appended. Before each action the gadget sees the newest
  value from before the action and none from after it. (The settings
  dispatcher's rule, replace and move to the back,
  `CORE/settings/coalescing_dispatcher.rs:109-113`, is wrong here.)
- Selection events wait for the selection to rest (a short timer in the
  app, about 50 ms, unverified). Before the app sends an action it
  sends every held-back event of that session first.
- `update` with no events happens when only the host state changed (the
  window moved, 6.9), when a task of another session or of the gadget
  scope woke one of this session's tasks, or when this session's own
  tasks were still ready after the SDK's round bound (`wake`, 7.2).
- A case the host does not honour yet is never sent; an effect it does
  not honour yet is dropped with a warn record.

Out of `update`:

- `render: none` leaves the surface as it is. The SDK hashes the encoded
  tree and returns `none` when it equals the last one it sent; `resend`
  clears that memory after the host refused a tree.
- `subscriptions` is always the complete list; the host diffs it by key
  and takes it also from a result whose tree it refused. The same holds
  for `wake` (7.2), also from a result the host discards because the
  session closed meanwhile.
- Effects apply on their own, except `select` and `set-query`, which
  address a tree and are dropped with a refused tree.

### 6.5 Effects

| Effect | What the host does | Needs a current user stamp |
|---|---|---|
| `dismiss` | hides the launcher | yes, inherited allowed |
| `close` | what Escape on an empty query does at this level (3.3): back one stack level, or at the bottom of the stack the prefix removed or the launcher dismissed | no to go back one level; as `dismiss` when it removes the prefix or dismisses |
| `open-view(request)` | opens another view of this gadget in the launcher, on top of the current one (3.3) | yes, inherited allowed |
| `open-settings` | opens Settings on the gadget's section | yes, direct |
| `show-message(text)` | the footer line with the gadget's name (9.4) | no |
| `set-query(text)` | writes the view's text (prefix kept, caret to the end, routing not re-run) | yes, inherited allowed |
| `select(key)` | moves the selection to an item or the inline | yes, inherited allowed |
| `refresh-search` | gadget scope, from R3: asks this gadget's `search` again for the current query (14.2, R3) | no |
| `report-problem(text)` | gadget scope, from R3: shows the text in Settings under the gadget's switch, like a failed `enable` (Q38) | no |

"Inherited allowed" effects act on what the user is working with; a
stamp inherited through a task's awaits (6.6 rule 2) is enough.
`open-settings` opens another window, so it needs the batch to hold the
user-caused event itself (`query-changed` or `action`), the predicate
`answers_input` of 9.6. `refresh-search` and `report-problem` arrive
with R3, which comes before the first compatibility promise (14.1), so
they are typed cases. U1's `effect` holds the other seven cases and
`extension`.

Where each is honoured, by entry point [api 4.6]; every drop writes a
warn record naming the effect and the entry point. A result's action
is `execute` until R1 and `Gadget::update` with the action's message
from R1; a shortcut is `shortcut-pressed` until R1 and
`GadgetEvent::Shortcut` from R1. The stamp column says which stamp the
call's batch carries (6.6). At gadget scope `open-view` and
`open-settings` need a direct stamp, and `set-query`, `select` and
`close` are always dropped, since no view is addressed there.

| Entry point | Stamp | `dismiss` | `close` | `open-view` | `open-settings` | `show-message` | `set-query`, `select` | `refresh-search`, `report-problem` | tasks |
|---|---|---|---|---|---|---|---|---|---|
| result or inline action | direct | yes | dropped | yes (U4) | yes | yes | dropped | yes | yes (R3) |
| shortcut | direct | dropped | dropped | yes, shows the launcher | yes | dropped | dropped | yes | yes (R3) |
| `Gadget::start` | none | dropped | dropped | dropped | dropped | dropped | dropped | yes | yes (R3) |
| `Gadget::search` | none | dropped | dropped | dropped | dropped | dropped | dropped | dropped | yes (R3) |
| settings `action` item | direct, from Settings | dropped | dropped | dropped | nothing to do | yes, under the item (R2) | dropped | yes | yes (R3) |
| setting change, scheduled task, gadget-scope tick | none | dropped | dropped | dropped | dropped | dropped | dropped | yes | yes (R3) |
| gadget-scope task message | inherited, current | yes | dropped | dropped | dropped | yes | dropped | yes | yes |
| gadget-scope task message | none | dropped | dropped | dropped | dropped | dropped | dropped | yes | yes |
| `View::open`, asked for by the user | the request's | yes | yes | yes | yes | yes | yes | dropped | yes (U6) |
| `View::open`, rebuild on back (3.3) | none | dropped | dropped | dropped | dropped | yes | dropped | dropped | yes (U6) |
| `View::update` | direct or inherited, current | yes | yes | yes | only direct | yes | yes | dropped | yes (U6) |
| `View::update` | none | dropped | back one level only | dropped | dropped | yes | dropped | dropped | yes (U6) |

`to_gadget` from a view (11.6) delivers its message to `Gadget::update`
with the stamp of the view's batch: it is judged as a result action
when that stamp is direct, as a gadget-scope task message with an
inherited stamp when it is inherited, and as one without a stamp when
there is none. `refresh-search` and `report-problem` from a view go
this way. Before U4 the only `open-view` is the native clipboard's,
answered with today's "view not available" notice (U1).

### 6.6 The user-stamp rule

Five effects change what the user is working with: `set-query`,
`select`, `open-view`, `dismiss`, `open-settings` [runtime 6.4]. Of
these, `open-settings` opens another window and needs a direct stamp
(6.5).

1. The app keeps a counter per launcher and increments it on every user
   interaction. Every event the user caused carries the counter's value
   as its stamp. An `open` carries the stamp taken when it was asked
   for; the `open` that rebuilds a view when the stack goes back
   carries none (3.3).
2. The host knows which call started a request, not which task, so the
   stamp is per call. A call's stamp is the newest stamp among the
   events of its batch that carry one: user-caused events (`query-changed`,
   `action`) and completions of stamped requests. A tick, a `message`,
   a setting change, a sleep's completion and a stampless completion
   carry none. Every HTTP, command or metadata request started during a
   call inherits the call's stamp, and its completion carries it,
   through any number of awaits, until 10 s after the user event (Q15).
   A sleep never carries a stamp, so a task alone in a call cannot wait
   out the user with `time::sleep` and then dismiss. What remains: a
   task resumed by a sleep's completion in a call whose batch also holds
   a stamped event starts its requests with that call's stamp, and a
   gadget with an HTTP grant can delay a stamped effect with a slow
   answer from its own server while the user does nothing; the 10 s
   expiry bounds both. Not built yet.
3. A result carries its call's stamp, the newest of its batch, at
   gadget scope as in a view. The app honours the five effects only
   when the result has a stamp and the counter has not moved since.

So "Enter starts a request and the view dismisses when it succeeded"
works while the user did nothing else. A tick, a `notify` or a poll
chain carry no stamp and can never dismiss, open a view or Settings, or
move the query or the selection. Text typed while `open` waited moves
the counter and wins over a `set-query` in the open result.

### 6.7 Subscriptions

```text
subscription: every(key, milliseconds) | selection | setting(key) | extension(..)
```

- `every` fires `tick(key)` at the interval, clamped to at least 50 ms,
  for as long as the view declares it; ticks a busy view missed collapse
  into one; the same key and interval keep their phase across renders;
  at most 16 per session and 16 at gadget scope; a timer over the cap
  is dropped with a warn record. At gadget scope
  (`Gadget::subscriptions`, from R3) only `every` and the host event
  sources' `extension` kinds apply (13).
- `selection` asks for `Selected` of the surface's selection stops.
  Without it the gadget never hears of the selection, and arrow keys
  cost no guest call.
- `setting(key)` asks for `SettingChanged` for one key of the gadget's
  namespace. The host queues it from the settings dispatcher callback
  after the gadget-scope handler returned (`on-setting-changed` today,
  `CORE/gadget_host.rs:403`; `Gadget::update` from R1), with the value.

A timer's message stays in the guest; only its key and interval cross.
A subscription carries no stamp. Polling is a declared timer, not a
task that re-arms itself: one lost event would end such a chain.

### 6.8 `notify`

```text
ui-host.notify(session: option<session-id>, message: string)
```

Queues a message for one session of the calling gadget, or for all of
them, and returns; with no session it does nothing, so a scheduled task
calls it without checking. A message queued while a UI call of the same
gadget runs is delivered no earlier than 50 ms after that call, so a view
that answers every message with a new one is bounded to a timer's rate.
At most 64 undelivered messages per session. In Rust, `notify::<V>(&msg)`
sends to every session of view `V`; a native gadget uses
`ViewHost::notify_all(msg)` from any thread [api 4.8, runtime 6.8].

### 6.9 Windowing

The author writes a plain list over the model; the host says with every
call which rows it shows, and the SDK builds only those (D1, option A).
The cost of one update does not grow with the list: about 0.1 ms for
the window of 50 items of a 10 000-item list, from the 1.65 us per node
to build and lift of the seven-property shape on Winch (6.10); nothing at
that size was measured. Finding the selected key over 10 000 keys adds
0.1 ms. [runtime 5.4, components 9.3]. The gadget stays the one place that
holds the data. Rejected: the SDK sending changes against the last
tree, and the host caching items by key and asking for missing ones;
both send data that grows with the list.

Mechanics [runtime 6.9, components 9.3]:

- Every count is in items: `total`, `offset`, `selected-index` on the
  collection node and `start`, `count` in `host-state.collection`.
  Section headers are not counted; the host derives them, and in a grid
  the cell rows, from the section table the collection always carries
  whole (4.3). An inline above the collection is not an item and is not
  counted; it travels in every tree like any other node.
- `host-state.collection` carries the first item and the count the host
  wants (what is visible plus a page of margin on both sides) and the
  selected item's key. On `open` there is no tree yet; the SDK builds
  the first 50 items (first value).
- `.items(slice, key, build)` records the slice's length as the total,
  calls `build` only for the window's items and, when the host named a
  selected key, calls `key` over the slice to find where that item is.
  `.item(item)` adds a single item before the slices; `.section(title,
  slice, key, build)` adds a section to the table.
- The collection node carries `total`, `offset`, the window's items,
  `selected-index` (none when the key is gone; the host then clamps) and
  the section table.
- **Inline budget.** When the total is at most 300 items and the built
  tree stays under the working budget of 1 000 nodes (6.10), the SDK
  sends the whole list; it counts nodes while it builds and falls back
  to a window. Short lists then never cause a call on scroll. The
  author does not see the threshold.
- **Caps.** A window holds at most 512 items (the cap "items per
  collection node" of 9.2; a `small` grid's window of about 210 cells
  fits). The SDK stops adding window items at the node budget; the host
  shows the rest as placeholders and asks for the items after the last
  one delivered. It never asks twice in a row for a range that came back
  short: a window that delivered no item shows placeholders and logs a
  `gadget.ui` cut. So data alone never reaches the 2 000-node refusal.
- When the user scrolls or arrows towards the edge of what the host
  holds, the lane marks the session "state changed" and the next drain
  calls `update` with the new window and whatever events wait.
- A query change resets the window to the top. A `select` effect names a
  key; the SDK resolves it in the same render.
- Native gadgets get the same slicer from the model crate, applied by
  core's `ViewHost`.
- **Placeholder rows** (D1 note). A very fast scrollbar drag through a
  long list shows placeholder rows for a moment, until the window
  arrives. Their look is chosen in step U5 from renders of two or three
  candidates (O1, decided by the lead).

Kept from the parts: identical trees are not sent (6.4). Deferred:
`ui::memo` and `retained(key)` subtrees (`merge-notes.md`).

**Filtering, two ways** (Q11). A gadget that filters itself reads the
query in `update` and builds only what matches:

```rust
fn update(&mut self, _: &Notes, event: Event<NoteMsg>) -> Cmd<NoteMsg> {
    if let Event::Query(query) = event {
        // The gadget's own rule, such as a SQL `LIKE` over all notes.
        self.shown = search_notes(&sql_storage::connection(), &query);
    }
    Cmd::none()
}

fn view(&self) -> ui::Node<NoteMsg> {
    ui::list("Notes").items(&self.shown, |note| note.id.as_str(), note_item).into()
}
```

A gadget that lets the matcher filter builds the whole list and never
looks at the query:

```rust
fn view(&self) -> ui::Node<NoteMsg> {
    // Titles, subtitles and keywords are matched against the query, with
    // highlights and ranking, by the host or the SDK (4.3).
    ui::list("Notes").filter_matcher().items(&self.all, |note| note.id.as_str(), note_item).into()
}
```

**What keeps large data off the bridge.** The bounds are enforced in
code, not left to documentation:

- the SDK sends a whole list only under the inline budget (300 items
  and 1 000 nodes) and otherwise a window of at most 512 items, cut at
  the node budget (above), and it filters with the matcher in the guest
  before it windows, so a matcher list of 10 000 items crosses as one
  window;
- the host refuses a tree above 2 000 nodes or 2 MiB of text (9.2) and
  keeps the last good tree;
- the guest bounds of 9.11 apply to every call: hostcall fuel caps what
  the host lifts from the guest per call (48 MiB), the memory limit caps
  the guest's growth, and the epoch deadline caps the time a call
  takes;
- inline lists (at most 300 items) are filtered by the host, so typing
  in such a view costs no guest call for filtering.

A gadget that bypasses the SDK still meets the host's refusal and the
guest bounds.

**The matcher in the SDK** (L6). The model crate's matcher is reachable
in the SDK only through `.filter_matcher()`, and the node holds it as a
function pointer that only `.filter_matcher()` sets. A built gadget
that never calls it is byte-identical in size to one built without the
matcher (60 687 bytes) and holds no `nucleo` symbol; a gadget that calls
it grows by 142 883 bytes (203 570 in total; U0 probe with a stand-in
model crate, `plans/rw-u0guest-findings.md` 4). A bool flag in place of
the pointer was dropped by the linker as well, but only because nothing
in the probe wrote `true` into it; a setter reachable from exported code
keeps the matcher, so the pointer is the shape to keep. There is no
`matcher` cargo feature. The real SDK glue (tree lowering, default
methods of the `View` trait) must not name the matcher or read the
stored pointer outside `.filter_matcher()`, or the matcher stays in
every gadget; a test that builds a gadget without the call and asserts
no `nucleo` in its name section pins this. Inline lists are filtered by
the host either way. The host side comes with U4, where every list is
sent whole; the SDK side, for windowed lists, comes with U5.

**What a keystroke costs in the guest matcher** (Winch, nucleo-matcher
0.3.1, items of a two-word title, a two-word subtitle and four
keywords; `plans/rw-u0guest-findings.md` 3.3):

| Items | Text | One keystroke |
|---|---|---|
| 2 000 | ASCII | 0.7 to 1.0 ms |
| 10 000 | ASCII | 3.5 to 5.3 ms |
| 2 000 | non-ASCII words in 1 of 5 | 8 to 9 ms |
| 10 000 | non-ASCII words in 1 of 5 | 40 to 45 ms |

The matcher runs in the SDK on the gadget lane, off the UI thread, and
keystrokes coalesce (6.4, 6.11). A list of 10 000 items with non-ASCII
text takes more than two frames at 60 Hz and stays under the 150 ms busy
threshold. This is accepted and documented, and revisited when a gadget
hits it. The spike did not separate the cost per item with and without
non-ASCII text.
`emoji-picker`, `hello-world` and `zerotier` link `nucleo-matcher`
today (`RW/gadgets/emoji-picker/Cargo.toml:17`,
`RW/gadgets/hello-world/Cargo.toml:12`, `RW/gadgets/zerotier/Cargo.toml:16`).

**Variable-height items (D5, decided: option b, one row height per
list).** The windowing above
works because the host knows every item's height without having the
item: a row is 56 points, a grid cell row follows from the size class
and the aspect, a section header is 28 points. That turns "the user
dragged the scrollbar to 4 000 points" into "item 71" and back by
arithmetic, also for the thousands of items that never crossed.
Example of the problem: a notes gadget wants each row to show the
note's title and a two-line excerpt, and a mail-like gadget wants
sender, subject and a preview line. A 56-point row holds a title and
one subtitle line. Three ways:

| | (a) Fixed rows only | (b) Height classes | (c) Measured heights |
|---|---|---|---|
| What the gadget writes | title, one subtitle line, accessories | a row class on the collection, such as `.rows(ui::RowSize::Double)`: proposed `single` 56, `double` 76, `triple` 96 points | any subtree per row |
| How the host finds item 71's position | 71 x 56 | 71 x the class height; with a class per item, a sum over a height table | lays out what it holds and estimates the rest |
| What crosses for 10 000 items | the window | the window; per item: also a table of runs (class, count) for the whole list, one entry when all rows match, up to one per item when they alternate | the window, but the scroll position of items not held is a guess |
| What the user notices | longer text goes to the detail pane | rows of 2 or 3 lines; nothing else changes | the scrollbar jumps as estimates are corrected; PageDown moves by an estimate; placeholders of unknown height during a drag |
| Cost | none | one property (per collection); per item, a height table in every window and prefix sums in the host | the arithmetic of 6.9 is replaced by estimation; filter text and highlights have no defined place in a free subtree |

Decided (2026-11-20 02:23): (b) with one class per collection, which
keeps every rule of this section a multiplication and gives the notes
and mail rows their lines (4.3); a class per item only if a gadget
needs mixed heights in one list later; never (c). It comes with U5.

### 6.10 Performance budget

Measured on an Apple M4 Pro with wasmtime 49.0.5, Winch, one reused
`Store`, synchronous calls, as core runs gadgets [perf]. The tree is the
one of 5.3: `kind` a string, `key` optional, properties as a `value`
variant. Each leaf carries seven properties (four `text`, one `int`, one
`flag`, one `ints` with four entries), as the item shape of 4.3 does
(`plans/rw-u0guest-findings.md` 3.1). Microseconds per call, Winch
medians; "update" is build, lower and lift, "consume" is the host
lowering a tree into the guest:

| Nodes | Build only | Update | Consume | Bytes |
|---|---|---|---|---|
| 22 | 23.6 | 35.0 | 20.6 | 5 351 |
| 220 | 247 | 364 | 218 | 56 558 |
| 1 100 | 1 221 | 1 822 | 1 085 | 285 608 |
| 5 500 | 6 303 | 9 153 | 5 441 | 1 447 256 |

- An update costs 0.26 us per property. An earlier tree with a kind enum
  and three string properties per leaf cost 0.29 us per property, so the
  string kinds and the `value` variant add nothing measurable per
  property; the seven-property shape costs twice as much per node
  because it carries more properties and bytes.
- Lifting (update minus build only) is 0.60 ms at 1 100 nodes, about
  2.1 us per KB and 0.55 us per node.
- Cranelift builds and returns the 1 100-node tree in 0.90 ms, half of
  Winch.

Measured earlier on the three-property shape, still the figures for
these calls:

| Measurement | Winch median | p99 |
|---|---|---|
| A call with no payload | below 0.05 us | 0.1 us |
| `update` with one event and a one-node tree | 0.7 us | 1.0 us |
| `search` returning 50 rows, full call | 0.032 ms | 0.036 ms |
| host keyed diff, 1 100 nodes | 0.09 ms | 0.10 ms |
| native host building the same 1 100 nodes | 0.17 ms | 0.19 ms |

SDK work in the guest, Winch medians (`plans/rw-u0guest-findings.md`
3.2):

| Work | Time |
|---|---|
| JSON encoding of 3 actions for each of 1 000 items (`serde_json`) | 636 us (0.21 us per action) |
| Build plus flat serialisation of the 1 100-node tree (302 KB) | 1 297 us |
| SipHash 1-3 (std `DefaultHasher`) over those 302 KB | 157 us |
| blake3 (portable code) over those 302 KB | 716 us |
| Key scan for the selected key over 2 000 / 10 000 keys | 14 / 100 us |

The SDK hashes the encoded tree with SipHash to decide `render: none`,
since blake3 is 4.6 times slower in Winch. An update that returns `none`
avoids lowering and lifting (0.60 ms) and the host's work, at a price of
about 0.24 ms (serialise plus SipHash) per call.

The lane's thread hop (`spawn_blocking` plus a channel, `update-small`)
is about 5 us when the threads are warm and about 65 us after an idle
gap, with a tail of about 1.2 ms at p99 in the idle case. A dedicated
parked thread is 4 us warm. A 220-node update takes 372 us through the
hop against 364 us direct, and a 1 100-node update 1 821 us against
1 820 us.

A frame is 16.7 ms at 60 Hz and 8.3 ms at 120 Hz. The working budget is
a guideline: about 1 000 nodes and 100 KB of strings per update. A
1 000-node update of the seven-property shape costs 1.8 ms in Winch, and
100 KB of strings in that shape costs about 0.64 ms (derived from 6.4 us
per KB for the whole update). Scaling linearly from 9.15 ms at 5 500
nodes, an update stays under 8.3 ms up to about 5 000 nodes of this
shape (derived). Native is about 5 times faster than Winch on the
three-property shape, which is no reason to keep gadgets native for
interactive views.

The two cases asked about:

- **Navigating the clipboard detail.** An arrow key moves the selection
  on the foreground in the same frame; no gadget code runs. When the
  selection rests, one `update` carries `Selected`; the tree is the
  window of about 60 rows plus the detail, under 100 nodes: measured
  only in the three-property shape (0.05 to 0.1 ms for a WASM gadget);
  the seven-property shape was not measured at this size. The gadget's
  own storage read is not measured either.
- **A dynamic search inside a view.** One `update` per keystroke; the SDK
  builds only the rows the host shows, so the cost does not depend on
  whether the search matched 80 entries or 8 000 (not measured in the
  seven-property shape), plus the gadget's own search work (not
  measured).

Because the host handles keys itself, a slow gadget shows as content
that follows late, never as a key that lags. Not measured: the return
from the lane to the GPUI foreground, GPUI layout and text shaping,
store contention, real gadget work (section 17).

### 6.11 The lane, threads and one keystroke

Each gadget slot gets one `GadgetLane`: a queue of pending work for the
gadget scope and for each session, and a `draining` flag, so at most one
blocking-pool thread runs `gadget-events` and UI calls into a gadget
however fast the user types [runtime 8.2]. R3 builds it with the
gadget-scope entry; U4 adds the session entries.

```rust
struct GadgetLane {
    queue: Mutex<LaneQueue>,
    gadget: Arc<dyn Gadget>,
    sessions: Arc<UiSessions>,
}

/// Whose work an entry holds.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LaneOwner {
    /// `gadget-events.update`: actions, settings actions, setting
    /// changes, shortcuts, scheduled tasks, ticks and completions.
    Gadget,
    Session(SessionId),
}

struct LaneQueue {
    draining: bool,
    /// Owners with pending work, in arrival order.
    work: IndexMap<LaneOwner, Pending>,
}

enum Pending {
    /// A session's open has not been handed to the gadget.
    Opening { request: OpenRequest, events: Vec<Queued> },
    /// Events, or a woken task or host state the SDK has to answer, or
    /// both. The gadget-scope entry is always `Open`.
    Open { events: Vec<Queued>, state_changed: bool },
    /// One `close` call is owed to the gadget.
    Closing,
}
```

- Every `gadget-events.update` and every UI call is a lane job, `close`
  included. Enqueue takes the queue lock, applies the coalescing rule
  of 6.4 (at gadget scope ticks and setting changes coalesce per key,
  actions, settings actions, shortcuts, scheduled tasks and completions
  are barriers) and starts a drain on core's blocking pool if none runs;
  it never waits for a guest.
- A result action at gadget scope stays an awaited job: the launcher
  waits for that call's effects, as it waits for `execute` today
  (`LA/mod.rs:574-600`). Each queued event keeps its own stamp, and a
  call's effects are judged by the newest stamp of its batch (6.6).
- A close while `Opening` removes the entry and calls nothing (a prefix
  typed and deleted at once).
- Drain, per step: take one owner's entry (owners take turns), drop
  completions of cancelled requests, read the host state, make one guest
  call, then under the `UiSessions` lock discard a session's result if
  the session closed meanwhile; else store the new tree version's action
  table, apply the subscriptions and wakes (7.2) and publish.
- A panic in a call is caught; a guard clears `draining`; the session
  ends with `Ended(Failed)`; a native panic poisons nothing, because
  `ViewHost` takes a session's model out of its map for the call and
  holds no lock while author code runs (or locks with
  `unwrap_or_else(PoisonError::into_inner)`, as
  `CORE/gadget_host.rs:1643-1645` does).
- The lane records `busy_since` when a guest call starts, for 6.12.
- `search` and `entries` (until R4) still take the store mutex on their
  own threads. Moving `search` onto the lane is a later step.

```text
GPUI foreground                 core, blocking pool (lane)        guest
---------------                 --------------------------        -----
key event, TextField redraws
view model: query changed
  port.send(session, event) --> enqueue (coalescing rule)
  returns                       drain: take batch, host state
                                ErasedUi::update -----------------> update(session, events, state)
                                                                    author update per event
                                                                    author view, subscriptions
                                <---------------------------------- view-update
                                convert, wire rules, validate, caps
                                session closed meanwhile? discard
                                tree version, action table
<-- SessionUpdate (channel)
effects in order, stamp check
reconcile newest tree by key, report painted version
render from the kept tree
```

GPUI never calls a gadget. The app's renderer lives in
`torchsnap-app/src/shared/gadget_view/`, takes plain data (the tree, the
host-owned interaction state, callbacks) and names neither port nor
model, as `tests/architecture.rs` requires (`:701-733`, `:767-777`)
[runtime 8.4, components 12.1].

### 6.12 Slow, failing and stuck gadgets

- **Slow.** After 150 ms with events waiting, or with the first tree
  not yet there, the surface shows the host's busy indicator over the
  last tree or the empty frame (Q7).
- **Crash.** A trap takes ADR 0012's path; the crash hook also marks the
  gadget's sessions closed and sends `Ended(Crashed)`; `close` is not
  called. wasmtime poisons the whole store after any error of a
  component call, a deadline trap and a failed lift included: the next
  call fails with `Trap::CannotEnterComponent`
  (`WT/runtime/component/func.rs:393`, `:472`; confirmed by the U0
  spike, `plans/rw-u0guest-findings.md` 1.2 in the logbook). So the
  instance is unusable after any such error, which is why the crash
  path turns the gadget off. The deadline of 9.11 is absolute in engine
  epochs and instantiation runs guest code, so the lane sets it before
  `instantiate` and before every export call; a store with the default
  deadline traps inside `instantiate` (`plans/rw-u0guest-findings.md`
  1.1, 1.2).
- **Disable and quit.** Under the slot's lifecycle lock: mark sessions
  closed, send `Ended(Disabled)`, queue one `close` each, wait for the
  lane to go idle, at most 3 s (first value; above the 2 s per-call
  limit below), then `disable()`. When the lane is
  not idle by the deadline, the guest's `disable` and `clear_caps` are
  not called, since both take the store mutex the stuck call holds
  (`CORE/wasm/runtime/instance.rs:211`, `CORE/wasm/bridge.rs:831-843`)
  and would hang under the lifecycle lock: the instance leaves the slot
  the way `quarantine` takes a crashed one out (`CORE/wasm/bridge.rs:204-225`),
  the scheduler stops, the console records "<gadget> did not stop and
  was turned off", and the stuck thread ends with the process. At quit,
  a slot whose lane has been busy past the deadline is skipped
  (`disable_slots`, `CORE/gadget_host.rs:1631-1648`). The deadline path
  comes with the lane in R3; U4 adds the sessions to it.
- **Stuck.** A guest that never returns holds its lane thread and the
  store; each search typed meanwhile parks another thread on the same
  mutex (`CORE/gadget_host.rs:1346-1358`). From R3 the host skips
  `search` for a gadget whose lane call has run for more than 2 s. From
  U2 an epoch deadline returns the thread for WASM gadgets (9.11 point
  2). Winch emits the epoch check at function entry and at every loop
  header (`winch-codegen-49.0.5/src/codegen/mod.rs:399-401`,
  `src/visitor.rs:1955-1962`), and the U0 spike showed under Winch at
  49.0.5 that `Engine::new` accepts epoch interruption and that a
  deadline traps a guest `loop {}` within one tick; wasmtime's note that
  epochs are "not compatible with the Winch compiler"
  (`WT/config.rs:780`) is out of date for this version. A trap poisons
  the store (Crash, above), so a gadget stopped by its deadline is
  turned off.

## 7. The async model

### 7.1 Why application-level async

The component model's own async is not usable at the pin: wasmtime
49.0.5 has it behind the `component-model-async` feature and calls its
support "very incomplete" (`WT/config.rs:1284-1285`), it needs
concurrency support compiled in (`WT/config.rs:2767-2783`), and core
builds wasmtime with `component-model` and `winch` only
(`RW/crates/torchsnap-core/Cargo.toml:57`). For Winch the source decides
nothing: its list of unsupported features names stack switching, not the
async ABI (`WT/config.rs:2473-2479`) [runtime 6.10.1].

Application-level async needs none of it. The instance and its store live
as long as the gadget is on, so a future that waits can sit in guest
memory between two guest calls. Two layers:

- A **task** is a future in the guest. A view starts one with
  `Cmd::task(key, async { .. })`; it awaits capabilities and ends in one
  message for `update`. Tasks live in the SDK's executor and never cross
  the WIT.
- A **request** is what crosses: one awaited capability call. The guest
  starts it with an import that returns at once; the host runs the work
  off the store, then queues a `completed(request)` event; the SDK reads
  the outcome with a `take-*` import as soon as that event is delivered
  (7.2).

```text
torchsnap:host/requests
  start-http(http-request)                      -> result<request-id, string>
  start-command(binary, command-options)        -> result<request-id, string>
  start-metadata(domain)                        -> result<request-id, string>
  start-sleep(milliseconds)                     -> result<request-id, string>
  cancel(request-id)
  take-http(request-id)     -> option<result<http-response, http-error>>
  take-command(request-id)  -> option<result<command-result, command-error>>
  take-metadata(request-id) -> option<result<lookup-result, website-metadata-error>>

torchsnap:gadget event
  completed(request-id)
```

Rules [runtime 6.5]:

- **The same grant.** `start-http` runs the HTTP capability's origin check
  (`CORE/caps/http.rs:207`), `start-command` the command matcher,
  `start-metadata` the `website-metadata` grant. A refused start
  returns `err` at once; the awaiting code gets
  `RequestError::Rejected`.
- **A start never blocks.** It checks, mints the id, notes the owner (the
  gadget, or the session whose `open` or `update` is running, from a
  `current_owner` slot in `GadgetState` beside `current_op`,
  `CORE/wasm/runtime/state.rs:31-36`) and hands the work to core's
  runtime. Gadget-owned starts are allowed from R3, session-owned ones
  from U6; any other start is refused.
- **Request ids are the caller's.** The host mints them per gadget, a
  counter never reused while the process runs, and `cancel` and every
  `take-*` look the id up by (the caller's `GadgetState.gadget_id`, id).
  A foreign id behaves exactly like an unknown one: `cancel` does
  nothing, `take-*` answers `none` (9.5).
- **Cancelling stops the work.** Dropping a future that waits calls
  `cancel`. An HTTP request runs as a future on core's runtime that is
  dropped then, which needs an async twin of the capability's send next
  to the blocking one; the async client exists (`CORE/network/http.rs:8-11`,
  `:295-298`). A command request runs an async twin of the command
  capability's `run`. Today `run` creates its `SpawnDirs` itself and
  drops them when it returns (`CORE/caps/command.rs:362`), blocks on
  `run_child_with_caps` (`:383-385`), and spawns the child without
  `kill_on_drop` (`:1064-1082`), so a dropped future would orphan the
  child. The twin owns its `SpawnDirs`, spawns with `kill_on_drop(true)`,
  and on cancel runs `kill_child_with_grace` (`:1190`) before it drops
  the child and the directories.
- **Closing a session** cancels every request it owns on the host, whether
  or not the guest's `close` runs.
- **Task keys** are per owner, a session or the gadget scope. A new task
  under a running key drops the old one, which cancels what it waited
  on: "latest wins" without code.
- **Order.** Inside a task the awaits run in order. Across tasks,
  completions arrive in the order the host finished them, each a barrier
  (6.4). A task's message reaches `update` in the same guest call that
  delivered its last completion.
- **Errors** are values: `fetch_async` returns
  `Result<HttpResponse, RequestError<HttpError>>`, where `RequestError`
  is `Rejected(String)` or `Failed(E)`. A panic in a task is a guest trap
  and takes the crash path (ADR 0012).
- **Caps**, first values: 4 running and 32 waiting HTTP, command or
  metadata requests per gadget across its gadget scope and its
  sessions; 16 sleeps per session and 16 at gadget scope, at least
  50 ms each, beside the 16 timers per session and 16 at gadget scope
  of 6.7. A start over a cap returns `err`, which the awaiting code
  gets as `RequestError::Rejected`. An awaited HTTP request defaults to
  a 10 s timeout, under the blocking import's 30 s
  (`CORE/network/http.rs:37`). Outcomes of any `take-*` that the guest
  has taken but not yet consumed (7.2) are bounded by those caps. A
  response body is bounded by the host's 16 MiB response cap (9.11
  point 5) and the store's memory limit, not by hostcall fuel, which
  charges only guest-to-host data
  (`WT/runtime/component/store.rs:560-562`).
- **A sleep is one-shot.** Something that repeats is a subscription.

### 7.2 The guest executor

`futures::executor::LocalPool` would by its source run on
`wasm32-wasip2` (`futures-executor-0.3.34/src/local_pool.rs:252-265`;
not built), but it polls every ready task whoever owns it, has no handle
to drop one task, and brings `FuturesUnordered` into every gadget. The
job is small (one thread, no timers and no I/O of its own, wake-ups only
when the host delivers a completion), so the SDK writes its own. The
whole mechanism, compiled for `wasm32-wasip2` and run in the U0 spike
(below) [runtime 6.10.2, adjusted for `take-*` in
`merge-notes.md` and by the phase 3 review, O2 to O5]:

```rust
//! SDK-internal. One executor per component instance. A component has
//! one thread, so nothing here is shared with another. Native views do
//! not use this code (11.8).

type TaskId = u32;

/// Who a task belongs to. A task is polled only inside a guest call made
/// for its owner, which is how the host knows whose request a `start-*`
/// import is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Owner {
    Gadget,
    Session(SessionId),
}

/// What a finished task hands back: a message for `update`, or nothing
/// (a `Cmd::run` task, whose error the SDK has already logged).
type TaskOutput = Option<Box<dyn Any>>;

struct Task {
    owner: Owner,
    /// `Cmd::task(key, ..)`: a new task under the same key replaces it.
    key: String,
    /// Out of the slot while the task is polled, since a poll reaches back
    /// into the executor.
    future: Option<Pin<Box<dyn Future<Output = TaskOutput>>>>,
}

/// Reads one kind of outcome from the host (`take-http`, `take-command`;
/// a sleep has none).
type Taker = fn(RequestId) -> Box<dyn Any>;

/// One request a future waits on.
enum Waiting {
    Started(Taker),
    Parked(Waker, Taker),
    /// Taken from the host when its `completed` was delivered, so the
    /// outcome survives a future that is not polled in that call (the
    /// loser of a `select`, awaited later).
    Arrived(Box<dyn Any>),
}

#[derive(Default)]
struct Executor {
    tasks: HashMap<TaskId, Task>,
    next_task: TaskId,
    requests: HashMap<RequestId, Waiting>,
}

thread_local! {
    static EXECUTOR: RefCell<Executor> = RefCell::default();
    /// Tasks to poll, one queue per owner. Kept apart from the executor so
    /// that a waker can push while the executor is borrowed.
    static READY: RefCell<HashMap<Owner, VecDeque<TaskId>>> = RefCell::default();
}

/// A waker names its task and that task's owner. `Waker` wants
/// `Send + Sync`; two plain values are both.
struct WakeTask {
    owner: Owner,
    task: TaskId,
}

impl Wake for WakeTask {
    fn wake(self: Arc<Self>) {
        READY.with(|ready| ready.borrow_mut().entry(self.owner).or_default().push_back(self.task));
    }
}

/// Start a task. Replaces a running task of the same owner and key.
pub(crate) fn spawn(owner: Owner, key: String, future: impl Future<Output = TaskOutput> + 'static) {
    let replaced = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let old: Vec<TaskId> = executor
            .tasks
            .iter()
            .filter(|(_, task)| task.owner == owner && task.key == key)
            .map(|(id, _)| *id)
            .collect();
        let replaced: Vec<Task> = old.iter().filter_map(|id| executor.tasks.remove(id)).collect();
        let id = executor.next_task;
        executor.next_task += 1;
        executor.tasks.insert(id, Task { owner, key, future: Some(Box::pin(future)) });
        READY.with(|ready| ready.borrow_mut().entry(owner).or_default().push_back(id));
        replaced
    });
    // Dropped outside the borrow: a dropped future cancels its request,
    // and that reaches into the executor.
    drop(replaced);
}

/// The host queued `completed(request)`. Takes the outcome at once and
/// wakes the task that waits on it.
pub(crate) fn deliver(request: RequestId) {
    let taker = EXECUTOR.with(|executor| match executor.borrow().requests.get(&request)? {
        Waiting::Started(taker) | Waiting::Parked(_, taker) => Some(*taker),
        Waiting::Arrived(_) => None,
    });
    // No entry: the future was dropped, the outcome is not wanted, and the
    // host drops it when this call returns.
    let Some(taker) = taker else { return };
    // Outside the borrow: `take-*` is an import call.
    let outcome = taker(request);
    let waker = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let slot = executor.requests.get_mut(&request)?;
        match std::mem::replace(slot, Waiting::Arrived(outcome)) {
            Waiting::Parked(waker, _) => Some(waker),
            _ => None,
        }
    });
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Rounds `run` polls per guest call before it hands the rest to the
/// next call. A chain of tasks whose messages keep spawning tasks that
/// finish at once would otherwise hold the call forever.
const MAX_ROUNDS: u32 = 64;

/// Drive the tasks of `current`, the owner this guest call is for, and
/// hand each finished one's output to `finished`, which runs the
/// author's `update` and spawns what it returns. One round polls the
/// tasks that were ready when it began; tasks spawned or woken meanwhile
/// wait for the next round. Ends when nothing of `current` is ready, or
/// after `MAX_ROUNDS`; returns whether tasks of `current` are still
/// ready then, so the call names its own owner in its wake. Tasks of
/// other owners stay queued; `woken` reports them.
pub(crate) fn run(current: Owner, mut finished: impl FnMut(TaskOutput)) -> bool {
    for _ in 0..MAX_ROUNDS {
        let round = READY.with(|ready| ready.borrow_mut().remove(&current).unwrap_or_default());
        if round.is_empty() {
            return false;
        }
        for id in round {
            poll_task(current, id, &mut finished);
        }
    }
    READY.with(|ready| ready.borrow().get(&current).is_some_and(|queue| !queue.is_empty()))
}

fn poll_task(current: Owner, id: TaskId, finished: &mut impl FnMut(TaskOutput)) {
    let taken = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let task = executor.tasks.get_mut(&id)?;
        task.future.take()
    });
    // Replaced or closed since it was woken.
    let Some(mut future) = taken else { return };
    let waker = Waker::from(Arc::new(WakeTask { owner: current, task: id }));
    match future.as_mut().poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(output) => {
            EXECUTOR.with(|executor| executor.borrow_mut().tasks.remove(&id));
            finished(output);
        }
        Poll::Pending => {
            let orphan = EXECUTOR.with(|executor| match executor.borrow_mut().tasks.get_mut(&id) {
                Some(task) => {
                    task.future = Some(future);
                    None
                }
                // The task cancelled itself while it ran.
                None => Some(future),
            });
            drop(orphan);
        }
    }
}

/// Owners other than `current` whose tasks were woken during this call:
/// the sessions for `wake`, and whether the gadget scope was among them
/// for `wake-gadget`.
pub(crate) fn woken(current: Owner) -> (Vec<SessionId>, bool) {
    READY.with(|ready| {
        let mut sessions = Vec::new();
        let mut gadget = false;
        for (owner, queue) in ready.borrow().iter() {
            if *owner == current || queue.is_empty() {
                continue;
            }
            match owner {
                Owner::Session(session) => sessions.push(*session),
                Owner::Gadget => gadget = true,
            }
        }
        (sessions, gadget)
    })
}

/// A session closed: its tasks go, and with them what they waited on.
pub(crate) fn drop_owner(owner: Owner) {
    READY.with(|ready| ready.borrow_mut().remove(&owner));
    let gone: Vec<Task> = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let ids: Vec<TaskId> =
            executor.tasks.iter().filter(|(_, task)| task.owner == owner).map(|(id, _)| *id).collect();
        ids.iter().filter_map(|id| executor.tasks.remove(id)).collect()
    });
    drop(gone);
}

/// One kind of outcome, read from the host once it has arrived.
pub(crate) trait Outcome: Sized + 'static {
    fn take(request: RequestId) -> Option<Self>;
}

fn take_boxed<T: Outcome>(request: RequestId) -> Box<dyn Any> {
    Box::new(T::take(request))
}

/// The future behind every awaited capability.
pub struct Request<T> {
    id: RequestId,
    done: bool,
    output: PhantomData<fn() -> T>,
}

impl<T: Outcome> Request<T> {
    fn started(id: RequestId) -> Self {
        EXECUTOR.with(|executor| executor.borrow_mut().requests.insert(id, Waiting::Started(take_boxed::<T>)));
        Self { id, done: false, output: PhantomData }
    }
}

impl<T: Outcome> Future for Request<T> {
    /// `None` only if the host held no outcome when `completed` arrived.
    type Output = Option<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let arrived = EXECUTOR.with(|executor| {
            let mut executor = executor.borrow_mut();
            match executor.requests.remove(&self.id) {
                Some(Waiting::Arrived(outcome)) => Some(outcome),
                Some(Waiting::Started(taker) | Waiting::Parked(_, taker)) => {
                    executor.requests.insert(self.id, Waiting::Parked(cx.waker().clone(), taker));
                    None
                }
                // Not reachable: `started` inserted the entry and only this
                // future removes it.
                None => Some(Box::new(None::<T>) as Box<dyn Any>),
            }
        });
        let Some(outcome) = arrived else { return Poll::Pending };
        self.done = true;
        let outcome = outcome.downcast::<Option<T>>().expect("the taker of `T` stored an `Option<T>`");
        Poll::Ready(*outcome)
    }
}

impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        if !self.done {
            EXECUTOR.with(|executor| executor.borrow_mut().requests.remove(&self.id));
            // Tells the host to stop the work. The host ignores an id it
            // already finished or cancelled itself.
            requests::cancel(self.id);
        }
    }
}

impl Outcome for Result<HttpResponse, HttpError> {
    fn take(request: RequestId) -> Option<Self> {
        requests::take_http(request)
    }
}

/// What an author awaits.
pub async fn fetch_async(request: HttpRequest) -> Result<HttpResponse, RequestError<HttpError>> {
    let id = requests::start_http(&request).map_err(RequestError::Rejected)?;
    match Request::<Result<HttpResponse, HttpError>>::started(id).await {
        Some(answer) => answer.map_err(RequestError::Failed),
        None => Err(RequestError::Rejected("the host kept no outcome for this request".into())),
    }
}
```

How the SDK drives it, in `ui.open` and `ui.update` alike, for the
session the call is for:

One drive rule for every path, in `ui.open`, `ui.update` and
`gadget-events.update` alike, for the owner the call is for:

1. `open` only: call the author's `open` and `spawn` the tasks its `Cmd`
   carries.
2. Each event in order: a `completed` event goes to `deliver`; any other
   event to the author's `update`, and the SDK spawns the tasks its
   `Cmd` carries. After each event the SDK drives: `run`, feeding every
   finished task's message to the author's `update` and spawning what
   that returns, until nothing of this owner is ready or 64 rounds have
   run. So a task's start happens in this call, its message reaches
   `update` before the next event, and a task's message takes the
   completion's place in the order of 6.4.
   An update with no events, which is what `wake` and `wake-gadget`
   produce, has no event to drive after, so it runs the same loop once
   (`run`, feed finished messages, spawn) for the owner's woken tasks.
   Without this case no task is polled in such a call, and a task woken
   from another session or left over from a round-bounded owner never
   runs.
3. Then `view` and `subscriptions` once (at gadget scope
   `Gadget::subscriptions`), and `woken` fills the wakes: other sessions
   into `wake`, the gadget scope into `wake-gadget`, and the calling
   owner itself into its own wake when `run` reported it still ready
   after its last round. The result returns.

While the author's `update` or a task runs, the SDK holds no borrow of
its session map: it takes the session's model out for the call and puts
it back afterwards, as the executor does with futures, so a `notify` from
inside does not double-borrow. `ui.close` calls `drop_owner`, then the
author's `close`. The host keeps an outcome until the guest takes it or
until the guest call that delivered its `completed` returns, whichever
comes first; `deliver` takes it in that call.

`wake` names sessions of the same gadget whose tasks a waker of this
call woke (a oneshot from one task to another's), and `wake-gadget`
says a gadget-scope task was woken; `gadget-update` carries both from
R3, `view-update` from U4, and everything that involves a session stays
empty until U6, when sessions own tasks. The
host takes them from every result, a refused tree or a result it
discards because the calling session closed included, looks each id up
by (caller, id), ignores unknown and foreign ids, takes at most 8, and
marks each named session, or the gadget-scope entry, "state changed":
one call with no events and no stamp, coalesced in the lane. The
calling owner in its own wake is marked once in the same way, so the
rest of its chain runs in the next call, after other owners' turns.

`Cmd::run(key, future)` is a task without a message: its future returns
`Result<(), String>`, the SDK writes an `Err` to the gadget's console as
a warn record naming the task key, and the task's output to the
executor is `None`. It changes no model and no tree and returns no
effects; it is for work whose result lands in a capability, such as
rows stored with `sql-storage` (7.5).

How complex it is: about 200 lines, no dependency, no threads, no `Send`
bounds. The one rule that needs care is in the comments: a future is
never dropped or polled while the executor is borrowed, and an import is
never called while it is borrowed. It has no timers (a sleep is a
request), no I/O readiness (the host does the I/O) and no fairness logic
of its own: a call ends when nothing of the owner is ready or after 64
rounds, and the lane gives other owners their turn before the next.

The U0 spike built this executor with `std` only and no dependency for
`wasm32-wasip2` (a 119 740-byte component with the std and WASI glue)
and ran it under Winch and Cranelift with a recording fake of
`requests` (`plans/rw-u0guest-findings.md` 2). Nine scenarios pass: two
sequential requests in one task, a handler that spawns a follow-up task
that finishes at once, the 64-round bound (`still-ready`), replacing a
task under its key (one `cancel`, a late `completed` takes nothing), a
task woken from another session, a task that replaces itself while it
runs (no `RefCell` double borrow, the orphan cancels its request),
closing a session cancels its request, and a panic in `update` (with
`panic = "abort"` a trap, the store poisoned afterwards). An update
with a key that spawns three tasks costs 33 us median on Winch; a
64-round storm costs about 75 us (about 1.1 us per round).

A round-bounded owner that still has ready tasks stays in the `woke`
list of other owners' calls until it drains: after the storm scenario,
another session's call returned `woke = [5, 3]`. That is what `woken`
is written to do, and it is how a bounded owner continues. The host's
cap of 8 and its rule to ignore the calling session apply, so a storming
session is named by every other session's call until it drains.

The executor needs no component-model async ABI. A component with an
`async` export fails to compile in core's current wasmtime build (the
cargo feature `component-model-async` is off); with the feature and
`Config::wasm_component_model_async(true)` Winch and Cranelift compile it
(`plans/rw-u0guest-findings.md` 2.1).

**`Pin` and `Slab`.** `Pin` promises that a value is not moved again.
An `async` block compiles to a state machine that may hold references
into its own locals across an `.await`, so `Future::poll` takes
`Pin<&mut Self>`; `Box::pin` puts each future on the heap at a fixed
place, so the executor's map can grow and move its boxes without moving
any future. A `Slab` is a `Vec` that reuses freed slots and keeps the
other indices stable, which gives cheap integer task ids; the
`HashMap<TaskId, Task>` with a counter above does the same job slightly
slower and needs no dependency.

### 7.3 Where an async helper is called from

From `open` or `update`, wrapped in a task that says which message its
result becomes [runtime 6.10.3]:

```rust
fn update(&mut self, _: &(), event: Event<Msg>) -> Cmd<Msg> {
    match event {
        Event::Msg(Msg::CityPicked(city)) => {
            self.forecast = Forecast::Loading;
            // The task owns `city`; it cannot borrow the model, which
            // belongs to `update`, one event at a time.
            Cmd::task("forecast", async move { Msg::ForecastLoaded(load_forecast(city).await) })
        }
        Event::Msg(Msg::ForecastLoaded(Ok(days))) => {
            self.forecast = Forecast::Shown(days);
            Cmd::none()
        }
        Event::Msg(Msg::ForecastLoaded(Err(problem))) => {
            self.forecast = Forecast::Failed(problem);
            Cmd::none()
        }
        _ => Cmd::none(),
    }
}

/// Two requests in a row, read top to bottom.
async fn load_forecast(city: String) -> Result<Vec<Day>, String> {
    let place = http::fetch_async(geocode_request(&city)).await.map_err(describe)?;
    let coordinates = parse_coordinates(&place)?;
    let response = http::fetch_async(forecast_request(coordinates)).await.map_err(describe)?;
    parse_forecast(&response)
}
```

Picking another city while the first forecast loads starts a new task
under `forecast`; the old one is dropped and the host aborts its request.

Not from `view` or `subscriptions`: they are pure functions of the
model. From gadget scope (`Gadget::start`, `update` and `search`, which
return `Cmd`, 11.3): from step R3, when tasks exist there; their
messages arrive in `Gadget::update` (7.5).

### 7.4 Exports stay synchronous

**No export becomes async, and no trait method is an `async fn`**
(D3, decided). Each export stays a synchronous function that answers
now and may start a task. Code that waits runs inside the task.

An async export would mean: the export returns "pending"; the host keeps
a table of pending calls with a deadline each; the guest finishes the
call later through an import from inside some later guest call; the host
matches it up. That is buildable, but it changes every caller
[runtime 6.10.4, api 8.3]:

| Export | What async would change in the host | Instead |
|---|---|---|
| `enable` | the slot's lifecycle lock is held for the whole of `enable()` (`CORE/gadget_host.rs:277-280`), so disable, setting changes and quit wait for it; a pending enable needs a "starting" state all three must know, and the host would have no gadget state to route queries to meanwhile | sync; it may start a gadget-scope task (from R3) whose message the gadget's `update` handles |
| `disable` | quit waits for it (`CORE/gadget_host.rs:1631-1648`) | sync; the host cancels the gadget's requests and the SDK drops its tasks before it runs |
| `on-setting-changed` | the dispatcher delivers changes in order (`CORE/gadget_host.rs:348-416`) | sync, may start a task |
| `shortcut-pressed` | returns effects the host applies at once | sync; a view it opens does the waiting |
| `execute` | the launcher waits for its effects (`LA/mod.rs:574-600`) | sync; an action that needs the network opens a view or starts a task |
| `search` | the fan-out would wait per gadget per keystroke, with a deadline and a cancel on the next key | sync for the answer of the moment; from R3 a task may make the host ask again (`refresh-search`) |
| `View::open`, `update`, `close` | an `async fn update(&mut self)` holds the model across every await: either every other event waits for the network, or events interleave mid-update | sync; tasks end in messages |
| `View::view`, `subscriptions` | | pure functions of the model |

A started task has the "start, wait, finish" protocol once, for every
caller; async exports would need it once per export.

### 7.5 Lifecycle code that waits: Bangs and a token refresh

Two shapes, one per kind of result (D3, decided):

- **`Cmd::run`** where the task's result lands in a capability, such as
  rows stored with `sql-storage`. No message, no `update`; an `Err` is
  written to the gadget's console.
- **`Cmd::task` plus `update`** where the result changes the gadget's
  in-memory state. The task ends in a message; `Gadget::update` handles
  it like any other event.

**Where a task's message arrives.** In a view: in that view's `update`,
at the completion's place among the session's events (7.2). At gadget
scope, from step R3: in the gadget's one `Gadget::update` (11.3), the
same function that gets result actions, settings changes, shortcuts and
scheduled tasks; the host delivers the completion through the
`gadget-events` export (13).

**Bangs** today imports the bang list on the first start, network first
and the bundled `assets/bang.json` as fallback, and blocks `enable`
until the network answers or times out
(`RW/gadgets/bangs/src/lib.rs:52-71`, `import_from_best_source` at
`:516-526`, `http::fetch` at `:497`). From R3 it imports the bundled
list synchronously in `start` (a local asset read and a SQL write), so
bangs work from the first keystroke after install, and refreshes from
the network in the background with `Cmd::run`:

```rust
struct Bangs;

impl Gadget for Bangs {
    /// Nothing reaches `update` from a task: the refresh only writes SQL.
    type Msg = Command;

    fn start(_: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let db = sql_storage::connection();
        let has_data = check_has_data(&db).map_err(|e| format!("check the bang database: {e}"))?;
        if has_data {
            return Ok((Bangs, Cmd::none()));
        }
        // A local asset and a SQL write: fast enough for `start`, and it
        // leaves the gadget working before any network answer.
        import_from_builtin(&db)?;
        Ok((Bangs, Cmd::run("refresh", refresh_from_network())))
    }

    // `search` and `update` (the result actions) as today, not shown.
}

/// Today's `try_import_from_network` (`:483-505`) with one change:
/// `http::fetch` became `http::fetch_async(..).await`. An `Err` lands in
/// the console as a warn record naming the task key; the bundled list
/// stays in place.
async fn refresh_from_network() -> Result<(), String> {
    let response = http::fetch_async(bang_list_request()).await.map_err(describe)?;
    let body = String::from_utf8(response.body).map_err(|e| format!("bang.js response is not UTF-8: {e}"))?;
    import_bangs(&sql_storage::connection(), &parse_bang_json(&body)?, "network")
}
```

The task is polled inside R3's `gadget-events` call, where the
synchronous `sql-storage` and `assets` imports are available. The
settings page's "Refresh bang database" action, which today calls the
network import synchronously from `handle_message` (`:208`), becomes
the same `Cmd::run("refresh", refresh_from_network())` from
`Gadget::update` (R2, R3). After a refresh nothing asks `search` again,
which is fine here: the bundled list already answers.

**A result that changes state: the message shape.** Here a token
refresh in an invented gadget:

```rust
enum AuthMsg {
    Refreshed(Result<Token, String>),
}

impl Gadget for Parcels {
    type Msg = AuthMsg;

    fn start(ctx: StartContext) -> Result<(Self, Cmd<AuthMsg>), String> {
        let refresh = refresh_token(ctx.setting("refreshToken")?);
        Ok((Parcels { token: None }, Cmd::task("token", async { AuthMsg::Refreshed(refresh.await) })))
    }

    fn update(&mut self, event: GadgetEvent<AuthMsg>) -> Cmd<AuthMsg> {
        match event {
            GadgetEvent::Msg(AuthMsg::Refreshed(Ok(token))) => {
                self.token = Some(token);
                // Results that needed the token can be asked for again.
                Cmd::refresh_search()
            }
            // Shown in Settings under the gadget's switch (Q38).
            GadgetEvent::Msg(AuthMsg::Refreshed(Err(problem))) => Cmd::report_problem(problem),
            _ => Cmd::none(),
        }
    }
}
```

`refresh_token` and `ctx.setting` are invented for the example.
Rejected: an `async fn start` as SDK sugar (the gadget would show as on
while it answers nothing, and the host could not see that state), and
continuations on `Cmd::task` (a second place where state changes beside
`update`).

### 7.6 Synchronous capabilities, now and later

- **Local capabilities stay synchronous for good**: a settings read, a
  SQL query or statement, a clipboard write, an asset read, a file read.
  Awaiting one would cost a trip through the lane and buy nothing.
- **Why SQL is synchronous** (A6). `sql-handle.query` and `execute` are
  synchronous WIT functions today (`WIT:111-119`). SQLite runs inside
  the Torchsnap process, in the calling thread, so a query does the
  same blocking work wherever it runs. A synchronous capability call
  blocks only the calling gadget's own serial lane, a thread of core's
  blocking pool (6.11), never the UI thread: the launcher keeps drawing
  and the arrow keys keep moving the selection while a gadget waits for
  its query. An "async" SQL call would run the same blocking work on
  another thread and add a request, a completion event and a trip
  through the lane. An awaitable twin, `sql::query_async`, is added
  when a gadget shows a query long enough to need one.
- **Blocking network and command imports go as soon as the alternative
  exists** (Q37). The blocking `http.fetch`, `command.run` and the
  `blocking` mode of `website-metadata.lookup` (`WIT:927-936`) leave the
  WIT in step R3, which brings their awaitable twins and tasks at
  gadget scope, and every gadget that calls them moves to tasks in the
  same step (14.2). Inside UI calls they are refused from step U4, the
  step that introduces UI calls, should they still exist then (9.11).
  With both packages at 0.x until the third-party readiness step (10.2),
  the removal is a minor version, not a new major.

## 8. Capabilities and effects

1. **Capabilities stay imports with their grants.** A gadget copies
   with `clipboard::write_text`, queries its SQL, opens with
   `opener::open_url`, from any gadget code, `update` included. The grant
   check is the import's own. The only change: the blocking network and
   command imports give way to their awaitable twins in R3 (7.6).
2. **Effects are only what has no import:** changes to the host's own UI
   that belong to the result they arrive in (6.5). They act on the
   calling gadget's own surface and need no grant; the stamp rule bounds
   them.
3. **Awaited work is an existing capability, started now and finished
   later.** `start-http` runs the same origin check as `http.fetch`. The
   install review shows the same permissions as today.
4. **A delay is a host timer**: `Sub::every` for something that repeats,
   `time::sleep` inside a task for once. No grant.
5. **No host-run node actions for copy or reveal.** An action always
   carries a message to the gadget, which calls the capability itself.
   The one thing the host runs for a gadget is opening a markdown link,
   because only the host can show where it goes; it is checked against
   the gadget's own `[permissions.opener]` grant (9.6).

Why `Node<M>` is generic over the gadget's message type: for the same
reason `Actions<C>` is today (`SDK/search.rs:96-231`). A tree holds items
and inlines, which hold `Actions<M>`, so the parameter carries the
message type down to them and nothing else in a node is generic. It buys a compile-time
check that a view's tree can only carry messages its own `update`
handles, and `ui::Content = Node<Never>` cannot carry actions at all.
The SDK encodes each message into the string an action already carries
(`WIT:700-712`) with `data::encode`, as it encodes commands
(`SDK/search.rs:295-317`); the host stores the string, never reads it,
and hands it back as `action(message)`. Closures would not do: they
cannot leave the guest, and a search result's action runs in `execute`
(from R1 in `Gadget::update`) long after `search` returned [api 2.4].

## 9. Trust: validation, identity, keys, Escape, accessibility

### 9.1 Who is trusted how much

| Author | Runs | Trust |
|---|---|---|
| Bundled native gadget (clipboard, app launcher, system preferences, system commands) | Rust in core | code trusted; content untrusted (clipboard text and images come from any app) |
| Bundled WASM gadget (calculator, emoji picker) | wasmtime, listed in `RW/gadgets/bundled.toml` | the same validator and caps as third-party |
| Third-party WASM gadget | an installed archive, or an unlisted directory in debug builds (ADR 0018) | untrusted; the WIT is the sandbox (ADR 0019) |

Every rule below holds for every gadget's tree, native ones included.
Threats a UI adds [trust 1.2]: a malformed or huge tree (T1), content
that imitates host UI (T2), acting as another gadget (T3), making the
host act beyond the gadget's grants or without the user (T4), images
that read or fetch what they should not (T5), taking the keyboard (T6),
degrading assistive technology (T7).

### 9.2 Validation and caps

```text
guest export returns -> wasmtime lift, charged against hostcall fuel (9.11)
core conversion: hard length checks on the lifted value, wire rules (5.3),
                 icon and image paths gated (9.7), vocabulary decode (5.4)
validate(tree, Caps::HOST) -> ValidTree -> action table, markdown links (9.6)
                 (all on core's blocking pool, in the lane job)
app: &ValidTree -> torchsnap-ui components -> GPUI
```

- One validator, in the model crate, run by core on every tree right
  after the guest call and by the SDK's `testing` harness in the author's
  tests. Only `validate` builds a `ValidTree`; `Caps` has private fields
  and exists as `Caps::HOST`, so a `ValidTree` proves "valid under the
  host's caps" [trust 2.1, 2.6].
- Structural rules refuse the tree: what only code can get wrong (shape,
  `split` arity, fill nodes, the placement table of 4.5, `scroll`
  without a key, names on activatable nodes and images, links, payload
  sizes).
  Data rules repair it: whatever user data can break (keys after
  cleaning, an empty `group`, too many children, highlights), 4.7. For a refresh of the
  same query the host keeps the last good tree; for a new query it shows
  the error state.

| Cap | Value | Over the cap |
|---|---|---|
| nodes per tree | 2 000 | refuse |
| depth | 24 | refuse |
| children per layout container (items of a collection are not counted here) | 256 | cut, with a "... N more" row |
| key | 1 to 128 bytes after cleaning (4.7) | the node is dropped |
| action payload | 4 KiB | refuse |
| text of the whole tree | 2 MiB | refuse |
| one-line text (title, label, alt, badge) | 256 graphemes | cut with "…" |
| block text (text block, code, markdown) | 128 000 characters | cut with "… N more characters" |
| items per collection node (window or inline list) | 512 | cut |
| image bytes per image | 8 MiB | placeholder |
| live image bytes per session (keys named by a tree the host still holds, 9.7) | 32 MiB | the new image gets the placeholder |
| new image bytes per `view-update` | 32 MiB, enforced by the SDK | the SDK defers the rest to the next call; placeholders meanwhile |
| decoded image size | 4096 x 4096 pixels, 64 MiB allocation, checked from the header | placeholder |
| image keys per tree | 64 | placeholder beyond the 64th |
| sessions per gadget | 8 | refuse the open |

These are refusal bounds above the working budget of about 1 000 nodes
and 100 KB (6.10); the SDK keeps a windowed list under that budget
(6.9), so a list's length alone never reaches them. Cuts and refusals go to the gadget's console as
`gadget.ui` records, coalesced to one per second per session, keys cut
to 128 bytes and escaped. First values, to be tuned against the bundled
gadgets.

### 9.3 Text cleaning and the link rule

Every gadget string is cleaned before it is checked, drawn or read out
[trust 2.5]: C0 and C1 controls removed (block text keeps `\n`, `\t`);
bidirectional controls removed (U+202A to U+202E, U+2066 to U+2069,
U+200E, U+200F, U+061C); invisible and blank characters removed (U+200B,
U+2028, U+2029, U+2060 to U+2064, U+FEFF, U+00AD, U+115F, U+1160,
U+3164, U+FFA0, tag characters except after an emoji base); ZWNJ, ZWJ
and VS16 kept but never counted as visible; at most 8 extending code
points per grapheme. Homoglyphs are not cleaned.

Links: today's `is_safe_link` (`UI/markdown/parse.rs:75-90`) parses no
host, so `https://apple.com@evil.example/` passes (filed as todo
01M7TY9C88NC). The validator has its own rule: scheme `http` or `https`,
the authority parsed, userinfo refused, host non-empty and ASCII (IDN
only as punycode), no backslash, at most 2048 bytes. The parsed host is
the only text the host shows for a target ("Opens example.com"),
elided from the front so the registrable part stays visible.

### 9.4 The frame: what the host keeps

There is no gadget chip and no marker for gadgets outside
`bundled.toml` (Q21, Q41). What protects the user from a gadget that
imitates Torchsnap, such as a fake password prompt, is what the host
alone draws and what a gadget cannot draw at all:

- **Search field, frame and footer are host-only.** The query field
  above, the frame around the content and the footer below are drawn by
  the host from host state. Gadget content lays out inside a well
  between them, inset and clipped. No absolute positioning, z-order,
  popovers or modals a gadget opens; overlays in the well, such as the
  confirmation of 9.6, are host components. The footer shows the
  selected stop's slot labels and the Escape hint; a gadget cannot
  raise a notice.
- **Gadget messages carry the gadget's name.** `show-message` (6.5) is
  one line in the footer, prefixed with the gadget's name ("Parcels:
  Tracking number copied") (Q42), cleaned by 9.3, at most 256
  graphemes, never in place of the slot labels, the Escape hint or a
  host notice; at most one change per 2 s per session (per gadget at
  gadget scope), shown for 4 s or until the next user input (first
  values). A view's open error, a run-time error state (5.4) and a
  link's target (9.6) name the gadget or the host in the same line. A
  `show-message` answering a settings `action` item shows under that
  item on the settings page instead (R2).
- **No masked or secret fields.** Gadget UI has no input fields at all
  for now (4.6); a secret is a `secret` setting, drawn and stored by
  the host on the Settings page.
- **Tones only, no own colours** (Q20). Sizes come from the host scale.
- **No key caps** in content, so a gadget cannot draw a shortcut hint
  that looks like the host's.
- **Display names** get checked at install, debug load, update and every
  load: they pass cleaning unchanged, are non-empty, one line, at most 40
  graphemes, and are refused when their confusable skeleton matches
  "Torchsnap", a bundled or an installed gadget's name. Today
  `gadget.name` has no check (`CORE/wasm/manifest/mod.rs:130`; filed as
  todo 01M7TY9C88NC).
- **UI that appears without the user naming the gadget** is the inline
  view, which needs the `inline-view` permission shown in the install
  review (3.1).
- **Text typed in a session** goes to the session's owner only, never to
  other gadgets' `search`.

Residual risk: a gadget can write a convincing prompt in plain text
inside the well, as a result row can today, and an image is pixels. It
cannot take the query field, draw a field of its own, or put words in
the footer without its name. This is why design C (the gadget paints
and receives keys) stays out. Whether a marker for gadgets from outside
the bundle comes back some day is todo
`01M7V5SDASBTPK8KSTXSETVT79-decide-whether-gadget-views-get-a-host-drawn-name-label.md`,
not part of these steps.

### 9.5 Identity

1. **A session id or a request id carries no authority.** Every export
   call the host makes and every import that takes a session id or a
   request id (`notify`, `cancel`, `take-*`, `view-update.wake`) looks it
   up by (owner, id), the owner taken from the store's
   `GadgetState.gadget_id` (`CORE/wasm/runtime/state.rs:27`). A foreign
   id behaves exactly like an unknown one, with the same result.
2. **Ids are per gadget** (6.3, 7.1), so a gadget cannot count other
   gadgets' sessions or requests.
3. **The host routes** every event through its registry, picking the
   owner from the session, never from the event.
4. **Imports know their caller** from the store; a `notify`, a frecency
   write or a log record is always about the caller.
5. **Native handles are host-made**: `ViewHost` and its notify path have
   no public constructor for another gadget's sessions.

Sessions are plain ids, not exported WIT resources: the host tracks
sessions anyway, a poisoned store cannot run resource destructors, and an
id is simpler for guests in other languages [runtime 13].

### 9.6 The action gate

- Every activatable node of a valid tree (an item's or cell's slots, an
  inline's slots, a collection's empty-state action, each markdown link)
  puts its action into the session's action table under its node path;
  a markdown link gets `<path>#link<n>`. An inline view from `search`
  has no session; its slots go into the entry store like a row's.
- Core gives every validated tree of a session a version. The app
  activates with (session, painted version, node path, slot); core keeps
  the tables from the version the app last reported painted up to the
  newest, at most 8, and drops an activation of a version it no longer
  holds, quietly, as the entry store does for a stale entry. A message
  string never travels from the UI to the gadget, and a key cannot run
  the message of a tree the user has not seen [runtime 6.1, trust 5.2].
- **Dwell rule.** An activation is dropped when, in a tree painted less
  than 400 ms before the input and with no user input since, the node's
  action or visible text changed, or the item under an unmoved selection
  changed, or the selection was moved by a gadget `select` (or by the
  host because the selected key vanished) from a tree that did not answer
  user input. Trees that answer the user's own input are exempt, so
  typing then Enter stays instant: `answers_input` means the batch the
  tree answers held a user-caused event itself, `query-changed` or
  `action`; not `selection-changed`, a completion with
  an inherited stamp, a tick or a message. A stamp (6.6) and the dwell
  exemption are different things: an inherited stamp lets a task dismiss
  after the user's Enter, but its tree still takes the dwell. The footer
  says "Changed, press again". 400 ms is the decided value (Q26).
  Opening a link always takes the dwell.
- **Destructive actions** (Q25). A gadget may flag an action
  destructive (`Action::labeled(..).destructive()`). The host then asks
  before it runs: a host-drawn confirmation in the well names the
  action's label and the stop's title, Enter confirms, Escape cancels
  (9.9 step 1). The gadget never draws or answers it; the message
  reaches `update` only after the confirmation. Actions the user can
  undo or repeat cheaply stay unflagged: the clipboard's single remove
  has no confirmation (12.2).
- **`UserActivation`** has private fields and one constructor,
  `from_user_input`; source scans in `tests/architecture.rs` pin its call
  sites to the app's input modules and the control channel's handler
  (behind its setting). That keeps refresh, task and guest-call paths
  from activating.
- **Markdown links.** Markdown is parsed once, in core, right after
  `validate`, by a small host-only crate that core and `torchsnap-ui`
  both use (the parse moves out of `UI/markdown/parse.rs`). Core puts the
  links into the action table; the renderer draws the parsed document
  and never parses again, so the links the user can click are the links
  the gate saw. Opening checks the gadget's `[permissions.opener]
  schemes` through the owner's caps; while a link is focused the footer
  says "Opens <host>" (Q24).
- **Frecency** is recorded only for views whose `RECORD_FRECENCY`
  constant is true (read through `ui.describe`, 3.1), in the host after
  the gate, keyed by the owning gadget.

```rust
// crates/torchsnap-core/src/gadget_ui/actions.rs (proposal)

/// The actions of one validated tree version.
pub struct ActionTable {
    version: u64,
    /// Whether the batch this tree answers held query-changed or action
    /// itself; such trees skip the dwell.
    answers_input: bool,
    actions: HashMap<(NodePath, Slot), TableAction>,
}

/// Per surface: when a `select` or a clamp from a tree that did not answer
/// user input last moved the selection.
pub struct SelectionMoves {
    selection_moved_at: Option<Instant>,
}

struct TableAction {
    action: NodeAction,
    /// When this node's action or visible text last changed.
    changed_at: Instant,
}

pub enum NodeAction {
    /// Bytes for the owning gadget's `update`, handed back unchanged.
    Message(Vec<u8>),
    /// A markdown link the host opens, checked against the owner's opener grant.
    OpenUrl(ValidLink),
}

const DWELL: Duration = Duration::from_millis(400);
```

### 9.7 Images

| Source | WASM gadget | Native gadget | Read by |
|---|---|---|---|
| archive asset (relative path) | yes | n/a | `GadgetSource::read_file_capped` (`CORE/wasm/source.rs:179`, `:356`), containment-checked |
| the gadget's own `files/` root (relative path) | yes | yes | the host, canonicalised and containment-checked; never `sql/`, frecency or settings; new, no such root exists today |
| bytes sent once per session under a key | yes | yes | the session's image store |
| app icon by bundle id, Heroicon, emoji | as today | as today | icon cache, embedded |
| absolute path, remote URL | no | no | never |

- **By reference.** A tree names an image by key; its bytes travel in
  `view-update.images`, and the host keeps them per session, by content
  hash. The host keeps bytes only for keys named by the newest tree it
  accepted or an older tree it still holds (painted version to newest,
  9.6) and drops the rest, so the session cap counts live bytes; the SDK
  forgets a key when the tree it just sent does not name it, so the
  bytes travel again when the key comes back, and it never assumes the
  host holds bytes the host dropped. The SDK sends at most 32 MiB of new
  image bytes per `view-update` and defers the rest to the next call.
  Core checks the lengths right after the lift; the lift itself is
  bounded by hostcall fuel (9.11). A tree that names a key the session
  does not hold shows a placeholder. The SDK tracks which keys it sent
  per session and sends them again after `resend`.
- **No URL is fetched for a gadget.** A gadget that shows a remote
  picture downloads it with its own `http` grant in a task and sends the
  bytes; GPUI's `img()` only gets decoded images.
- **No host path from a gadget.** The conversion refuses a `file` or
  asset path with a `..` segment, a leading slash, a backslash, a drive
  letter or a `:` before the first `/`; the source's containment check
  stays as the second guard (today's `classify_gadget_asset_path` lets
  `../x` through, `CORE/wasm/bindings.rs:369-394`; filed as todo
  01M7TY9C88NC). Every icon passes `resolve_entry_icon` inside the
  conversion.
- **Decoding.** SVG through `svg_policy` (ADR 0043); a box decode next to
  `decode_square` (`UI/image.rs:65`) for content images. The box decode
  reads with an `ImageReader` and `Limits` of 4096 x 4096 pixels and a
  64 MiB allocation, checked from the header before decoding, and uses
  the Triangle filter for large downscales; today's raster path has no
  limits (`load_from_memory_with_format`, then `into_rgba8` and a
  Lanczos3 resize, `UI/image.rs:88-110`), so a few-KB file that declares
  11 000 x 11 000 pixels decodes to about 460 MiB (484 MB). A refused image shows
  the placeholder and writes a `gadget.ui` record. One running decode
  per gadget with 8 queued, decoded pixels counted per gadget per
  second, and a gadget whose decode hung gets no more decodes for the
  process (the pool has two uninterruptible threads, ADR 0039; the
  per-source share is todo 01M7TY9YCSEV); the decoded-image cache gets a
  share per gadget.

### 9.8 Keys and focus

Gadgets get no key events, only semantic ones (6.4).

| Keys | Owner |
|---|---|
| Cmd+Q, Cmd+W, Cmd+M, Cmd+H, Alt+Cmd+H, Cmd+, | app, every window (`RW/crates/torchsnap-app/src/keymap.rs:23-40`) |
| Escape | host (9.9) |
| Tab, Shift+Tab | host focus traversal |
| Up, Down, PageUp, PageDown | host; the selection over the inline and the collection while focus is in the query field |
| Left, Right | the text field; the grid while it has more than one column; the caret then moves with Alt+arrows, Cmd+Left, Home and End |
| Enter and the slot keys | host; the selected stop's slots (`RW/crates/torchsnap-app/src/shared/launcher_parts/slots.rs:24-39`) |
| Ctrl+D, Ctrl+U | host; scroll the detail down and up while it overflows; Ctrl+U is taken from the field only then, and the footer shows both keys then (Q10) |

- **The field is focus's home.** A session opens with focus in the
  query field.
- **Tab** (Q17) walks the launcher in visual order: the query field, the
  notice's buttons when a notice shows, the session's tab stops in tree
  order (a detail pane, markdown links), back to the field; one
  `FocusTrap` on the launcher's content.
- **Key routing by focus.** GPUI dispatches key bindings before key
  listeners (`GPUI/window.rs:6195-6200`), and a focusable element clicks
  on Enter only when the key-down reached its own listener
  (`GPUI/elements/div.rs:3086-3125`). So while focus is inside gadget
  content the launcher root's `key_context()` adds a `surface_focus` key
  and omits `slot_primary`; the moved bindings require
  `Launcher && !surface_focus` [trust 7.4]:

| Key | Focus in the query field | Focus inside gadget content |
|---|---|---|
| Enter | primary slot of the selected stop | the focused node (a link) |
| Up, Down, PageUp, PageDown | move the selection | the focused node (scroll a focused detail) |
| Cmd+Backspace | delete slot when filled, else delete-to-start | the selected stop's delete slot |
| Cmd+Enter, Cmd+C, Cmd+Shift+R, Cmd+, | the selected stop's slots | the same |
| Tab, Shift+Tab | walk the launcher | walk the launcher |

- **Focus and selection across trees** follow the node path; a gone
  focused node sends focus to the field; a later tree cannot move focus
  or overwrite text typed since the event left.
- **Shortcuts on gadget actions** only from an allowlist (Q18): Cmd,
  Ctrl or Alt held, not a host key, at most 16 per surface.

### 9.9 Escape

The gadget never receives Escape and cannot veto it. One host function
decides, and the footer's Escape hint comes from the same function. In
order, the first that applies:

1. A host overlay in the well is open (the confirmation of 9.6): close
   it.
2. Focus is inside gadget content: move focus to the query field,
   nothing else (Q16).
3. The table:

| State | Query not empty | Query empty |
|---|---|---|
| plain launcher | clear | dismiss |
| a prefix matched (rows or a prefix view) | clear the text after the prefix | remove the prefix, plain launcher |
| view opened by an action | clear | close, back to the result list and its query |
| view opened by a shortcut | clear | dismiss |
| view opened by a view | clear | close, back to the previous view, rebuilt with its query and selection (3.3) |
| settings window | as settings pages do today | as today |

Without a chip, the prefix in the field is what tells the user they are
in a prefix view, so the prefix row needs nothing else: the first
Escape clears the text after the prefix, the second removes the prefix. Cmd+W closes
the launcher from any state. Nothing a gadget holds delays Escape or
asks for confirmation (Q19).

```rust
// crates/torchsnap-app/src/windows/launcher/escape.rs (proposal)
pub fn escape_outcome(state: &EscapeState) -> EscapeOutcome {
    if state.overlay_open {
        return EscapeOutcome::CloseOverlay;
    }
    // Focus inside gadget content first goes home, so the next press means
    // the same wherever the user started.
    if state.focus_in_surface {
        return EscapeOutcome::FocusQuery;
    }
    if !state.query_after_prefix.is_empty() {
        return EscapeOutcome::ClearQuery;
    }
    match state.activation {
        Activation::Plain | Activation::Shortcut => EscapeOutcome::Dismiss,
        Activation::Prefix { .. } => EscapeOutcome::RemovePrefix,
        // Both pop one level of the view stack (3.3): an action-opened
        // view's level below is the result list, a view-opened view's is
        // the view that opened it.
        Activation::Action | Activation::FromView => EscapeOutcome::Back,
    }
}
```

It replaces `Launcher::cancel` (`LA/actions.rs:120-127`). The `close`
effect runs the same function as if the query were empty and focus in
the field, so a view closes exactly as Escape would close it there
(3.3); the stamp check then applies to a `Dismiss` or `RemovePrefix`
outcome (6.5).

### 9.10 Accessibility (ADR 0038)

1. The host maps every kind to a `torchsnap-ui` component, which sets the
   role. The gadget never picks a role.
2. What VoiceOver reads is what is drawn: a node with visible text is
   named by it, as `ListRow` is (`UI/list/list_row.rs:105-111`). A gadget
   label exists only for nodes without text (images, progress) and is
   required there. An inline is named by its title.
3. Images carry alt text or `decorative`, which sets `hidden`; no other
   node may be hidden.
4. Headings shift below the host's own: level 1 belongs to the host, a
   gadget's levels clamp to 2..4.
5. Reading order is tree order.
6. The selection speaks through the field's `ActiveOption`
   (`UI/text/text_field.rs:311-333`), with its position; the inline is
   an option before the list's; a grid cell adds "row 2, column 3",
   since `Role::Grid` reaches macOS as an AXTable without columns.
7. A detail pane is a tab stop that scrolls with the arrows while
   focused; the selected item's detail can also go into the active
   option's description, at most 500 characters.
8. Announcements go through a `live` node: polite only, only when the
   text changes, at most once per 2 s per session, 160 characters, only
   while shown. The static text above a collection is announced this way
   when the surface opens and when it changes, and so is the view's one
   `status` node (4.2, Q23). Host announcements ("No results", errors,
   ADR 0012 notices) are never held back by gadget traffic. `Accessible`
   gains a `live` field written like `modal` and `hidden`
   (`UI/a11y.rs:121-136`); accesskit_macos 0.26.3 posts an announcement
   for a node with a value and `live` other than `Off`
   (`accesskit_macos-0.26.3/src/event.rs:236-239`).
9. Gaps become todos tagged `accessibility`.

### 9.11 Guest bounds

Five bounds act before or around the validator. Points 1, 2, 3 and 5
and the `filesystem` hardening of point 4 are in place before any
gadget draws UI: they are step U2, right after the new interface (Q27).
The refusal of blocking imports inside UI calls comes with step U4,
which introduces UI calls [trust 2.8]:

1. **Hostcall fuel bounds what the host copies out of a gadget.**
   wasmtime 49 charges every string and list it lifts from the guest
   against the store's hostcall fuel, 128 MiB by default
   (`WT/runtime/component/store.rs:27`, `:543-565`); the budget starts
   afresh for each lift (each set of arguments of an import call, and
   the results of an export, `WT/runtime/component/func/options.rs:374`),
   so it bounds one copy, not the sum over a call (rw-u2bounds plan
   review, `plans/rw-u2bounds-ledger.md`), and data from the host
   to the guest is not charged (`store.rs:560-562`). A list of a
   million entries can point at one large string, so guest memory does
   not bound the copy. Core never sets it. The host sets 48 MiB per
   store (first value), for every export of the gadget, which must stay
   above the SDK's per-update image budget (32 MiB) plus the tree's text
   cap (2 MiB) plus a margin. Exhaustion fails the lift, which is ADR
   0012's path; with the SDK's own image budget only a gadget that
   bypasses the SDK reaches it.
2. **An epoch deadline bounds guest compute**, so wasmtime stops a guest
   that computes too long. The U0 spike verified it under Winch at
   49.0.5 (`plans/rw-u0guest-findings.md` 1.1 to 1.3 in the logbook):
   `Engine::new` accepts epoch interruption with Winch, a deadline traps
   a guest `loop {}` within one tick and a loop-free call at its entry,
   and the check costs nothing measurable (x0.93 to x1.01 against no
   check). The limits per call, first values: 2 s for every `ui` call,
   `search` and `disable` (`Gadget::stop`), which must be quick, and
   whose expiry ends through the crash path an instance the user is
   turning off anyway; 10 s for `enable` and every `gadget-events` call
   (`describe`, `update`, `stats`). One host ticker thread advances the
   engine's epoch every 50 ms (first value, measured to work), so 2 s is
   40 ticks and 10 s 200; a deadline set relative to the current epoch
   traps up to one tick early. The deadline is absolute in engine
   epochs and the ticker runs while the lane idles, so the host sets it
   before `instantiate`, which runs guest code too, and before every
   export call, on whichever thread makes it; without it the guest
   traps at once (`WT/runtime/store.rs:1107-1109`). A call that runs out
   traps and takes ADR 0012's crash path: after any error of a component
   call wasmtime refuses every later call on that store (6.12), so the
   instance is unusable and the gadget is turned off.
   Wasm fuel was measured as the other mechanism and rejected: it also
   traps under Winch, but costs x1.8 to x2.5 on tree building, the
   matcher and encoding, burns at rates five times apart between kinds
   of code, and does not charge bulk memory instructions by size, so no
   budget matches a wall-time limit. A single bulk memory instruction is
   not interrupted by the deadline either; the memory limit of point 3
   bounds it (256 MiB filled in 13 ms in the spike). The maintainer's
   rule for the case that no time limit worked (02:23: views built
   anyway, a time limit before U7) is moot.
3. **A memory limit bounds guest growth** (`StoreLimits`).
4. **No blocking network or command imports in UI calls** (7.6); the
   deadline does not stop a call that sits in a host import.
   `filesystem` stays allowed, hardened in step U2: `read_file` reads
   regular files only (checked after canonicalising), opens without
   blocking, refuses a dataless (iCloud) file inside UI calls with an
   error that points to a task, and refuses a file over 16 MiB (first
   value). Today it reads any path the allowlist passes with
   `std::fs::read`, with no type or size check
   (`CORE/caps/filesystem.rs:116-124`), so a FIFO blocks the lane.
   Blocking imports in `search`, `execute` and tasks are todo
   `01KQF7H3R969ZKC9G2QMK7FBSR`; R3 removes the network and command
   ones (7.6). Points 2 and 3 are todo `01KWFZ4KKAQ7SPWNM2NCKET1GD`,
   which also carries the hostcall fuel of point 1.
5. **An HTTP response cap bounds what a request brings in**: 16 MiB by
   default (first value); a request's `max_body_size` may lower it, never
   raise it, and a longer body ends in an `http-error`. Today there is no
   cap: the client's default is `u64::MAX` (`CORE/network/http.rs:42`)
   and the capability passes the guest's own `max_body_size` through
   (`CORE/caps/http.rs:227-229`). U2 puts the cap on the blocking
   `http.fetch`; R3's `start-http` has it from the start.

### 9.12 Testing

- **Core:** one test per structural rule and per cap with its outcome;
  cleaning, names, links, paths; the gate (stale version, closed
  session, absent path, dwell, link outside the grant, two gadgets with
  the same path); the dwell's three conditions (a task completion within
  10 s of a keystroke swaps the selected item and Enter 100 ms later is
  dropped; a completion selects another key and Enter 100 ms later is
  dropped; typing then Enter after a `select` in the answering tree
  runs); stamps (a task alone in a call that sleeps and then dismisses
  is dropped; a request started in a call whose batch held only a tick
  and a sleep's completion carries no stamp; a task finishing 2 s after
  Enter with `open-settings` is dropped with a warn record; one test
  per cell of the matrix of 6.5, `to_gadget` included); the inline (the
  highest score wins, a tie goes to a bundled gadget, then by gadget id,
  an inline without the permission is dropped, an unresolved or refused
  inline is not shown and names the gadget in the footer, a refresh
  that changes the inline drops an Enter within 400 ms); the view stack
  (back rebuilds the view with its query and selects the remembered key
  when the first tree holds it, else follows 4.7 and forgets it; input
  before that tree cancels it; the rebuild's `open` has no stamp and
  its `dismiss`, `close`, `open-view` and `set-query` are dropped; an
  `Err` from the rebuild goes one level further; a full stack replaces
  the top; dismiss clears it; `close` at the bottom of a prefix view
  removes the prefix and at a shortcut-opened view dismisses, both only
  with a stamp); opening a prefix view by action, by shortcut and from
  a view writes prefix and query, records prefix activation and clears
  the stack; the prefix rules of 3.1 (each shape rule, a duplicate
  prefix or `NAME` within a gadget fails the enable with its reason, a
  non-bundled prefix under a bundled one fails it, two gadgets with one
  prefix: the bundled one or the first enabled wins and the other
  enables with the conflict on its Settings page); a chain of tasks
  that keeps spawning runs 64 rounds and goes on in the next call;
  identity (a foreign session id and a foreign request id, for
  `cancel` and `take-*`, behave like made-up ones); lift bounds with an
  aliased-string fixture; image path refusals and caps; a 20 KB PNG
  declaring 30 000 x 30 000 pixels refused before allocation; a gadget
  looping in `update` does not block disable or quit; a
  `hostile-ui-gadget` fixture beside
  `RW/crates/torchsnap-core/tests/fixtures/trapping-calls-gadget` returning a cycle, two
  parents, trees over every cap, bidi text, duplicate keys, a refresh
  storm, a swap 50 ms before Enter, a loop and `http` inside `update`.
- **App:** role and label per component with the ADR 0038 helpers; the
  Escape table (pure, one test per cell, hint and action agree); the
  destructive confirmation; each row
  of the key-routing table; focus order; the announcer; screenshots per
  component; the control snapshot's `gadget_view` for end-to-end runs
  behind the control channel's setting.
- **Authors:** an SDK `testing` feature (the gadget turns it on in
  `[dev-dependencies]`) with a harness that drives the gadget scope
  (`Gadget::start`, `search`, `update`, `stats`) and, from U4, a view's
  `open`, `update` and `close` with semantic events, answers task
  requests from fakes, validates every tree with `Caps::HOST`, reports
  cuts, fails the test on any effect dropped for its entry point (6.5),
  runs the dwell rule and the announcer on a test clock, and prints an
  accessibility outline from the host's mapping (11.9). On non-wasm
  targets every wit-bindgen import is an `unreachable!()` stub
  (`wit-bindgen-rust-0.63.0/src/lib.rs:1903-1913`), so the feature
  replaces every capability module of the SDK with a native fake:
  clipboard writes are recorded, `sql-storage` runs on an in-memory
  SQLite, `settings` reads a map, HTTP and command requests are answered
  by the harness, and every other call returns a "not faked in this
  test" error instead of panicking. Fake state belongs to the test's
  thread, since `cargo test` runs tests on parallel threads: it starts
  fresh at `testing::start` and stays until the next `testing::start`
  on that thread, so a test sees across several `testing::open` calls
  what earlier ones stored; `testing::open` never resets it.
  `testing::fakes()` gives a fresh set to a test that drives a view
  without starting a gadget. This needs SDK wrapper modules for all 13
  services in place of today's raw bindgen re-exports
  (`SDK/lib.rs:110-112`). The harness grows with the steps: R1 brings
  the wrapper modules, the fakes and the gadget-scope drivers, R3 the
  request answers, U3 `validate`, `dump` and the inline, U4
  `testing::open`, U6 the answers inside a session.

## 10. Evolution and versioning

### 10.1 Why a pure extension breaks built gadgets today

| # | Cause | Where |
|---|---|---|
| C1 | the package version is in every interface name, so one bump renames all; `@0.3.x` and `@0.4.x` are different semver tracks | `WIT:9`; `wasmtime-environ-49.0.5/src/component/names.rs:180-202`, `:293-318` |
| C2 | types compare exactly: a new case or field breaks old guests even on one track | `wasmtime-49.0.5/src/runtime/component/func/typed.rs:2209-2350` |
| C3 | every export of the world is required | `WIT:987-990`; `Gadget::instantiate` (`CORE/wasm/runtime/engine.rs:182`) |
| C4 | the host registers one world | `CORE/wasm/bindings.rs:22`, `CORE/wasm/runtime/engine.rs:154-166` |

ADR 0026 describes C1 only. An additive import change under a patch bump
would not have broken old gadgets; anything that touches an enum,
variant, record or export does, and the 0.3 WIT has closed types that
already grew (`entry-icon`, `post-action`, `entry-actions`,
`search-response`) [evolution 1].

### 10.2 What to do now and what later

Now, because a built gadget or a manifest bakes it in [evolution 7.1]:

| Item | What |
|---|---|
| Versions until the first promise (L3) | both packages stay at 0.x until the third-party readiness step (U7): `torchsnap:host` and `torchsnap:gadget` ship as 0.4.0 in U1, and every step that changes a package's WIT takes that package's next minor. Each such minor breaks gadgets built against the previous one; no gadget from outside the repository exists (Q31), so the bundled gadgets, the other gadgets of the `gadgets/` workspace and the test fixtures are rebuilt in the same step. Removing the blocking imports in R3 (Q37) is then a minor, not a new major. Both packages become 1.0.0 in U7, the first compatibility promise. With one package (U0 fallback), it follows the same timeline |
| The additive rule, from U7 | within a major only additions: new interfaces, new functions in imported interfaces, new types, new names in the vocabulary, new `extension` kinds. Never a change to an existing record, variant, enum, flags or export. A gadget built for 1.0 then runs on every 1.x host without a translation layer (10.5). An ADR amending 0026 |
| Two packages | `torchsnap:host` (the services, using no gadget type; `website-metadata`'s favicon becomes a plain asset reference) and `torchsnap:gadget` (the model, the exports, the world). The U0 spike confirmed two packages in a `deps/` layout (`torchsnap:gadget` at the root, `torchsnap:host` under `deps/`): `wasm-tools component wit`, the SDK-style `generate!` and the host `bindgen!` accept the WIT of 13 and build. One package also works through all three and stays a fallback (`plans/rw-u0spike-findings.md` items 6 and 10). Three consequences for U1. The SDK's `generate!` needs `generate_all` (or a `with:` entry per interface) as soon as the world uses interfaces of a second package; without it the macro stops with ``missing with mapping for the key `torchsnap:host/logging@1.0.0` ``. The SDK's `build.rs` watches the whole WIT directory, not the single file `wit/torchsnap-gadget.wit` it watches today. An interface name must not be a WIT keyword: `future` is rejected with `expected an identifier or string, found keyword` |
| `website-metadata` on the linker | the host registers `website-metadata` for every gadget and checks the manifest grant at the call, as it does for `requests`: `requests` uses its types (`use website-metadata.{...}`), and the host's `bindgen!` then requires `website-metadata::Host` for `add_to_linker` (the spike's first compile failed on the missing impl) |
| Open shapes | the tree of 5.3; typed events, effects and subscriptions with an `extension` case; records that may grow end in `props` |
| Only `lifecycle` required | `enable` and `disable` are the one required export. Every other export is optional on the host side, loaded with bindgen's per-interface `Indices::new` (`wasmtime-internal-wit-bindgen-49.0.5/src/lib.rs:706-757`); the SDK world exports all of them, with defaults where the gadget writes nothing. The spike confirmed it with a `test:lifecycle-only` component: the whole-world `Gadget::instantiate` fails on it (``no exported instance named `torchsnap:gadget/search@0.3.0` ``), while building an `InstancePre` and then each export interface's `GuestIndices::new` finds `lifecycle`, reports the absent ones, and `enable()` returns `Ok`. The host keeps `None` for an absent interface, matching that text or asking `component.get_export_index(None, name)` first. The fixture's own `generate!` needs `generate_all` (`plans/rw-u0spike-findings.md` item 3) |
| `level` | the manifest field and its refusal, in the first release that knows it |
| Vocabulary file | and its conformance test (5.4) |
| Manifest parse order | `[gadget]` with `api` and `level` first, then the settings page, so a version mismatch is reported before a page error (today an unknown settings item fails `Manifest::parse` first, `CORE/wasm/manifest/settings_page.rs:264-282`) |
| Fail-closed gate | match (package, interface) for every `torchsnap:*` package and reject an unknown one; skip only `wasi:*`. Today the gate sees only the `torchsnap:gadget/` prefix (`CORE/wasm/interface_gate.rs:31`, `:91-94`), and a call without a provisioned cap panics the host (`CORE/caps/mod.rs:51-61`) |
| WIT compatibility check, from U7 | a test that compares the WIT with the copy of the last released WIT kept beside it and fails on any change other than an addition within the same major (10.5) |

Later, host-only or additive:

| Item | When |
|---|---|
| Translation of older gadgets after a break | nothing is fixed: breaks are avoided, and whether and for how long older gadgets get a translation layer is decided when a break is really due (Q33) |
| Probe the world from the component's exports, a table of supported versions, `api` as a range (same major, gadget minor at most host minor) | with the first 1.x minor |
| `supports(feature)` import; two-step trapping stubs for unknown imports | when a gadget needs them. The stubs are a second step: a plain `instantiate_pre` first, and only when its link fails `Linker::define_unknown_imports_as_traps`. Applied first, the helper looks names up exactly and stubs a whole instance whose version the host did not register under that exact name, so a gadget that links today would trap on a function the host has (`plans/rw-u0spike-findings.md` item 7) |
| Interning of kind strings | if a measurement says the strings cost too much |
| `normalize(tree, level)` | identity until a meaning changes |
| WASI 0.3 | an additive registration of names for the synchronous p3 functions. An async p3 import (tested with `monotonic-clock.wait-for` only) needs the async call path and an async-lifted export, which 7.4 rules out; such a gadget fails to instantiate synchronously with ``store configuration requires that `*_async` functions are used instead``. Enabling `component-model-async` changes nothing for the p2 path (one p2 gadget ran). Async p3 imports stay out of the sync path, p3 stays unregistered until a gadget needs it, and the interface gate keeps skipping `wasi:*` (`plans/rw-u0spike-findings.md` item 9) |

### 10.3 The interfaces of 0.3 and where they go

The target world of section 13; the step that moves each one is in
14.2.

| 0.3 | Target |
|---|---|
| `logging`, `clipboard`, `sql-storage`, `frecency`, `settings`, `opener`, `filesystem`, `assets`, `platform`, `path-resolver` | `torchsnap:host`, unchanged in shape |
| `http`, `command` | `torchsnap:host`; their records move to the type-only `http-types` and `command-types`; the blocking `fetch` and `run` go in R3, replaced by `requests.start-http` and `start-command` (7.6) |
| `website-metadata` | `torchsnap:host`; the favicon as a plain asset reference; the `blocking` lookup mode goes in R3 |
| new | `requests` in `torchsnap:host` (R3) |
| `types` | gone in R6; icons and action slots are tree properties |
| `lifecycle` | `enable`, `disable` only, required (U1) |
| `on-setting-changed`, `shortcut-pressed`, `tasks.run-task`, `messaging.handle-message` | U1 moves the first two to the optional `setting-events` and `shortcuts`; R3 replaces all four by the optional `gadget-events` export; R6 removes the old ones |
| `search` | `entries` goes with the published catalog (R4); `search` answers in the open tree with an optional inline (U3, R5); `execute` becomes `gadget-events` `action` (R6) |
| new in `torchsnap:gadget` | `tree`, `ui-types`, `ui` (export), `ui-host` (import), `gadget-events` (export), `catalog` (import) |

Package rule: no package uses a type from the other, and an export whose
signature uses a type lives in the package that defines it. That is why
a request's outcome is read with `requests.take-*` (a `torchsnap:host`
import) rather than carried in the `completed` event (a
`torchsnap:gadget` type): the event would otherwise carry `http-response`
across packages. With one package, the outcome could ride in the event
as the runtime part proposed.

### 10.4 What ADR 0026 becomes

It stays the user-facing refusal and keeps its wording [evolution 6]:
the parse order of 10.2; until both packages reach 1.0 in U7 the check
stays today's exact track (wasmtime matches a `0.4.x` import only to
`0.4.x`, `wasmtime-environ-49.0.5/src/component/names.rs:293-318`), and
from 1.x it becomes "same major and gadget minor at most host minor".
A gadget built against a newer `torchsnap:host` minor does not fail to
link by itself on an older host of the same major: wasmtime finds the
older `1.x` name by its semver track
(`wasmtime-environ-49.0.5/src/component/names.rs:180-202`, `:293-318`),
so only a function the older host lacks fails the link, and
`from_linker_error` reports that as "needs a newer Torchsnap" too. The
`api` check, which runs before linking, is the guard;
When a gadget's export types do not match, wasmtime fails in
`GuestIndices::load`, not in `GuestIndices::new`, with text that names
neither interface nor function (`type mismatch with results: expected
enum of 5 names, found 4 names`; for a record change it names the field
path but still no interface). The host therefore loads every export
interface by interface and wraps each `load` with a context naming the
interface (`export torchsnap:gadget/lifecycle`); the `api` check of the
manifest runs first and catches the common case before any type check.
A newer minor of a host interface fails at link time with a text that
names instance and function (``component imports instance `torchsnap:host/foresight@1.1.0`, but a
matching implementation was not found in the linker: instance export
`ahead` has the wrong type``).
Matching is per called function, so a gadget built against 1.1.0 that
calls only functions 1.0.0 also has runs on a 1.0.0 host, and "needs a
newer Torchsnap" fires only for a gadget that really calls something the
host lacks (`plans/rw-u0spike-findings.md` items 2, 7 and 8).
`HOST_GADGET_API` becomes a table of supported
(package, major, max minor); `from_linker_error` reads the package from
the failing name; `api` is the major.minor of `torchsnap:gadget`, and a
test asserts it moves with either package; `level` is a second number
with the same wording; the stamp tool writes `api` always and `level`
only when absent.

### 10.5 Growth paths, and what counts as a break

Within a major only additive changes are made, and a gadget built for an
earlier minor keeps running without a translation layer. wasmtime binds
a guest's import `torchsnap:host/x@1.0.0` to the newest `1.x` the host
registered (`wasmtime-environ-49.0.5/src/component/names.rs:139-172`,
`:180-202`, `:293-318`), and a host interface may offer more functions
than the guest imports (`wasmtime-49.0.5/src/runtime/component/matching.rs:154-174`;
`findings.md`, 2026-11-20T01:24). The U0 spike ran it for one minor
step: a gadget built against `torchsnap:host@1.0.0` and
`torchsnap:gadget@1.0.0` instantiates and calls the host on a host
registered at 1.1.0, which adds an import interface, a function in an
imported interface and an optional export interface; likewise an
`@0.3.0` gadget on a host that imports one more interface at `0.3.1`.
"Every 1.x host" extrapolates from that one step, and it holds only
while the host loads every export other than `lifecycle` per interface
(10.2). A new case in an enum and a changed result or field type under
an unchanged name both fail at instantiate, which is why the build check
below exists (`plans/rw-u0spike-findings.md` items 1, 2, 4 and 8).

**Does adding one more option to a list break old gadgets?** Yes, if
the list is a WIT `enum`, `variant` or `flags`: wasmtime compares the
number of cases exactly when it links a gadget
(`wasmtime-49.0.5/src/runtime/component/func/typed.rs:2257` for
variants, `:2300` for enums, `:2331` for flags), so a gadget built
against three cases does not load on a host with four. Example: were
the surface a plain `enum surface { launcher }`, adding `panel` later
would stop every gadget built before from loading. So everything that
will grow is open by design:

- node kinds and their properties are names and property lists (5.3):
  a new component is a new name, never a new case;
- events, effects and subscriptions have an `extension` case from the
  first release: a new kind added after 1.0 travels as
  `extension { kind: "..", .. }`, which an old gadget never receives
  unless it asked for it;
- records that may grow end in `props: list<prop>`.

The surface is an example. While the launcher is the only one, the WIT
names no surface at all. When panels come (3.4), `open-request` and
`view-request` gain a `surface` property in their `props` and
`ui.describe`'s `view-info` gains the places a view may appear in its
`props`, or the panel arrives as an `extension` effect and a new
optional function; either way no existing type changes. Before the
first promise it may also be a typed field, since 0.x minors are
rebuilt in lockstep.

A new option after the promise is therefore a new name or an extension
kind, never a new case. The closed types that remain are those that
never grow: the property value kinds (`value`), `logging.level`,
`sql-value`; `http-method`, `platform.os` and `platform.arch` already
end in `other(string)` (`WIT:282-290`, `:610-621`). The capability
error variants of 0.3 (`clipboard-error`, `opener-error`, `http-error`,
`fs-error` and the rest) are closed and could grow; before U7 each one
gets an `other(string)` case or is confirmed final.

The paths:

- New component or property: a vocabulary entry, a `level` bump, an SDK
  builder. No WIT change.
- New event, effect or subscription kind: an `extension` kind
  in the vocabulary file and a `level` bump. The host sends an event
  kind only to a gadget that subscribed to it or put the action in its
  tree.
- New host service: a new interface in `torchsnap:host@1.n`. Old gadgets
  run; a gadget calling it on an older host fails to link with a name
  `from_linker_error` turns into "needs a newer Torchsnap".
- New area of the API: an optional export interface in
  `torchsnap:gadget@1.n`.
- A break: avoided. If one is ever due, it is a new major, and what
  happens to older gadgets is decided then.

**The build check.** From U7, a test compares the WIT with a copy of the
last released WIT kept beside it (proposed: `wit/released/` in the
SDK) through `wit-parser` and fails when an interface, function, type,
field, case or name of the released major changed or vanished.
Additions pass. A release copies the WIT into that directory.

### 10.6 The spike before the ADR

A throwaway test in the host crate, run before the 1.0 ADR is accepted
[evolution 9]. Done (U0): the results are in 10.2, 10.4 and 10.5 and in
`plans/rw-u0spike-findings.md`. Items: (1) an `@0.3.0` component on a
host edited to `0.3.1` with one new import interface runs; (2) a new
case in `post-action` fails at `GuestIndices::load` with a text that
names no interface; (3) a component exporting only `lifecycle` loads
with the others absent (a fixture in a package of its own,
`test:lifecycle-only`, whose `generate!` is given the shipped WIT
directory and its own, since `path` takes a list,
`wit-bindgen-rust-macro-0.63.0/src/lib.rs:76`, `:250-260`, and needs
`generate_all`); (4) an `@1.0.0` guest runs on a `1.1.0` host; (5) two
bindgen worlds in one linker, and old names registered through
`add_to_linker_instance` (the new world's `logging` under the old
instance name serves a 0.3.0 fixture; only a changed type needs its own
host implementation, and the same world registered twice fails with
``map entry `enabled` defined twice``); (6) a `deps/` layout builds in the
SDK `generate!` and the host `bindgen!`; (7) two-step trap stubs; (8) a
type change under an unchanged export name fails at
`GuestIndices::load`; (9) WASI p3 imports in the sync call path. A
translation layer for older gadgets (10.2 "Later") would be cheap on the
import side; nothing of it is needed before U7. The spike also showed
that a built component imports only what its code calls: a gadget that
calls only `requests.start-sleep` imports neither `http-types` nor
`command-types`, so the gate sees those type-only interfaces only in a
gadget that calls a request function using their records (13).

## 11. The author API

This section shows the author API as it stands once R1 (gadget state as
a value) has landed, which is what the examples of section 12 use.
11.3 ends with the interim shape that gadgets use between U1 and R1.

### 11.1 Five words

| Word | What it is | Crosses the WIT as |
|---|---|---|
| message | a value of a gadget-defined type | an encoded string inside an action, or in `notify`; a task's or timer's message never crosses |
| action | a labelled slot on a result, an inline, an item, a cell or an empty state, carrying a message | slot properties in the tree |
| effect | a request to the host about the gadget's own UI | `list<effect>` |
| subscription | a standing request for events | `list<subscription>`, keys and intervals only |
| session | one open view: a model, its last tree, its subscriptions | a host-minted `session-id` |

| Gadget code | Receives | Answers with |
|---|---|---|
| `Gadget::start` | the start context | the gadget value and a `Cmd` |
| `Gadget::search` | the query | rows, an optional inline view, and a `Cmd` |
| `Gadget::update` | an action on a result or the inline, a settings action, a setting change, a shortcut, a scheduled task, a gadget-scope task's message | a `Cmd`: effects and tasks |
| `Gadget::stats` | a settings `stats` item's id | its rows |
| `View::open` | the gadget value and an open request | the model and a `Cmd` |
| `View::update` | the gadget value and an event | a `Cmd` |
| `View::view` | the model only | a tree |
| `View::subscriptions` | the model only | subscriptions |

`search` stays one call per keystroke for every active gadget, separate
from sessions: folding it into sessions would keep N live models and N
trees for a query where one gadget answers [api 2.2].

### 11.2 Where the types live

The model crate `torchsnap-gadget-ui` holds the tree, builders, `View`,
`ViewInfo`, `Cmd`, `Sub`, `Event`, `Effect`, `OpenRequest`,
`ViewRequest`, `Scored`, `ScoredInline`, `SearchResponse`,
`RequestError`; native gadgets use it from core. U1 creates it with
`Cmd`, `Effect`, `ui::Key`, `Prop` and `Value`, `ViewRequest`,
`Scored`, `SearchResponse`, `Actions`/`Action`/`Slot`, `Icon` and
`ui::Item` with private fields and its final builder (11.10), so the
rows gadgets build from U1 on need no second source change when R5
moves them into the tree; U3 adds the tree, the other builders and the
validator, U4 `View`, `ViewInfo`, `Event`, `Sub` and `OpenRequest`. The
SDK holds `Gadget`, `GadgetEvent`, `StartContext`, `StatsReply`, the
async helpers (`http::fetch_async`, `command::run_async`,
`website_metadata::lookup_async`, `time::sleep`), `notify`,
`to_gadget`, the wiring macro `define_gadget!` and the `testing`
harness, and re-exports the model crate in its prelude. `Gadget` is
SDK-only because native gadgets keep core's own trait (11.8).

The crate starts in `gadgets/gadget-ui/` as a member of the gadgets
workspace and a path dependency of `torchsnap-core` in the root
workspace; the U0 spike built it that way with `serde`,
`unicode-segmentation` and `nucleo-matcher 0.3.1` for the host target
and for `wasm32-wasip2`, and the root `exclude = ["gadgets"]` needed no
change (`plans/rw-u0spike-findings.md`, "The model crate"). Both
workspaces build it with their own profile and lockfile, so a
dependency bump lands in both lockfiles (`just audit-crates` covers
both).

### 11.3 The `Gadget` trait and the search response

```rust
/// A WASM gadget's state and its gadget-wide behaviour. The SDK keeps the
/// one value `start` returns for as long as the gadget is enabled and
/// hands it to every call below, and to every view as its `Context`.
pub trait Gadget: Sized + 'static {
    /// What actions on results and on the inline view carry, what
    /// gadget-scope tasks deliver, and what a view sends with
    /// `to_gadget`. Encoded like today's `Search::Command`.
    type Msg: Serialize + DeserializeOwned + 'static;

    /// Prefixes behind which `search` answers, with the prefix passed as
    /// `matched_prefix`. Read once by the host through
    /// `gadget-events.describe` after `start`, before any query, and
    /// checked against the prefix rules of 3.1.
    const PREFIXES: &'static [&'static str] = &[];

    /// The host enabled the gadget. Answers at once; work that waits is a
    /// task. `Err` keeps the gadget off and shows the text in Settings.
    fn start(ctx: StartContext) -> Result<(Self, Cmd<Self::Msg>), String>;

    /// The host disables the gadget. It has cancelled the gadget's
    /// requests, and the SDK has dropped its tasks, before this runs.
    fn stop(self) {}

    /// Everything gadget-wide that is not a search (`GadgetEvent`).
    fn update(&mut self, _event: GadgetEvent<Self::Msg>) -> Cmd<Self::Msg> {
        Cmd::none()
    }

    /// Every keystroke without a prefix, and behind one of `PREFIXES`;
    /// never for a query routed to a view. It answers from the state at
    /// once; a task it starts may end in `Cmd::refresh_search()`. The
    /// host honours no effect from here, only tasks (6.5).
    fn search(&self, _query: &str, _matched_prefix: Option<&str>) -> (SearchResponse<Self::Msg>, Cmd<Self::Msg>) {
        (SearchResponse::nothing(), Cmd::none())
    }

    /// Rows for a settings page `stats` item, by the item's `message`
    /// value in the manifest.
    fn stats(&self, item: &str) -> Result<StatsReply, String> {
        Err(format!("gadget has no statistics: {item}"))
    }

    /// Timers and host events at gadget scope (R3).
    fn subscriptions(&self) -> Sub<Self::Msg> {
        Sub::none()
    }
}

#[non_exhaustive]
pub enum GadgetEvent<M> {
    /// An action the user ran on one of this gadget's results or its
    /// inline view, a gadget-scope task's or timer's message, or
    /// `to_gadget` from one of its views.
    Msg(M),
    /// A settings page `action` item ran; its `message` value from the
    /// manifest (the host asked for confirmation first where the item
    /// says so).
    SettingsAction(String),
    /// One of the gadget's settings changed.
    Setting { key: String, value: serde_json::Value },
    /// A global shortcut from `[[shortcuts]]` was pressed.
    Shortcut(String),
    /// A scheduled task from `[[tasks]]` is due.
    Scheduled(String),
}

/// Host facts at start. Empty for now; a later host adds fields.
#[non_exhaustive]
pub struct StartContext {}

pub struct SearchResponse<M> {
    /// `None`: the gadget does not take part in this query. `Some` replaces
    /// the rows it sent before for this query; an empty list removes them.
    pub results: Option<Vec<Scored<M>>>,
    /// Drawn above the result list when its score is the highest of all
    /// inlines; needs the `inline-view` permission (3.2).
    pub inline: Option<ScoredInline<M>>,
}

impl<M> SearchResponse<M> {
    pub fn nothing() -> Self;
    pub fn results(results: Vec<Scored<M>>) -> Self;
    /// An inline view and no rows.
    pub fn inline(inline: ScoredInline<M>) -> Self;
    pub fn with_inline(self, inline: ScoredInline<M>) -> Self;
}

/// A row and its rank. Built with `ui::item(key, title)...scored(score)`.
pub struct Scored<M> {
    pub score: u32,
    pub item: ui::Item<M>,
}

/// An inline view and its rank among other gadgets' inlines, 0 to 1 000
/// (3.2). Built with `ui::inline(key, title, content)...scored(score)`.
pub struct ScoredInline<M> {
    pub score: u32,
    pub inline: ui::Inline<M>,
}

/// Rows for a settings page `stats` item, in order; `gadget-events.stats`
/// returns them as `list<stat-row>`.
pub struct StatsReply { /* (label, value) rows */ }

impl StatsReply {
    pub fn new() -> Self;
    pub fn row(self, label: impl Into<String>, value: impl Into<String>) -> Self;
}

/// One view as `ui.describe` reports it (`view-info`, 13). The wiring
/// builds it from each view's constants; native gadgets return it from
/// `ErasedUi::describe` (11.8).
pub struct ViewInfo {
    pub name: &'static str,
    pub prefix: Option<&'static str>,
    pub record_frecency: bool,
}
```

How the calls map onto the WIT (13): `start` and `stop` are
`lifecycle.enable` and `disable`; `PREFIXES` is what
`gadget-events.describe` returns; `update` is `gadget-events.update`,
which carries a batch of events and returns the effects of all of them;
`stats` is `gadget-events.stats`; `search` is `search.search`. The SDK
keeps the gadget value in a `thread_local!` cell, takes it out for each
call and puts it back, so a `notify` or a view call made from inside
does not double-borrow.

**The interim shape, U1 to R1.** Until R1, gadgets keep today's traits
(`Lifecycle`, `Search`, `Messaging`, `TasksGuest`, `SDK/lib.rs:72-92`)
with U1's changes: `Search::execute` and `Lifecycle::shortcut_pressed`
return `Result<Cmd<Never>, String>` (effects, no task, since nothing
could receive a task's message), `search` returns
`SearchResponse<Command>` with `Scored` rows built by
`ui::item(key, title)...scored(score)`, and `impl_noop_search!` (the
name decided by the lead, O2) stubs the `search` export for a gadget
without results, in the pattern of `impl_noop_messaging!`
(`SDK/lib.rs:188-209`); from R1 the `Gadget` trait's default replaces
it. `ScoredEntry<C>`
stays one release as a deprecated struct with `From<ScoredEntry<C>> for
Scored<C>`; `PostAction` the same with `From<PostAction> for Cmd<M>`
(`Dismiss` is `Cmd::dismiss()`, `OpenSettings` is
`Cmd::open_settings()`, `Nothing` and `KeepOpen` are `Cmd::none()`).

### 11.4 The `View` trait

```rust
/// One kind of view a gadget can open: a model the SDK keeps per open
/// session, a function from events to effects, and a function from the
/// model to a tree.
///
/// The host owns the query field, selection, scroll, focus, Escape and
/// the footer. A view never sees a key or a pixel size; it is told what
/// the user did and answers with a new tree and effects.
///
/// Per call from the host the SDK runs `update` once per waiting event,
/// in order, then `view` and `subscriptions` once, and sends the tree only
/// if it changed.
pub trait View: Sized + 'static {
    /// The view's name; `ViewRequest` and the host's routing use it.
    const NAME: &'static str;

    /// Typing this prefix opens the view. Read once by the host through
    /// `ui.describe` after the gadget is enabled, before any query, and
    /// checked against the prefix rules of 3.1.
    const PREFIX: Option<&'static str> = None;

    /// Whether the host records frecency for this view's items when one
    /// of their actions runs (9.6).
    const RECORD_FRECENCY: bool = false;

    /// What the view shares with the rest of its gadget, given to `open`,
    /// `update` and `close`: the gadget value (`Gadget`) for a WASM gadget,
    /// a shared handle owned by its `ViewHost` for a native one. `view`
    /// does not get it: a tree is a function of the model alone.
    type Context: 'static;

    /// The view's messages. They ride in the tree as action payloads and in
    /// `notify`, so they are encoded like `Gadget::Msg`. A view may share
    /// its gadget's `Msg` or have its own, for messages that mean nothing
    /// outside it. A variant that only a task or a timer produces can be
    /// `#[serde(skip)]`.
    type Msg: Serialize + DeserializeOwned + 'static;

    /// Build the model. Runs again when the view stack goes back to this
    /// view (3.3), so it must be cheap; that rebuild carries no stamp and
    /// the host drops every effect from it but `show_message` and tasks.
    /// `Err` opens nothing; the host shows the text with the gadget's name.
    fn open(context: &Self::Context, request: OpenRequest) -> Result<(Self, Cmd<Self::Msg>), String>;

    /// React to one event.
    fn update(&mut self, context: &Self::Context, event: Event<Self::Msg>) -> Cmd<Self::Msg>;

    /// The whole view. Large lists are windowed by the SDK and the host;
    /// the view returns the whole list.
    fn view(&self) -> ui::Node<Self::Msg>;

    /// What the session listens to while the model is as it is.
    fn subscriptions(&self) -> Sub<Self::Msg> {
        Sub::none()
    }

    /// The session ended and still reaches the gadget (not after a crash).
    /// The host has cancelled its requests; the SDK has dropped its tasks.
    fn close(self, _context: &Self::Context) {}
}
```

### 11.5 Requests and events

Every view is a launcher view (3.1), so neither request names a place.

```rust
#[derive(Debug, Clone)]
pub struct OpenRequest {
    /// Free text from the `ViewRequest` that opened the view, such as an item id.
    pub argument: Option<String>,
    /// The launcher's text after the prefix.
    pub query: String,
}

impl OpenRequest {
    /// For tests.
    pub fn new(query: impl Into<String>) -> Self;
    pub fn with_argument(self, argument: impl Into<String>) -> Self;
}

/// A request to open one of the calling gadget's own views. Typed, so a
/// gadget can only name a view it defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewRequest { /* view, argument, query */ }

impl ViewRequest {
    pub fn new<V: View>() -> Self;
    pub fn argument(self, argument: impl Into<String>) -> Self;
    /// The query to open with; for a prefix view the host writes the prefix
    /// and this text into the field, as if typed (3.3).
    pub fn query(self, query: impl Into<String>) -> Self;
}

#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum Event<M> {
    /// The launcher's text after the prefix. Coalesced.
    Query(String),
    /// The resting selection (an item or the inline), when subscribed.
    /// Also the first after open, and one the host moved because a new
    /// tree removed the selected key.
    Selected { item: Option<ui::Key> },
    /// A subscribed setting changed.
    SettingChanged { key: String, value: serde_json::Value },
    /// An action the user ran, a timer, a `notify`, or a task's output.
    Msg(M),
}
```

### 11.6 `Cmd`, `Effect` and `Sub`

```rust
/// What gadget code asks the host to do, and the tasks it starts. A
/// value, so tests assert on it.
#[must_use]
pub struct Cmd<M> { /* effects in order, tasks by key */ }

impl<M> Cmd<M> {
    pub fn none() -> Self;
    pub fn batch(commands: impl IntoIterator<Item = Cmd<M>>) -> Self;

    // The host's own UI; where each is honoured is the matrix of 6.5.
    pub fn dismiss() -> Self;
    /// In a view: what Escape on an empty query does at this level (3.3),
    /// usually back one level of the view stack.
    pub fn close() -> Self;
    pub fn open_view(request: ViewRequest) -> Self;
    pub fn open_settings() -> Self;
    pub fn show_message(text: impl Into<String>) -> Self;
    pub fn set_query(text: impl Into<String>) -> Self;
    pub fn select(stop: impl Into<ui::Key>) -> Self;

    // Gadget scope (R3).
    /// Ask this gadget's `search` again for the current query.
    pub fn refresh_search() -> Self;
    /// A failure after `start`, shown in Settings under the switch (Q38).
    pub fn report_problem(text: impl Into<String>) -> Self;
    // From a view, `torchsnap_gadget_sdk::to_gadget::<G>(msg) -> Cmd<M>`
    // delivers `msg` to `Gadget::update` in the same guest call, after the
    // view's `update`, with the stamp of the view's batch (6.5). It is an
    // SDK function because the model crate does not know the SDK's
    // `Gadget` trait.

    // Async work (R3 at gadget scope, U6 in views).
    /// Run `work` for its owner and deliver its output as a message, at
    /// the completion's place among the owner's events (7.2). A task under
    /// a key that is still running is dropped and replaced; a dropped task
    /// never delivers, and its requests are cancelled. `work` owns what it
    /// needs and cannot borrow the model.
    pub fn task(key: impl Into<String>, work: impl Future<Output = M> + 'static) -> Self;
    /// Run `work` without a message: for work whose result lands in a
    /// capability (rows stored in SQL). It changes no model or tree and
    /// returns no effects; an `Err` is written to the gadget's console as a
    /// warn record naming `key`. Keys and replacement as for `task`.
    pub fn run(key: impl Into<String>, work: impl Future<Output = Result<(), String>> + 'static) -> Self;
    pub fn cancel(key: impl Into<String>) -> Self;

    // For tests.
    pub fn effects(&self) -> &[Effect];
    pub fn task_keys(&self) -> impl Iterator<Item = &str>;
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Dismiss,
    Close,
    OpenView(ViewRequest),
    OpenSettings,
    ShowMessage(String),
    SetQuery(String),
    Select(ui::Key),
    RefreshSearch,
    ReportProblem(String),
    /// A kind the typed cases do not cover, sent as the WIT's `extension`.
    Extension { kind: String, args: Vec<ui::Prop> },
}

/// What a session or the gadget keeps receiving.
pub struct Sub<M> { /* keyed entries */ }

impl<M> Sub<M> {
    pub fn none() -> Self;
    pub fn batch(subscriptions: impl IntoIterator<Item = Sub<M>>) -> Self;
    /// `msg` every `interval`, while declared.
    pub fn every(key: impl Into<String>, interval: Duration, msg: M) -> Self
    where
        M: Clone;
    /// `Event::Selected` for the view's selection stops.
    pub fn selection() -> Self;
    /// `Event::SettingChanged` for one key of the gadget's namespace.
    pub fn setting(key: impl Into<String>) -> Self;
}
```

Awaitable inside a task: `http::fetch_async(request)`,
`command::run_async(binary, options)`,
`website_metadata::lookup_async(domain)`, `time::sleep(duration)`, each
returning `Result<_, RequestError<E>>` where it can fail.
`notify::<V>(&msg)` sends to every open session of `V`.

The constructors compile in every entry point; where an entry point
cannot honour one (the matrix of 6.5) it is dropped with a warn record,
and the SDK's `testing` harness fails the test on such a drop, so an
author learns it from a test (9.12).

### 11.7 Wiring

```rust
struct Calculator { /* settings, see 12.1 */ }
define_gadget!(Calculator, views: [CalcView, EntryView]);
```

One macro wires a gadget: `define_gadget!(Bangs)` for a gadget without
views, `define_gadget!(X, views: [..])` for one with views. It
implements every export by forwarding to the `Gadget` impl, so a gadget
writes no stub for what it does not use: the trait's defaults answer.
`gadget-events.describe` returns `Gadget::PREFIXES`. The `ui` export
covers the listed views, whose `Context` is the gadget type: `describe`
returns each view's `NAME`, `PREFIX` and `RECORD_FRECENCY`; `open`
routes by `V::NAME`; the macro keeps each session's model, tasks, last
subscriptions, last tree hash and sent image keys in a `thread_local`
map by session id, runs the loop of 6.1 and the executor of 7.2,
encodes the result and drops the session's entries on `close`. Without
views, `ui.describe` returns an empty list and `ui.open` an error,
since the SDK world exports `ui` and `export!` needs an impl of each
interface (today's `define_gadget!` wraps `export!`,
`SDK/lib.rs:170-175`). On the host, every export but `lifecycle` is
optional. U4 adds the `views:` part; until then the macro takes the
gadget alone.

### 11.8 Native gadgets

```rust
/// Core's host for one native view type. Owns the context and the session
/// map and implements the erased calls the lane makes, with the same
/// loop and window slicer as the SDK and a task driver of its own.
pub struct ViewHost<V: View + Send> { /* Arc<V::Context>, sessions by id */ }

impl<V: View + Send> ViewHost<V>
where
    V::Context: Send + Sync,
    V::Msg: Send,
{
    pub fn new(context: Arc<V::Context>) -> Self;
    /// Send `msg` to every open session of `V`, from any thread.
    pub fn notify_all(&self, msg: V::Msg);
}

pub trait ErasedUi: Send + Sync {
    /// `NAME`, `PREFIX` and `RECORD_FRECENCY` of each view.
    fn describe(&self) -> Vec<ViewInfo>;
    fn open(&self, session: SessionId, request: OpenRequest) -> anyhow::Result<ViewUpdate>;
    fn update(&self, session: SessionId, events: Vec<UiEvent>, state: HostState) -> anyhow::Result<ViewUpdate>;
    fn close(&self, session: SessionId);
}

pub trait Gadget: ErasedSearch {
    // ... as today (`CORE/gadgets/mod.rs:123-192`)

    /// The gadget's views; `None` for a gadget without any.
    fn ui(&self) -> Option<&dyn ErasedUi> {
        None
    }
}
```

A blanket impl as for `Search` (`CORE/gadgets/mod.rs:233-248`) cannot
work, because it is stateless and sessions need a home; the gadget holds
a `ViewHost` and returns it from `ui()`. The WASM bridge implements
`ErasedUi` over the `ui` export and returns it only when the component
exports `ui`. A native `update` may block on its own storage; it runs on
the lane, never on the main thread.

Native tasks do not run on the executor of 7.2, which rests on
WASM-only facts: thread-local state on one thread, and wake-ups only
inside a guest call. A lane drain runs on any thread of core's blocking
pool, and a native task awaits a capability object directly on core's
runtime, whose waker fires on a runtime worker. So `ViewHost` drives
tasks itself: each `Cmd::task` or `Cmd::run` of a native view is a
`Send` future (a bound only native views carry) spawned on core's
runtime; its output is queued into the session's lane as a host-side
completion that carries the message, and the lane hands it to `update`
like `completed` in WASM; a replaced key or a closed session calls
`JoinHandle::abort`. Keys, owners and ordering are those of 7.2; the
code is not.

Native `execute` returns a core-only outcome, `NativeOutcome`, new in
U1 (core has no such type today), which keeps the built-in commands'
host effects (Quit, Show Settings, Show Devtools,
`CORE/gadgets/commands.rs:79-84`) beside the effects, so no gadget ever
gains them:

```rust
pub struct NativeOutcome {
    pub effects: Vec<Effect>,
    /// Today's `HostEffect` (`CORE/gadget_host.rs:164-171`), built-in gadgets only.
    pub host: Option<HostEffect>,
}
```

### 11.9 Testing a view

```rust
#[test]
fn typing_an_expression_shows_its_result_first() {
    let calculator = testing::start::<Calculator>().expect("the calculator starts");
    let mut session = testing::open::<CalcView>(&calculator, OpenRequest::new("")).expect("the view opens");
    session.query("6*7");
    let inline = session.tree().inline().expect("the current result");
    assert_eq!(inline.title(), "42");
}

#[test]
fn copying_a_result_dismisses_the_launcher() {
    let calculator = testing::start::<Calculator>().expect("the calculator starts");
    let mut session = testing::open::<CalcView>(&calculator, OpenRequest::new("6*7")).expect("the view opens");
    let cmd = session.run_slot("result", Slot::Primary);
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}
```

`testing::start::<G>()` runs `Gadget::start` against the native fakes
of 9.12, with an in-memory SQL database that has the manifest's
migrations applied (proposal); `testing::search`, `testing::update` and
`testing::stats` drive the gadget scope and return what the host would
get. The fakes stay as they are across `testing::open` calls until the
next `testing::start` (9.12). `testing::open` validates every tree with
`Caps::HOST`; `session.query(text)` sends a `query-changed` event and
`session.run_slot(key, slot)` runs the slot of the stop with that key
as the user's action, each returning the `Cmd` of that call; and
`session.tree()` answers questions about the last tree (`inline()`,
`list(label)`, `item_titles()`, `item_keys()`).
`testing::clipboard_text()` reads what the fake clipboard holds, and
`testing::http_ok(body)` builds a 200 response with that body for the
`answer_http` calls below.
`session.pending()` lists the requests the session's tasks wait on and
`session.answer_http(response)` resolves the oldest, so a test walks a
task step by step without a network; at gadget scope
`testing::pending(&gadget)` lists the gadget's waiting requests, and
`testing::answer_http(&mut gadget, response)` resolves the oldest,
runs the task to its message and `Gadget::update`, and returns the
`Cmd`. `session.outline()` prints role, name, state and position as the
host derives them. Three tests every gadget gets from the harness's own
suite: a batch of a completion followed by an action sees the model the
task's message produced (7.2); a task returned from `open` or `start`
issues its start inside that call; and a message whose `update` spawns
a task that finishes at once is handled in the same call, up to the
64 rounds of 7.2.

### 11.10 Builders

Every builder of the model crate, proposed; the examples of section 12
use these and no others. Every builder also has `.key(k)`,
`.when(condition, f)` and `.when_some(option, f)`, and converts into
`ui::Node<M>` with `.into()`.

| Kind (4) | Constructor | Modifiers |
|---|---|---|
| `stack` | `ui::vstack()`, `ui::hstack()` | `.gap(ui::Gap)`, `.align(ui::Align)`, `.child(node)`, `.children(iter)` |
| `split` | `ui::split(ui::Share, first, second)`; `ui::with_detail(list, Option<ui::Detail<M>>)` builds the list and detail split | |
| `scroll` | `ui::scroll(key, child)` | |
| `group` | `ui::group(title)` | `.child(node)`, `.children(iter)` |
| `divider`, `spacer` | `ui::divider()`, `ui::spacer()` | |
| `text` | `ui::text(content)` | `.body()`, `.caption()`, `.title()`, `.display()`, `.mono()`; `.tone(ui::Tone)` and `.muted()`, `.accent()`, `.success()`, `.warning()`, `.danger()`; `.highlights(Vec<u32>)`; `.max_lines(n)` |
| `markdown` | `ui::markdown(source)` | |
| `code` | `ui::code(text)` | `.wrap(bool)` |
| `icon` | `ui::icon(EntryIcon)` | `.small()`, the tones |
| `image` | `ui::image(ui::ImageRef, ui::Alt)` | `.fit(ui::Fit)` |
| `badge` | `ui::badge(text)` | the tones |
| `facts` | `ui::facts(iter of (label, impl Into<ui::FactValue>))` | `.tone(ui::Tone)` |
| `progress` | `ui::progress(label)` | `.fraction(f64)`; none is indeterminate |
| `time` | `ui::time(unix_seconds)` | `.relative()`, `.date()`, `.date_time()` |
| `empty` | `ui::empty(title)` | `.description(text)`, `.icon(EntryIcon)` |
| `status` | `ui::status(text)` | |
| `collection` | `ui::list(label)` (rows), `ui::grid(label, ui::CellSize, ui::Aspect)` | `.rows(ui::RowSize)` (rows only, U5), `.item(item)`, `.items(&slice, key, build)`, `.section(title, &slice, key, build)`, `.empty(ui::Empty)`, `.empty_action(label, msg)`, `.initial(key)`, `.filter_matcher()`, `.loading(bool)` |
| item | `ui::item(key, title)` | `.subtitle(text)`, `.icon(EntryIcon)`, `.keywords(iter)`, `.title_highlights(Vec<u32>)`, `.subtitle_highlights(Vec<u32>)`, `.accessory(ui::Accessory)`, `.cell(ui::Cell)` (grid only); slots below; `.scored(score) -> Scored<M>` for a search result |
| `inline` | `ui::inline(key, title, ui::Content)` | slots below; `.scored(score) -> ScoredInline<M>` for a search response; `.into()` a node above a view's collection |
| inline content | `ui::content::value(value, caption)`, `ui::content::error(message, caption)` | the tones |
| `detail` | `ui::detail(for_key, node) -> ui::Detail<M>` | |

**Slots.** One rule: the two slots with a required label take
`(label, msg)`: `.primary(label, msg)`, `.secondary(label, msg)`. The
four slots with a default label take `impl Into<Action<M>>`:
`.copy(..)`, `.reveal(..)`, `.delete(..)`, `.open_settings(..)`. A bare
message gets the slot's default label, `Action::labeled(label, msg)` a
label of its own, and `.destructive()` on an `Action` asks the host for
a confirmation first (9.6). `impl<M> From<M> for Action<M>` is new;
today's SDK takes `Action<C>` there (`SDK/search.rs:144-162`) and has
`Action::new` and `Action::labeled` (`:69-80`), which stay.

**Types.**

- `ui::Key` is `String`; the validator checks keys at the boundary
  (4.7), so author code compares and passes it as a string.
- `ui::Content` is `ui::Node<Never>`: content leaves, stacks, dividers
  and spacers, no actions (3.2).
- `ui::FactValue`: `Text(String)` or `Time(ui::Time)`, with `From` for
  `&str`, `String` and a `ui::time(..)` builder.
- `ui::Accessory`: `text(text)`, `time(unix_seconds)`,
  `badge(text, ui::Tone)`, `icon(EntryIcon)`.
- `ui::Cell`: `icon(EntryIcon)`, `image(ui::ImageRef, ui::Alt)`,
  `leaves(ui::Content)`; without a cell, a grid item shows its icon.
- `ui::ImageRef`: `file(relative_path)` (the gadget's `files/` root),
  `asset(relative_path)` (the archive), `bytes(key, Arc<[u8]>)` (sent
  once, 9.7), `key(key)` (bytes sent before under that key).
- `ui::Alt`: `text(text)` or `decorative()`.
- `ui::Gap`, `ui::Align`, `ui::Share`, `ui::Tone`, `ui::Fit`,
  `ui::RowSize`, `ui::CellSize`, `ui::Aspect`: the values of section 4.

## 12. Examples

Helpers that exist today keep their names and are cited; everything else
in these examples is proposed. Builder names are the model crate's
(11.10). All examples use the author API of section 11, as it stands
after R1.

### 12.1 The complete example: the calculator

The calculator as one would commit it once U4 has landed (14.1), which
migrates it; from U5 on a history longer than the inline budget is
windowed, with no change to this code. The gadget
value with its settings and its history in SQL, `search` answering
`2+2` with an inline view, the `=` view with the current result as an
inline above the history list, a second view opened from a history row
(the view stack), and one background task. Behaviour kept from today's
calculator is cited against `RW/gadgets/calculator/` on `b8c27087`.
The exchange rates (a task, a timer, a conversion such as `10 eur in
usd`) are invented for the example; the calculator has no network
access today.

`Cargo.toml`. The dependencies are today's
(`RW/gadgets/calculator/Cargo.toml`); new is the `testing` feature for
tests:

```toml
[package]
name = "calculator-gadget"
version = "0.2.0"
edition = "2024"
license = "MPL-2.0"

# Built for wasm32-wasip2, the default target of the gadgets workspace.
# Tests run on the host target (`cargo test --target aarch64-apple-darwin`),
# where the SDK's `testing` feature replaces every host import with a fake.

[dependencies]
torchsnap-gadget-sdk = { path = "../gadget-sdk" }
serde = { version = "1", features = ["derive"] }
serde_json = "1.0.149"
# Pinned to the last MIT release. evalexpr 12.0.0 and later are
# AGPL-3.0-only, which cannot ship in an MPL-2.0 app. Do not bump.
evalexpr = { version = "=11.3.1", default-features = false }
regex = "1.11"
blake3 = "1.8"
ulid = "3.0"

[dev-dependencies]
torchsnap-gadget-sdk = { path = "../gadget-sdk", features = ["testing"] }

[lib]
crate-type = ["cdylib"]
```

`manifest.toml`. What left the manifest: `prefixes = ["="]` (the prefix
belongs to the view and comes from `CalcView::PREFIX`), and there never
is a title, placeholder or `[views]` table. What is new: the
`inline-view` permission, and the invented HTTP grant. Settings,
storage, the scheduled task and the settings page are today's
(`RW/gadgets/calculator/manifest.toml`):

```toml
[gadget]
id = "calculator"
name = "Calculator"
description = "Evaluate math expressions with history tracking"
version = "0.2.0"
wasm = "calculator_gadget.wasm"
icon = "heroicons:calculator"
# `api` is written by the build tool.

[permissions]
clipboard = true
settings = true
sql-storage = true
# Shown in the install review: the answer above the results for math
# typed without `=`.
inline-view = true

# Invented for the example: the exchange rates.
[permissions.http]
origins = ["https://rates.example.org"]

[settings]
heuristicEnabled = true
historyEnabled = true
retentionDays = 30

[storage.sql]
migrations = [
    "migrations/001_init.sql",
]

# Retention cleanup every 30 minutes; it reaches `Gadget::update` as
# `GadgetEvent::Scheduled("retention-cleanup")`.
[[tasks]]
id = "retention-cleanup"
schedule = "*/30 * * * *"

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "heuristicEnabled"
label = "Detect math expressions without prefix"

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "historyEnabled"
label = "Save calculation history"

[[settings-page.section]]
title = "Retention"
[[settings-page.section.item]]
type = "slider"
key = "retentionDays"
label = "Keep entries for"
min = 1
max = 365
step = 1
format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
enabled-when = { key = "historyEnabled", is = true }

# Answered by `Gadget::stats("settings_stats")`.
[[settings-page.section]]
title = "Statistics"
[[settings-page.section.item]]
type = "stats"
message = "settings_stats"
refresh = true

# Reaches `Gadget::update` as `GadgetEvent::SettingsAction`, after the
# host asked the `confirm` question.
[[settings-page.section]]
[[settings-page.section.item]]
type = "action"
label = "Clear history"
description = "Permanently delete all calculation history"
message = "settings_clear_history"
button = "Clear"
style = "destructive"
confirm = "Delete all calculation history?"
```

The migration `migrations/001_init.sql` is today's, unchanged: it
already stores `result_type` (`RW/gadgets/calculator/migrations/001_init.sql`).

`src/lib.rs`:

```rust
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator gadget
//
// Three ways in, all answered from one gadget value:
//
// - Math typed without a prefix (`2+2`): `search` answers with an
//   inline view, a block the host draws above the result list.
// - `=` routes to the calculator view: the current result as an inline
//   above the history list, which the matcher filters as the user types.
// - A history row's secondary action opens the entry view on top of the
//   calculator view; Escape on an empty field goes back.
//
// History lives in the gadget's SQLite store. Settings are kept in the
// gadget value and updated when the host reports a change.
// =========================================================

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::http::{HttpMethod, HttpRequest};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle, SqlValue};

// =========================================================
// Constants
// =========================================================

/// Math functions that evalexpr requires a `math::` prefix for. The
/// preprocessor adds it, so users write `sqrt(144)`.
const MATH_PREFIX_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "sqrt", "cbrt", "ln", "log", "log2", "log10", "exp", "exp2", "pow", "abs", "hypot",
];

/// Rank among other gadgets' inline views (3.2): the top of the range,
/// since the heuristic only answers input that evaluates, so the result
/// is what the user typed for.
const INLINE_SCORE: u32 = 1_000;

/// Invented for the example: how often the exchange rates are fetched.
const RATES_REFRESH: Duration = Duration::from_secs(6 * 60 * 60);
const RATES_URL: &str = "https://rates.example.org/latest?base=EUR";

// =========================================================
// The gadget value
//
// The SDK keeps the one value `start` returns while the gadget is on,
// passes it to `search`, `update` and `stats`, and hands it to both
// views as their `Context`.
// =========================================================

struct Calculator {
    heuristic_enabled: bool,
    history_enabled: bool,
    retention_days: u32,
    /// `None` until the first rates arrive; conversions answer nothing
    /// meanwhile.
    rates: Option<Rates>,
}

/// Invented for the example: units of each currency per euro.
#[derive(Debug, Clone, PartialEq)]
struct Rates {
    per_euro: HashMap<String, f64>,
}

define_gadget!(Calculator, views: [CalcView, EntryView]);

/// What the gadget scope receives: actions on the inline view, the
/// rates timer, and the rates task's output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Copy(CopyResult),
    /// The inline's secondary action: continue in the calculator view.
    OpenCalculator(String),
    RefreshRates,
    /// Produced by the task only, so it never rides in a tree.
    #[serde(skip)]
    RatesLoaded(Result<Rates, String>),
}

/// What copying needs; carried by every copy action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct CopyResult {
    expression: String,
    result: String,
    kind: ResultKind,
}

impl Gadget for Calculator {
    type Msg = Msg;

    /// The host calls this through `lifecycle.enable`. It must answer at
    /// once, so the rates are fetched by a task: the SDK polls it in this
    /// call until it waits on the network, the host runs the request, and
    /// the task's message arrives later in `update`.
    fn start(_: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let calculator = Calculator {
            heuristic_enabled: settings::get_or("heuristicEnabled", true),
            history_enabled: settings::get_or("historyEnabled", true),
            retention_days: settings::get_or::<u32>("retentionDays", 30),
            rates: None,
        };
        Ok((calculator, load_rates()))
    }

    /// The host calls this through `gadget-events.update`, once per
    /// waiting event, in order.
    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            // Enter on the inline view: copy, record, close the launcher.
            // The user's Enter stamps this call, so `dismiss` is honoured.
            GadgetEvent::Msg(Msg::Copy(copy)) => match copy_and_record(self, &copy) {
                Ok(()) => Cmd::dismiss(),
                Err(message) => Cmd::show_message(message),
            },
            // The host writes `=` and the expression into the field, as if
            // typed, and routes it to the view (3.3).
            GadgetEvent::Msg(Msg::OpenCalculator(expression)) => {
                Cmd::open_view(ViewRequest::new::<CalcView>().query(expression))
            }
            GadgetEvent::Msg(Msg::RefreshRates) => load_rates(),
            // New rates change what `search` answers for a conversion that
            // is on screen, so the host is asked to search again.
            GadgetEvent::Msg(Msg::RatesLoaded(Ok(rates))) => {
                self.rates = Some(rates);
                Cmd::refresh_search()
            }
            // The previous rates stay in use until the next refresh.
            GadgetEvent::Msg(Msg::RatesLoaded(Err(problem))) => {
                warn!("Calculator: exchange rates not refreshed: {problem}");
                Cmd::none()
            }
            // Views that subscribed to a setting hear of it after this.
            GadgetEvent::Setting { key, value } => {
                match key.as_str() {
                    "heuristicEnabled" => self.heuristic_enabled = value.as_bool().unwrap_or(true),
                    "historyEnabled" => self.history_enabled = value.as_bool().unwrap_or(true),
                    "retentionDays" => {
                        self.retention_days = value.as_u64().and_then(|days| u32::try_from(days).ok()).unwrap_or(30);
                    }
                    _ => {}
                }
                Cmd::none()
            }
            // The settings page asked "Delete all calculation history?"
            // before sending this.
            GadgetEvent::SettingsAction(action) if action == "settings_clear_history" => match clear_history() {
                Ok(()) => {
                    // An open calculator view still lists the deleted rows.
                    notify::<CalcView>(&CalcMsg::HistoryChanged);
                    Cmd::none()
                }
                // Shown under the item on the settings page.
                Err(message) => Cmd::show_message(message),
            },
            GadgetEvent::Scheduled(task) if task == "retention-cleanup" => {
                match cleanup_expired_history(self.retention_days) {
                    Ok(()) => notify::<CalcView>(&CalcMsg::HistoryChanged),
                    Err(message) => warn!("Calculator: retention cleanup failed: {message}"),
                }
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    /// The host calls this through `search.search` on every keystroke
    /// without a prefix. `=` is routed to `CalcView`, so this never sees
    /// it. The answer is an inline view or nothing; the calculator has no
    /// rows of its own.
    fn search(&self, query: &str, _matched_prefix: Option<&str>) -> (SearchResponse<Msg>, Cmd<Msg>) {
        let response = match self.answer(query) {
            Some(inline) => SearchResponse::inline(inline),
            None => SearchResponse::nothing(),
        };
        (response, Cmd::none())
    }

    /// The host calls this through `gadget-events.stats` when the
    /// settings page shows its Statistics item.
    fn stats(&self, item: &str) -> Result<StatsReply, String> {
        match item {
            "settings_stats" => Ok(StatsReply::new().row("History entries", history_entry_count()?.to_string())),
            other => Err(format!("unknown statistics item: {other}")),
        }
    }

    /// Declared, not re-armed: a failed fetch cannot end the refreshing.
    fn subscriptions(&self) -> Sub<Msg> {
        Sub::every("rates", RATES_REFRESH, Msg::RefreshRates)
    }
}

impl Calculator {
    /// The inline for a query without a prefix, if the query is a
    /// conversion or looks like math and evaluates.
    fn answer(&self, query: &str) -> Option<ScoredInline<Msg>> {
        if !self.heuristic_enabled {
            return None;
        }
        let (expression, result) = match self.rates.as_ref().and_then(|rates| convert_currency(rates, query)) {
            Some(converted) => (query.trim(), converted),
            None => {
                let expression = try_extract_math(query)?;
                // Text that looks like math but fails to evaluate was
                // probably not meant as math, so it shows nothing rather
                // than an error (today's behaviour, `src/lib.rs:228-234`).
                (expression, evaluate(expression).ok()?)
            }
        };
        Some(
            result_inline(expression, &result, Msg::Copy)
                .secondary("Open in Calculator", Msg::OpenCalculator(expression.to_owned()))
                .scored(INLINE_SCORE),
        )
    }
}

/// Starts or replaces the rates task. A task under the same key that is
/// still running is dropped, and the host cancels its request.
fn load_rates() -> Cmd<Msg> {
    Cmd::task("rates", async { Msg::RatesLoaded(fetch_rates().await) })
}

/// Invented for the example. The request starts through
/// `requests.start-http`, checked against `[permissions.http]`; the
/// guest call returns, and the SDK resumes this function when the host
/// delivers the completion.
async fn fetch_rates() -> Result<Rates, String> {
    let request = HttpRequest {
        url: RATES_URL.to_owned(),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(10_000),
        max_body_size: Some(64 * 1024),
        insecure_tls: false,
    };
    let response = http::fetch_async(request).await.map_err(|e| format!("fetch rates: {e:?}"))?;
    if !(200..300).contains(&response.status) {
        return Err(format!("rates service returned HTTP {}", response.status));
    }
    #[derive(Deserialize)]
    struct Body {
        rates: HashMap<String, f64>,
    }
    let body: Body = serde_json::from_slice(&response.body).map_err(|e| format!("parse rates: {e}"))?;
    let mut per_euro: HashMap<String, f64> =
        body.rates.into_iter().map(|(code, rate)| (code.to_uppercase(), rate)).collect();
    per_euro.insert("EUR".to_owned(), 1.0);
    Ok(Rates { per_euro })
}

// =========================================================
// The inline view, shared by `search` and the calculator view
// =========================================================

/// The current result as an inline: the value large, the expression
/// under it, Enter and Cmd+C copy. `copy` builds the message of the
/// scope it is used in: `Msg::Copy` in search, `CalcMsg::Copy` in the
/// views. A boolean takes the accent tone, as the Tauri build styled it.
fn result_inline<M>(expression: &str, result: &EvalResult, copy: fn(CopyResult) -> M) -> ui::Inline<M> {
    let tone = match result.kind {
        ResultKind::Boolean => ui::Tone::Accent,
        ResultKind::Number => ui::Tone::Normal,
    };
    let copy_result = || CopyResult {
        expression: expression.to_owned(),
        result: result.value.clone(),
        kind: result.kind,
    };
    ui::inline("result", &result.value, ui::content::value(&result.value, expression).tone(tone))
        .primary("Copy to Clipboard", copy(copy_result()))
        .copy(copy(copy_result()))
}

/// Writes the result to the clipboard and records it in the history,
/// from the inline in search and from both views.
fn copy_and_record(calculator: &Calculator, copy: &CopyResult) -> Result<(), String> {
    clipboard::write_text(&copy.result).map_err(|e| format!("copy to clipboard: {e}"))?;
    // The copy has already happened, so a failing history write is
    // logged, not reported: the launcher closes either way (today's rule,
    // `src/lib.rs:306-324`).
    if calculator.history_enabled {
        let entry = EvalResult { value: copy.result.clone(), kind: copy.kind };
        if let Err(e) = save_to_history(&sql_storage::connection(), &copy.expression, &entry) {
            warn!("Calculator: saving copied result to history failed: {e}");
        }
    }
    Ok(())
}

// =========================================================
// The calculator view, behind `=`
// =========================================================

/// The messages of both views. Separate from `Msg`: a history row's
/// actions mean nothing outside a view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum CalcMsg {
    Copy(CopyResult),
    /// Open one history entry on top of this view.
    ShowEntry(String),
    Remove(String),
    /// Sent with `notify` when the history table changed under a view.
    HistoryChanged,
}

struct CalcView {
    query: String,
    /// `None` while the query is empty.
    outcome: Option<Result<EvalResult, String>>,
    history: Vec<HistoryRow>,
}

impl CalcView {
    /// The SQL query is local and synchronous: it blocks only this
    /// gadget's lane, never the launcher (7.6).
    fn reload_history(&mut self, calculator: &Calculator) -> Cmd<CalcMsg> {
        if !calculator.history_enabled {
            self.history.clear();
            return Cmd::none();
        }
        match query_history(&sql_storage::connection()) {
            Ok(rows) => {
                self.history = rows;
                Cmd::none()
            }
            Err(message) => Cmd::show_message(message),
        }
    }
}

impl View for CalcView {
    const NAME: &'static str = "calc";
    /// The host reads this once through `ui.describe` after `start`, and
    /// from then on routes every query starting with `=` here.
    const PREFIX: Option<&'static str> = Some("=");

    type Context = Calculator;
    type Msg = CalcMsg;

    /// The host calls this through `ui.open` when `=` is typed, when an
    /// action opens the view, and again when the user comes back from the
    /// entry view, with the query that was in the field then.
    fn open(calculator: &Calculator, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let mut view = CalcView { query: String::new(), outcome: None, history: Vec::new() };
        view.take_query(request.query);
        let cmd = view.reload_history(calculator);
        Ok((view, cmd))
    }

    /// The host calls this through `ui.update` with every event that
    /// waited for this session.
    fn update(&mut self, calculator: &Calculator, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            // The text after `=`, coalesced while the user types. Only the
            // result is recomputed: the matcher filters the history.
            Event::Query(query) => {
                self.take_query(query);
                Cmd::none()
            }
            // Enter on the current result or on a history row.
            Event::Msg(CalcMsg::Copy(copy)) => match copy_and_record(calculator, &copy) {
                Ok(()) => Cmd::dismiss(),
                Err(message) => Cmd::show_message(message),
            },
            // The host remembers this view, its query and the selected
            // row, closes it, and opens the entry view on top (3.3).
            Event::Msg(CalcMsg::ShowEntry(id)) => Cmd::open_view(ViewRequest::new::<EntryView>().argument(id)),
            Event::Msg(CalcMsg::HistoryChanged) => self.reload_history(calculator),
            // `Gadget::update` has stored the new value before this arrives.
            Event::SettingChanged { key, .. } if key == "historyEnabled" => self.reload_history(calculator),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<CalcMsg> {
        // The current result is an inline above the list: the first stop,
        // so Enter copies it, as today. An error is an inline without
        // actions, still a stop, so VoiceOver reads it.
        let current: Option<ui::Inline<CalcMsg>> = match &self.outcome {
            Some(Ok(result)) => Some(result_inline(&self.query, result, CalcMsg::Copy)),
            Some(Err(message)) => {
                Some(ui::inline("error", message, ui::content::error(message, &self.query)))
            }
            None => None,
        };
        // The whole history goes out, and the matcher ranks the rows
        // against the query, fuzzy, over each row's expression and its
        // result, without a guest call per key. Today's `query_history`
        // (`src/lib.rs:615-645`) matched only the expression with a SQL
        // `LIKE`, among the newest 100 rows.
        let history = ui::list("History")
            .filter_matcher()
            .items(&self.history, |row| row.id.as_str(), history_item)
            .empty(ui::empty("No calculations yet").description("Copied results show up here"));
        ui::vstack()
            .gap(ui::Gap::Small)
            .when_some(current, |stack, inline| stack.child(inline))
            // What the empty field shows; the manifest has no placeholder.
            .when(self.outcome.is_none(), |stack| {
                stack.child(ui::text("Type a math expression, such as 2 + 3 * 4 or sqrt(144)").caption().muted())
            })
            .child(history)
            .into()
    }

    fn subscriptions(&self) -> Sub<CalcMsg> {
        Sub::setting("historyEnabled")
    }
}

impl CalcView {
    fn take_query(&mut self, query: String) {
        self.outcome = (!query.trim().is_empty()).then(|| evaluate(&query));
        self.query = query;
    }
}

/// Enter and Cmd+C copy a history row, as today (`src/lib.rs:134-143`);
/// Cmd+Enter opens the entry view.
fn history_item(row: &HistoryRow) -> ui::Item<CalcMsg> {
    ui::item(&row.id, &row.expression)
        .subtitle(&row.result)
        .icon(EntryIcon::HeroIcon("clock".into()))
        .accessory(ui::Accessory::time(row.computed_at_unix))
        .primary("Copy to Clipboard", CalcMsg::Copy(row.copy_result()))
        .copy(CalcMsg::Copy(row.copy_result()))
        .secondary("Show Details", CalcMsg::ShowEntry(row.id.clone()))
}

// =========================================================
// The entry view, on top of the calculator view
// =========================================================

/// One past calculation. Escape on an empty field goes back to the
/// calculator view, which the host opens again with its query and
/// selects this entry's row (3.3).
struct EntryView {
    /// `None` when the row was deleted between the list and this view.
    entry: Option<HistoryRow>,
}

impl View for EntryView {
    const NAME: &'static str = "entry";
    // No prefix: only `CalcView` opens it.

    type Context = Calculator;
    type Msg = CalcMsg;

    fn open(_: &Calculator, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let id = request.argument.ok_or("no history entry named")?;
        let entry = load_history_row(&sql_storage::connection(), &id)?;
        Ok((EntryView { entry }, Cmd::none()))
    }

    // The field above this view filters nothing here, so `Event::Query`
    // falls through to `Cmd::none()`.
    fn update(&mut self, calculator: &Calculator, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            Event::Msg(CalcMsg::Copy(copy)) => match copy_and_record(calculator, &copy) {
                Ok(()) => Cmd::dismiss(),
                Err(message) => Cmd::show_message(message),
            },
            // Back to the calculator view, which reads the history again
            // when the host reopens it. One entry can be copied again, so
            // removing it asks for no confirmation, like the clipboard's
            // single remove (9.6).
            Event::Msg(CalcMsg::Remove(id)) => match delete_history_row(&sql_storage::connection(), &id) {
                Ok(()) => Cmd::close(),
                Err(message) => Cmd::show_message(message),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<CalcMsg> {
        let Some(row) = &self.entry else {
            return ui::empty("This calculation is no longer in the history").into();
        };
        let kind = match row.kind {
            ResultKind::Number => "Number",
            ResultKind::Boolean => "Boolean",
        };
        ui::vstack()
            .gap(ui::Gap::Medium)
            .child(
                result_inline(&row.expression, &row.as_result(), CalcMsg::Copy)
                    .delete(Action::labeled("Remove from History", CalcMsg::Remove(row.id.clone()))),
            )
            .child(ui::facts([
                ("Expression", ui::FactValue::from(row.expression.as_str())),
                ("Type", ui::FactValue::from(kind)),
                ("Calculated", ui::time(row.computed_at_unix).relative().into()),
            ]))
            .into()
    }
}

// =========================================================
// Expression evaluation (today's code, `src/lib.rs:380-508`)
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ResultKind {
    Number,
    Boolean,
}

impl ResultKind {
    /// The `result_type` column's text.
    fn tag(self) -> &'static str {
        match self {
            ResultKind::Number => "number",
            ResultKind::Boolean => "boolean",
        }
    }

    /// Anything but an explicit `"boolean"` reads as a number, since only
    /// these two kinds exist (today's `result_kind`, `src/lib.rs:293-301`).
    fn from_tag(tag: &str) -> Self {
        if tag == "boolean" { ResultKind::Boolean } else { ResultKind::Number }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct EvalResult {
    /// Formatted for display: `"0.5"`, `"true"`, `"42"`.
    value: String,
    kind: ResultKind,
}

/// Integer literals become floats before evaluation, so `1 / 2` is `0.5`
/// and not evalexpr's integer `0`; comparisons keep their boolean result.
fn evaluate(expr: &str) -> Result<EvalResult, String> {
    let preprocessed = preprocess_math_functions(expr);
    let mut tree = build_operator_tree(&preprocessed).map_err(|e| e.to_string())?;
    promote_ints_to_floats(&mut tree);
    // A fresh context per query: nothing persists between queries, but
    // variables inside one expression work (`a = 5; a + 1`).
    let mut context = evalexpr::HashMapContext::new();
    let value = tree.eval_with_context_mut(&mut context).map_err(|e| e.to_string())?;
    match value {
        Value::Float(f) => Ok(EvalResult { value: format_float(f), kind: ResultKind::Number }),
        Value::Int(i) => Ok(EvalResult { value: i.to_string(), kind: ResultKind::Number }),
        Value::Boolean(b) => Ok(EvalResult { value: b.to_string(), kind: ResultKind::Boolean }),
        _ => Err("unsupported result type".to_string()),
    }
}

/// evalexpr does not expose its function set, so the names are listed.
fn preprocess_math_functions(expr: &str) -> String {
    static MATH_FN_RE: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = MATH_PREFIX_FUNCTIONS.join("|");
        Regex::new(&format!(r"(?i)\b({pattern})\s*\(")).expect("the function list forms a valid pattern")
    });
    MATH_FN_RE
        .replace_all(expr, |caps: &regex::Captures| {
            let name = caps[1].to_lowercase();
            let paren_part = &caps[0][caps[1].len()..];
            format!("math::{name}{paren_part}")
        })
        .into_owned()
}

fn promote_ints_to_floats(node: &mut Node) {
    for op in node.iter_operators_mut() {
        if let Operator::Const { value: Value::Int(i) } = op {
            *op = Operator::Const { value: Value::Float(*i as f64) };
        }
    }
}

/// Integers without a decimal point, scientific notation beyond 10^15 and
/// below 10^-6, otherwise up to 10 significant digits.
fn format_float(f: f64) -> String {
    if !f.is_finite() {
        return if f.is_nan() {
            "NaN".to_string()
        } else if f.is_sign_positive() {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    let abs = f.abs();
    if abs != 0.0 && !(1e-6..=1e15).contains(&abs) {
        return format!("{f:.6e}").trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if f.fract() == 0.0 && abs < 1e15 {
        return format!("{f:.0}");
    }
    let s = format!("{f:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Returns the query when it looks like math: two numbers around an
/// operator, a comparison, a known function call, or a parenthesised
/// expression with an operator (today's heuristics, `src/lib.rs:518-558`).
fn try_extract_math(query: &str) -> Option<&str> {
    static BINARY_OP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d\s*[+*/^]\s*\d").expect("binary operator pattern is valid"));
    // Separate from BINARY_OP because `-` is also unary: `-5` alone is no math.
    static SUBTRACTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d\s*-\s*\d").expect("subtraction pattern is valid"));
    static COMPARISON_OP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\d\s*(>=|<=|==|!=|[><])\s*\d").expect("comparison pattern is valid")
    });
    static MATH_FN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(sin|cos|tan|asin|acos|atan|atan2|sinh|cosh|tanh|sqrt|cbrt|ln|log|log2|log10|exp|abs|floor|ceil|round|pow|min|max)\s*\(",
        )
        .expect("function call pattern is valid")
    });
    static PAREN_EXPR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\([^)]*[+\-*/^><=!][^)]*\)").expect("parenthesis pattern is valid"));

    let looks_like_math = BINARY_OP.is_match(query)
        || SUBTRACTION.is_match(query)
        || COMPARISON_OP.is_match(query)
        || MATH_FN.is_match(query)
        || PAREN_EXPR.is_match(query);
    looks_like_math.then_some(query)
}

/// Invented for the example: `10 eur in usd`. `None` for anything else,
/// or for a currency the rates do not know.
fn convert_currency(rates: &Rates, query: &str) -> Option<EvalResult> {
    static CONVERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\s*(\d+(?:\.\d+)?)\s*([a-z]{3})\s+in\s+([a-z]{3})\s*$").expect("conversion pattern is valid")
    });
    let caps = CONVERSION.captures(query)?;
    let amount: f64 = caps[1].parse().ok()?;
    let from = rates.per_euro.get(&caps[2].to_uppercase())?;
    let to = rates.per_euro.get(&caps[3].to_uppercase())?;
    Some(EvalResult { value: format_float(amount / from * to), kind: ResultKind::Number })
}

// =========================================================
// History storage (today's schema, `migrations/001_init.sql`)
// =========================================================

struct HistoryRow {
    id: String,
    expression: String,
    result: String,
    kind: ResultKind,
    computed_at_unix: i64,
}

impl HistoryRow {
    fn copy_result(&self) -> CopyResult {
        CopyResult { expression: self.expression.clone(), result: self.result.clone(), kind: self.kind }
    }

    fn as_result(&self) -> EvalResult {
        EvalResult { value: self.result.clone(), kind: self.kind }
    }

    /// Columns in the order of `HISTORY_COLUMNS`.
    fn from_row(row: &sql_storage::Row) -> Option<Self> {
        Some(HistoryRow {
            id: row.text(0)?.to_owned(),
            expression: row.text(1)?.to_owned(),
            result: row.text(2)?.to_owned(),
            kind: ResultKind::from_tag(row.text(3)?),
            computed_at_unix: row.integer(4)?,
        })
    }
}

/// The stored kind now reaches the list and the entry view; today's
/// history rows dropped it (`src/lib.rs:616-626`).
const HISTORY_COLUMNS: &str =
    "id, expression, result, result_type, CAST(strftime('%s', computed_at) AS INTEGER)";

/// The whole history, newest first, unfiltered: the matcher filters by
/// the query, and the retention cleanup keeps the table bounded.
fn query_history(db: &SqlHandle) -> Result<Vec<HistoryRow>, String> {
    let sql = format!("SELECT {HISTORY_COLUMNS} FROM calc_history ORDER BY computed_at DESC");
    let rows = sql_storage::query_all(db, &sql, &[]).map_err(|e| format!("read the history: {e}"))?;
    Ok(rows.iter().filter_map(HistoryRow::from_row).collect())
}

fn load_history_row(db: &SqlHandle, id: &str) -> Result<Option<HistoryRow>, String> {
    let sql = format!("SELECT {HISTORY_COLUMNS} FROM calc_history WHERE id = ?");
    let row = sql_storage::query_one(db, &sql, &[SqlValue::Text(id.to_owned())])
        .map_err(|e| format!("read a history entry: {e}"))?;
    Ok(row.as_ref().and_then(HistoryRow::from_row))
}

/// Same expression again: its result and time are updated, so the list
/// holds each expression once (today's dedup by content hash,
/// `src/lib.rs:564-610`).
fn save_to_history(db: &SqlHandle, expression: &str, result: &EvalResult) -> Result<(), String> {
    let content_hash = blake3::hash(expression.as_bytes()).to_hex().to_string();
    let existing = db
        .query("SELECT id FROM calc_history WHERE content_hash = ?", &[SqlValue::Text(content_hash.clone())])
        .map_err(|e| format!("dedup query: {e}"))?;
    if existing.is_empty() {
        let id = ulid::Ulid::generate().to_string().to_lowercase();
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, content_hash) VALUES (?, ?, ?, ?, ?)",
            &[
                SqlValue::Text(id),
                SqlValue::Text(expression.to_string()),
                SqlValue::Text(result.value.clone()),
                SqlValue::Text(result.kind.tag().to_string()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("insert: {e}"))?;
    } else {
        db.execute(
            "UPDATE calc_history \
             SET result = ?, result_type = ?, computed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE content_hash = ?",
            &[
                SqlValue::Text(result.value.clone()),
                SqlValue::Text(result.kind.tag().to_string()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("update: {e}"))?;
    }
    Ok(())
}

fn delete_history_row(db: &SqlHandle, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM calc_history WHERE id = ?", &[SqlValue::Text(id.to_owned())])
        .map_err(|e| format!("remove a history entry: {e}"))?;
    Ok(())
}

fn history_entry_count() -> Result<i64, String> {
    let row = sql_storage::query_one(&sql_storage::connection(), "SELECT COUNT(*) FROM calc_history", &[])
        .map_err(|e| format!("count: {e}"))?;
    Ok(row.and_then(|row| row.integer(0)).unwrap_or(0))
}

fn clear_history() -> Result<(), String> {
    sql_storage::connection()
        .execute("DELETE FROM calc_history", &[])
        .map_err(|e| format!("Could not clear the history: {e}"))?;
    Ok(())
}

/// Rows older than the retention period go; at least one day is kept.
fn cleanup_expired_history(retention_days: u32) -> Result<(), String> {
    let days = retention_days.max(1);
    sql_storage::connection()
        .execute(
            "DELETE FROM calc_history WHERE computed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)",
            &[SqlValue::Text(format!("-{days} days"))],
        )
        .map_err(|e| format!("delete expired: {e}"))?;
    Ok(())
}

// =========================================================
// Tests
//
// The `testing` harness runs the gadget natively: the clipboard,
// settings and HTTP are fakes, SQL is an in-memory database with the
// manifest's migrations applied, and every tree is validated with the
// host's caps. Today's tests of `evaluate`, `format_float` and
// `try_extract_math` (`src/lib.rs:779-897`) stay as they are, with
// `result_type` read as `kind`; they are pure functions.
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_gadget_sdk::testing;

    #[test]
    fn math_without_a_prefix_answers_with_an_inline_view() {
        let calculator = testing::start::<Calculator>().expect("the calculator starts");
        let (response, _) = testing::search(&calculator, "2+2");
        assert!(response.results.is_none(), "the calculator sends no rows");
        let inline = response.inline.expect("an inline for math");
        assert_eq!(inline.score, INLINE_SCORE);
        assert_eq!(inline.inline.title(), "4");
    }

    #[test]
    fn copying_from_the_view_dismisses_and_records_the_history() {
        let calculator = testing::start::<Calculator>().expect("the calculator starts");
        let mut session = testing::open::<CalcView>(&calculator, OpenRequest::new("6*7")).expect("the view opens");

        let cmd = session.run_slot("result", Slot::Primary);
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("42"));

        // The view is rebuilt on the next open, as when the stack goes back.
        let session = testing::open::<CalcView>(&calculator, OpenRequest::new("")).expect("the view opens");
        let history = session.tree().list("History").expect("the history list");
        assert_eq!(history.item_titles(), ["6*7"]);
    }

    #[test]
    fn a_history_row_opens_the_entry_view_on_top() {
        let calculator = testing::start::<Calculator>().expect("the calculator starts");
        save_to_history(&sql_storage::connection(), "1+1", &evaluate("1+1").expect("evaluates"))
            .expect("the fake database stores a row");
        let mut session = testing::open::<CalcView>(&calculator, OpenRequest::new("")).expect("the view opens");
        let row_key = session.tree().list("History").expect("the history list").item_keys()[0].clone();

        let cmd = session.run_slot(&row_key, Slot::Secondary);
        assert_eq!(cmd.effects(), [Effect::OpenView(ViewRequest::new::<EntryView>().argument(row_key))]);
    }

    #[test]
    fn rates_arrive_in_the_background_and_refresh_the_search() {
        let mut calculator = testing::start::<Calculator>().expect("the calculator starts");
        // `start` began the rates task; until it answers, nothing converts.
        assert!(testing::search(&calculator, "10 eur in usd").0.inline.is_none());

        let cmd = testing::answer_http(&mut calculator, testing::http_ok(r#"{"rates":{"USD":1.25}}"#));
        assert_eq!(cmd.effects(), [Effect::RefreshSearch]);

        let (response, _) = testing::search(&calculator, "10 eur in usd");
        assert_eq!(response.inline.expect("a conversion").inline.title(), "12.5");
    }
}
```

What the host does around this code, in the order a user meets it:

- Enabling: `lifecycle.enable` runs `start`, which starts the rates
  request; `gadget-events.describe` reports no search prefixes;
  `ui.describe` reports `calc` with `=` and `entry` without a prefix;
  `gadget-events.update` with no events returns the rates timer.
- Typing `2+2`: `search.search` per keystroke returns the inline; the
  host draws it above the result list and selects it; Enter sends its
  `Copy` through `gadget-events.update`.
- Typing `=2+2`: no `search`; `ui.open` with an empty query as soon as
  `=` is typed, then one `ui.update` per keystroke behind it, coalesced;
  the history is filtered by the matcher, in the host while the whole
  list went out.
- Cmd+Enter on a history row: `ui.update` returns `open-view`; the host
  remembers the calculator view, closes its session, opens `entry`.
  Escape on the empty field closes `entry` and runs `CalcView::open`
  again with `2+2` and the row selected.
- Every 30 minutes `gadget-events.update` with `scheduled`; every 6
  hours the rates timer; a finished rates request arrives as
  `completed`, which the SDK turns into `Msg::RatesLoaded`.

What goes away against today: `prefix_mode_search`,
`heuristic_mode_search`, the JSON `data` payloads of the old views
(`src/lib.rs:177-248`), the `Messaging` impl and its `Request` enum
(`:250-282`), the `thread_local!` settings cache (`:72-76`), the loss
of the result type in history rows (`:616-626`), and `query_history`'s
`LIKE` over the expression among the newest 100 rows (`HISTORY_LIMIT`,
`:627-645`): the view lists the whole history, and its filter also
matches the result and is fuzzy.

### 12.2 Clipboard history (native): list with detail, live updates

The clipboard stays native. Real today: `SharedState::search_history`
(`CORE/gadgets/clipboard/storage.rs:145`), `load_full_entry` (`:219`),
`delete_entry` (`:452`), `touch_entry` (`:609`); `ClipboardListEntry`
with `id`, `captured_at: String`, `display_text`, `primary_format`
(`CORE/gadgets/clipboard/schema.rs:97-105`); `ClipboardHistoryEntry` with
`formats` besides (`:128-139`); the paste code inside `handle_message`
(`CORE/gadgets/clipboard/mod.rs:513-557`); the watcher's
`refresh_active_query` push (`CORE/gadgets/clipboard/watcher.rs:79-86`).
Invented here: `ClipboardViews`, its `paste` method (the existing paste
code moved there), `HistoryView`, `Detail`, and the helpers
`read_image_preview`, `file_rows`, `format_icon`, `format_label`,
`unix_seconds`. The clipboard stores images as full-size PNG files
(`CORE/gadgets/clipboard/storage.rs:716-720`), which a screenshot can
take over the 8 MiB per-image cap; `read_image_preview` decodes the
stored file with core's `image` crate (`RW/crates/torchsnap-core/Cargo.toml:32`)
and sends a PNG of at most 2048 pixels on the long side.

```rust
// CORE/gadgets/clipboard/view.rs (proposal)
use torchsnap_gadget_ui::{self as ui, Action, Cmd, Event, OpenRequest, Sub, View};

/// What the history view shares with the clipboard gadget. Built in
/// `enable()` and handed to the gadget's `ViewHost`.
pub struct ClipboardViews {
    pub state: Arc<SharedState>,
    pub platform: Arc<dyn ClipboardPlatform>,
    pub bring_to_front: Arc<AtomicBool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HistoryMsg {
    /// The watcher stored an entry, or the settings page cleared all.
    HistoryChanged,
    Paste(String),
    Delete(String),
}

pub struct HistoryView {
    filter: Option<String>,
    entries: Vec<ClipboardListEntry>,
    detail: Option<Detail>,
}

struct Detail {
    entry: ClipboardHistoryEntry,
    /// A downscaled preview, read once when the selection rests; the bytes
    /// cross to the host under the entry's image key and again only after
    /// a tree without that key (9.7).
    image: Option<Arc<[u8]>>,
}

impl HistoryView {
    fn reload(&mut self, views: &ClipboardViews) -> Cmd<HistoryMsg> {
        match views.state.search_history(self.filter.as_deref()) {
            Ok(entries) => {
                self.entries = entries;
                Cmd::none()
            }
            Err(error) => Cmd::show_message(format!("{error:#}")),
        }
    }
}

impl View for HistoryView {
    const NAME: &'static str = "history";
    // No prefix: Cmd+Shift+V and the catalog entry open it.
    type Context = ClipboardViews;
    type Msg = HistoryMsg;

    fn open(views: &ClipboardViews, request: OpenRequest) -> Result<(Self, Cmd<HistoryMsg>), String> {
        let mut view = HistoryView {
            filter: Some(request.query).filter(|text| !text.trim().is_empty()),
            entries: Vec::new(),
            detail: None,
        };
        let cmd = view.reload(views);
        Ok((view, cmd))
    }

    fn update(&mut self, views: &ClipboardViews, event: Event<HistoryMsg>) -> Cmd<HistoryMsg> {
        match event {
            Event::Query(query) => {
                self.filter = Some(query).filter(|text| !text.trim().is_empty());
                self.reload(views)
            }
            Event::Msg(HistoryMsg::HistoryChanged) => self.reload(views),
            // Sent once the selection rests (also the first after open and
            // after a delete moved it), so holding an arrow key loads one
            // entry, not one per row passed.
            Event::Selected { item } => {
                self.detail = None;
                let Some(id) = item else { return Cmd::none() };
                match views.state.load_full_entry(&id) {
                    Ok(Some(entry)) => {
                        let image = (entry.primary_format == "image").then(|| read_image_preview(&entry)).flatten();
                        self.detail = Some(Detail { entry, image });
                        Cmd::none()
                    }
                    Ok(None) => Cmd::none(),
                    Err(error) => Cmd::show_message(format!("{error:#}")),
                }
            }
            Event::Msg(HistoryMsg::Paste(id)) => match views.paste(&id) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("{error:#}")),
            },
            // The deleted key is gone from the next tree; the host moves the
            // selection and reports it as `Selected`.
            Event::Msg(HistoryMsg::Delete(id)) => match views.state.delete_entry(&id) {
                Ok(()) => self.reload(views),
                Err(error) => Cmd::show_message(format!("{error:#}")),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<HistoryMsg> {
        // The whole history, however long: `search_history` has no limit,
        // and the slicer builds and sends only the rows the host shows.
        let list = ui::list("Clipboard history")
            .items(&self.entries, |entry| entry.id.as_str(), history_row)
            .empty(match self.filter {
                Some(_) => ui::empty("No matches found"),
                None => ui::empty("Clipboard history is empty")
                    .description("Copied text, images and files show up here"),
            });
        ui::with_detail(list, self.detail.as_ref().map(detail_tree)).into()
    }

    fn subscriptions(&self) -> Sub<HistoryMsg> {
        Sub::selection()
    }
}

fn history_row(entry: &ClipboardListEntry) -> ui::Item<HistoryMsg> {
    ui::item(&entry.id, &entry.display_text)
        .icon(format_icon(&entry.primary_format))
        .accessory(ui::Accessory::time(unix_seconds(&entry.captured_at)))
        .primary("Copy to Clipboard", HistoryMsg::Paste(entry.id.clone()))
        // Not flagged destructive: removing one entry asks nothing (Q25).
        .delete(Action::labeled("Remove", HistoryMsg::Delete(entry.id.clone())))
}

/// `code` scrolls itself; an image or a file list gets a scroll of its own.
fn detail_tree(detail: &Detail) -> ui::Detail<HistoryMsg> {
    let entry = &detail.entry;
    let body: ui::Node<HistoryMsg> = match (&detail.image, entry.primary_format.as_str()) {
        (Some(bytes), _) => ui::scroll(
            "preview",
            ui::image(ui::ImageRef::bytes(format!("clip-{}", entry.id), bytes.clone()), ui::Alt::text("Copied image")),
        )
        .into(),
        (None, "files") => ui::scroll("preview", ui::facts(file_rows(&entry.formats))).into(),
        _ => ui::code(&entry.display_text).wrap(true).into(),
    };
    ui::detail(
        &entry.id,
        ui::vstack()
            .gap(ui::Gap::Medium)
            .child(body)
            .child(ui::divider())
            .child(ui::facts([
                ("Type", ui::FactValue::from(format_label(&entry.primary_format))),
                ("Copied", ui::time(unix_seconds(&entry.captured_at)).relative().into()),
            ])),
    )
}
```

Wiring: the gadget keeps `views: OnceLock<ViewHost<HistoryView>>`, sets
it in `enable()` and returns it from `ui()`. The watcher's
`state.refresh_active_query()` (`watcher.rs:84`) and the three calls in
`handle_message` become `notify_all(HistoryMsg::HistoryChanged)`.
`handle_message` loses `search`, `load_full_entry`, `delete` and `paste`
(`mod.rs:456-557`) and keeps the two `settings_` messages; `ActiveQuery`
and its `MessageSink` go (`storage.rs:56`, `:624`). The catalog entry and
the shortcut return `Cmd::open_view(ViewRequest::new::<HistoryView>())`,
replacing `PostAction::ShowCustomUI` (`mod.rs:353-358`, `:604-611`).

What the author does not write: arrows, Enter, Escape, the preview's
scroll keys, when the detail is asked for, the 40/60 widths, any height,
the loading placeholder while a detail is on its way, the window.

### 12.3 Emoji picker (WASM): a grid, no calls for arrows

The manifest says nothing about the view; its prefix and its frecency
come from code.

```rust
/// The picker keeps no state of its own; `find` reads the emoji data and
/// frecency.
struct EmojiPicker;

impl Gadget for EmojiPicker {
    type Msg = Never;

    fn start(_: StartContext) -> Result<(Self, Cmd<Never>), String> {
        Ok((EmojiPicker, Cmd::none()))
    }
    // `search` keeps its default: `:` belongs to the view, and the picker
    // has no rows without it.
}

define_gadget!(EmojiPicker, views: [PickerView]);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum PickerMsg {
    Copy(String),
}

struct PickerView {
    matches: Vec<EmojiMatch>,
}

impl View for PickerView {
    const NAME: &'static str = "picker";
    const PREFIX: Option<&'static str> = Some(":");
    /// The host records the cell's key when its action runs, which feeds
    /// `frecency::top_items` for the empty query.
    const RECORD_FRECENCY: bool = true;

    type Context = EmojiPicker;
    type Msg = PickerMsg;

    fn open(_: &EmojiPicker, request: OpenRequest) -> Result<(Self, Cmd<PickerMsg>), String> {
        Ok((PickerView { matches: find(&request.query) }, Cmd::none()))
    }

    // The picker filters itself (the first way of 6.9): its own ranking of
    // shortcodes and labels.
    fn update(&mut self, _: &EmojiPicker, event: Event<PickerMsg>) -> Cmd<PickerMsg> {
        match event {
            Event::Query(query) => {
                self.matches = find(&query);
                Cmd::none()
            }
            Event::Msg(PickerMsg::Copy(emoji)) => match clipboard::write_text(&emoji) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("write emoji to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<PickerMsg> {
        // All matches of the empty query, about 2 000: the slicer builds only
        // the cells the host shows. No selection subscription: the host draws
        // the caption from the cell's own title and subtitle, so moving
        // through the grid never calls the gadget.
        ui::grid("Emoji", ui::CellSize::Small, ui::Aspect::Square)
            .items(&self.matches, |found| found.emoji.as_str(), |found| {
                // No cell content: the cell shows the item's icon, scaled
                // by the grid's size class (4.3).
                ui::item(&found.emoji, &found.shortcode)
                    .subtitle(&found.label)
                    .title_highlights(found.shortcode_positions.clone())
                    .icon(EntryIcon::Emoji(found.emoji.clone()))
                    .primary("Copy to Clipboard", PickerMsg::Copy(found.emoji.clone()))
            })
            .empty(ui::empty("No emoji match"))
            .into()
    }
}
```

`find` is today's `empty_query_results` and `search_entries`
(`RW/gadgets/emoji-picker/src/lib.rs:260-287`, `:311-431`) returning
matches instead of `ScoredEntry`; `frecency::top_items` keeps feeding the
empty-query order (`:261-262`). The empty query returns every emoji with
a shortcode, about 2 000 (1 958 by a reviewer's count; the constant at
`:46` is a ceiling of 10 000). The host lays out 10 columns at the
launcher width, keeps the column on Up and Down, moves by cell on Left
and Right, and shows ":crab: crab" in the caption line. The picker links
`nucleo-matcher` today (`RW/gadgets/emoji-picker/Cargo.toml:17`); with
its own filtering it keeps that dependency.

### 12.4 Invented third-party gadget: "Parcels"

A parcel tracker over the carrier's HTTP API. Its layout has what none
of the bundled gadgets has: a summary header above a list, an inline
that offers to track a number the user typed, sections, status badges
and times as accessories, a detail pane with progress, a timeline, a
delivery photo and a markdown note with a link, a loading state and
polling while the view is open. It needs steps U4 to U6. The token
refresh of 7.5 is left out here.

```toml
[gadget]
id = "parcels"
name = "Parcels"
level = 1
# SQL storage and settings as today (not shown)

[permissions.http]
origins = ["https://api.example-carrier.com", "https://img.example-carrier.com"]

[permissions.opener]
schemes = ["https"]
```

```rust
use torchsnap_gadget_sdk::prelude::*;

struct Parcels;

impl Gadget for Parcels {
    type Msg = Never;

    fn start(_: StartContext) -> Result<(Self, Cmd<Never>), String> {
        Ok((Parcels, Cmd::none()))
    }
}

define_gadget!(Parcels, views: [Board]);

const POLL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
enum BoardMsg {
    Poll,
    OpenTracking(String),
    CopyNumber(String),
    Remove(String),
    /// Start tracking the number typed into the field.
    Track(String),
    /// Task outputs; they never ride in a tree, so they are never encoded.
    #[serde(skip)]
    Fetched(Vec<(String, Result<Tracking, String>)>),
    #[serde(skip)]
    PhotoLoaded(String, Result<Arc<[u8]>, String>),
}

struct Board {
    filter: String,
    /// From the gadget's SQL store; statuses filled by the poll task.
    parcels: Vec<Parcel>,
    refreshing: bool,
    selected: Option<String>,
    photos: HashMap<String, Arc<[u8]>>,
}

/// One status request per parcel, in a row. Keyed: a poll that overtakes a
/// slow one replaces it, and the host aborts what the old one waited on.
fn refresh(numbers: Vec<String>) -> Cmd<BoardMsg> {
    Cmd::task("refresh", async move {
        let mut answers = Vec::with_capacity(numbers.len());
        for number in numbers {
            let answer = http::fetch_async(tracking_request(&number)).await;
            answers.push((number, answer.map_err(describe).and_then(|r| parse_tracking(&r.body))));
        }
        BoardMsg::Fetched(answers)
    })
}

/// The photo is fetched through this gadget's own `http` grant; the host
/// never fetches a URL for a gadget.
fn load_photo(number: String, url: String) -> Cmd<BoardMsg> {
    Cmd::task("photo", async move {
        let answer = http::fetch_async(HttpRequest::get(&url)).await;
        BoardMsg::PhotoLoaded(number, answer.map(|r| Arc::from(r.body)).map_err(describe))
    })
}

impl Board {
    fn numbers(&self) -> Vec<String> {
        self.parcels.iter().map(|parcel| parcel.number.clone()).collect()
    }

    fn reload(&mut self) -> Cmd<BoardMsg> {
        // A local SQL query, called directly.
        self.parcels = load_parcels(&sql_storage::connection());
        self.refreshing = true;
        refresh(self.numbers())
    }

    /// The typed text, when it looks like a tracking number not on the
    /// board yet.
    fn untracked_number(&self) -> Option<&str> {
        let number = self.filter.trim();
        (looks_like_tracking_number(number) && !self.parcels.iter().any(|parcel| parcel.number == number))
            .then_some(number)
    }
}

impl View for Board {
    const NAME: &'static str = "board";
    const PREFIX: Option<&'static str> = Some("parcel ");

    type Context = Parcels;
    type Msg = BoardMsg;

    fn open(_: &Parcels, request: OpenRequest) -> Result<(Self, Cmd<BoardMsg>), String> {
        let mut board = Board {
            filter: request.query,
            parcels: Vec::new(),
            refreshing: false,
            selected: None,
            photos: HashMap::new(),
        };
        // The first tree shows the stored parcels with a loading state.
        let cmd = board.reload();
        Ok((board, cmd))
    }

    fn update(&mut self, _: &Parcels, event: Event<BoardMsg>) -> Cmd<BoardMsg> {
        match event {
            Event::Query(filter) => {
                self.filter = filter;
                Cmd::none()
            }
            Event::Msg(BoardMsg::Poll) => {
                self.refreshing = true;
                refresh(self.numbers())
            }
            Event::Msg(BoardMsg::Fetched(answers)) => {
                self.refreshing = false;
                for (number, answer) in answers {
                    if let Some(parcel) = self.parcels.iter_mut().find(|parcel| parcel.number == number) {
                        parcel.take(answer);
                    }
                }
                Cmd::none()
            }
            Event::Selected { item } => {
                self.selected = item.clone();
                let wanted = item
                    .and_then(|number| self.parcels.iter().find(|parcel| parcel.number == number))
                    .filter(|parcel| !self.photos.contains_key(&parcel.number))
                    .and_then(|parcel| parcel.photo_url.clone().map(|url| (parcel.number.clone(), url)));
                match wanted {
                    Some((number, url)) => load_photo(number, url),
                    // Moving on aborts the request for the previous parcel.
                    None => Cmd::cancel("photo"),
                }
            }
            Event::Msg(BoardMsg::PhotoLoaded(number, Ok(bytes))) => {
                self.photos.insert(number, bytes);
                Cmd::none()
            }
            Event::Msg(BoardMsg::PhotoLoaded(_, Err(problem))) => Cmd::show_message(problem),
            // The opener capability, called directly under its grant.
            Event::Msg(BoardMsg::OpenTracking(url)) => match opener::open_url(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("open the tracking page: {error:?}")),
            },
            Event::Msg(BoardMsg::CopyNumber(number)) => match clipboard::write_text(&number) {
                Ok(()) => Cmd::show_message("Tracking number copied"),
                Err(error) => Cmd::show_message(format!("copy the tracking number: {error:?}")),
            },
            Event::Msg(BoardMsg::Remove(number)) => {
                remove_parcel(&sql_storage::connection(), &number);
                self.reload()
            }
            // The batch holds the user's Enter, so the stamp allows
            // `set-query`: the field empties and the whole board shows,
            // with the new parcel in it (Q6).
            Event::Msg(BoardMsg::Track(number)) => {
                add_parcel(&sql_storage::connection(), &number);
                self.filter.clear();
                Cmd::batch([self.reload(), Cmd::set_query("")])
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<BoardMsg> {
        let shown: Vec<&Parcel> = self.parcels.iter().filter(|parcel| parcel.matches(&self.filter)).collect();
        let (on_the_way, delivered): (Vec<&Parcel>, Vec<&Parcel>) = shown.iter().partition(|parcel| !parcel.delivered());
        let arriving_today = on_the_way.iter().filter(|parcel| parcel.arrives_today()).count();

        // Display nodes above the list: not a stop, no cap on their height
        // (Q13); the list pane of the split below scrolls on its own.
        let summary = ui::hstack()
            .gap(ui::Gap::Medium)
            .child(ui::text(format!("{} on the way", on_the_way.len())).title())
            .child(ui::spacer())
            .when(arriving_today > 0, |row| {
                row.child(ui::badge(format!("{arriving_today} arriving today")).success().key("today"))
            });

        // An inline above the list is the first stop, so typing a number
        // and pressing Enter tracks it.
        let track = self.untracked_number().map(|number| {
            ui::inline(
                "track",
                format!("Track {number}"),
                ui::vstack()
                    .child(ui::text(format!("Track {number}")).title())
                    .child(ui::text("Add it to the board").caption().muted()),
            )
            .primary("Track Parcel", BoardMsg::Track(number.to_owned()))
        });

        let list = ui::list("Parcels")
            .loading(self.refreshing)
            .section("On the way", &on_the_way, |parcel| parcel.number.as_str(), |parcel| parcel_item(parcel))
            .section("Delivered", &delivered, |parcel| parcel.number.as_str(), |parcel| parcel_item(parcel))
            .empty(ui::empty("No parcels tracked").description("Type a tracking number to add it"));

        let detail = self
            .selected
            .as_ref()
            .and_then(|number| self.parcels.iter().find(|parcel| &parcel.number == number))
            .map(|parcel| parcel_detail(parcel, self.photos.get(&parcel.number)));

        ui::vstack()
            .child(summary)
            .when_some(track, |stack, inline| stack.child(inline))
            .child(ui::with_detail(list, detail))
            .into()
    }

    fn subscriptions(&self) -> Sub<BoardMsg> {
        Sub::batch([
            Sub::selection(),
            // Declared, not re-armed: a failed request cannot end the
            // polling. It runs only while the view is open.
            Sub::every("poll", POLL, BoardMsg::Poll),
        ])
    }
}

fn parcel_item(parcel: &Parcel) -> ui::Item<BoardMsg> {
    ui::item(&parcel.number, &parcel.label)
        .subtitle(&parcel.carrier)
        .icon(EntryIcon::HeroIcon("truck".into()))
        .accessory(ui::Accessory::badge(parcel.status_text(), status_tone(parcel.status())))
        .accessory(ui::Accessory::time(parcel.last_event_unix()))
        .primary("Open Tracking Page", BoardMsg::OpenTracking(parcel.url.clone()))
        .copy(Action::labeled("Copy Tracking Number", BoardMsg::CopyNumber(parcel.number.clone())))
        .delete(Action::labeled("Stop Tracking", BoardMsg::Remove(parcel.number.clone())))
}

/// Progress, the photo, a timeline as a group of rows, a note, facts.
fn parcel_detail(parcel: &Parcel, photo: Option<&Arc<[u8]>>) -> ui::Detail<BoardMsg> {
    // A parcel added a minute ago has no events yet. An empty group would
    // only be dropped as a repair (4.7); a line says it instead.
    let timeline: ui::Node<BoardMsg> = if parcel.events().is_empty() {
        ui::text("No tracking events yet").caption().muted().into()
    } else {
        ui::group("History").children(parcel.events().iter().map(|event| {
            ui::hstack()
                .key(&event.id) // keyed: new events do not re-announce old ones
                .gap(ui::Gap::Medium)
                .align(ui::Align::Start)
                .child(ui::icon(EntryIcon::HeroIcon(event.icon().into())).small().muted())
                .child(
                    ui::vstack().child(ui::text(&event.description)).child(
                        ui::hstack()
                            .child(ui::text(&event.location).caption().muted())
                            .child(ui::spacer())
                            .child(ui::time(event.at_unix).date_time()),
                    ),
                )
        }))
        .into()
    };

    ui::detail(
        &parcel.number,
        ui::scroll(
            "parcel",
            ui::vstack()
                .gap(ui::Gap::Large)
                .child(ui::text(&parcel.label).title())
                .child(ui::progress("Delivery progress").fraction(parcel.progress()))
                .when_some(photo, |stack, bytes| {
                    // The bytes cross once per session; later trees name the key.
                    stack.child(ui::image(
                        ui::ImageRef::bytes(format!("photo-{}", parcel.number), bytes.clone()),
                        ui::Alt::text("Delivery photo at the front door"),
                    ))
                })
                .child(timeline)
                // The host parses the markdown once, checks the link against
                // `[permissions.opener]`, and shows "Opens example-carrier.com"
                // in the footer while it is focused.
                .when_some(parcel.note.as_ref(), |stack, note| {
                    stack.child(ui::markdown(format!("{note} [Carrier page]({})", parcel.url)))
                })
                .child(ui::facts([
                    ("Carrier", parcel.carrier.clone()),
                    ("Tracking number", parcel.number.clone()),
                ])),
        ),
    )
}
```

What the protocol does here: the board is on screen before any request
answers; a request never blocks an event; polling is one declaration
that ends with the view; the photo request follows the selection and is
aborted when the user moves on; the photo's bytes cross once while
trees name them; the link shows its host; the inline's action may empty
the field because the batch holds the user's Enter, which a poll result
could never do. Calls: one `open`; one `update` per poll tick and per
finished task; one per rested selection; none while the user arrows
through the rows the host holds.

`ui::dump` of the board, as the host gets it:

```text
stack(vertical)
  stack(horizontal, gap=medium)
    text(title) "2 on the way"                                     id=text#0
    spacer
    badge(success) "1 arriving today"                              key=today
  split(two-fifths)
    collection "Parcels" rows filter=gadget loading=true total=3 offset=0
      section "On the way"
        item 1Z999 "New keyboard" sub="UPS" acc=[badge(accent) "In transit", time 1763560000] slots=[primary, copy, delete]
        item JD014 "Books" sub="DHL" acc=[badge(warning) "Delayed", time 1763550000] slots=[primary, copy, delete]
      section "Delivered"
        item 00340 "Cables" sub="DHL" acc=[badge(success) "Delivered", time 1763400000] slots=[primary, copy, delete]
      empty "No parcels tracked"
    detail for=1Z999
```

## 13. The WIT world

Rewritten from the live files of the `rw-u7` branch (head 10f67584),
which are the source of truth: both packages are at 0.11.0. Nothing in this
section is a target any more; the text below is a copy of the two files and
changes with them. `torchsnap:host` holds the services a gadget imports and
`torchsnap:gadget` holds what it exports and the types both sides share. The
check that keeps the files from drifting away from a release is
`gadgets/released-api/` with `crates/torchsnap-core/tests/api_compatibility/`
(ADR 26); the shapes of 0.11 are in ADR 16.

Reading guide, as the files have them:

- Only `lifecycle` (`enable`, `disable`) is a required export. `gadget-events`,
  `query` and `ui` are optional exports.
- `query` is the former `search`: `describe` reports the prefixes, `answer`
  takes a `query-request` and returns a `query-response`.
- Effects of an update are `list<list<effect>>`, one list per command.
- Requests are started per capability (`http`, `command`,
  `website-metadata`); `requests` keeps `start-sleep`, `cancel`,
  `request-id` and `start-error`. Importing a gated interface without its
  grant refuses the gadget at load.
- Every `*-error` variant of the host package ends in `other(string)`;
  records that grow end in `props: list<prop>`, and the type-only `props`
  interface of the host package holds `value` and `prop`.
- A package may not use a type of the other.

### `torchsnap:gadget@0.11.0` (`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`)

```wit
/// This Source Code Form is subject to the terms of the Mozilla Public
/// License, v. 2.0. If a copy of the MPL was not distributed with this
/// file, You can obtain one at https://mozilla.org/MPL/2.0/.
///
/// Torchsnap gadget interface: what a gadget exports to the host and the
/// types both sides share. The services a gadget calls live in the
/// package `torchsnap:host` (`deps/host/host.wit`). Only `lifecycle` is
/// required; the host treats every other export as optional.
package torchsnap:gadget@0.11.0;

/// The generic property list the UI model builds on.
interface tree {
  variant value {
    text(string),
    int(s64),
    float(f64),
    flag(bool),
    nodes(list<u32>),
    texts(list<string>),
    ints(list<s64>),
    floats(list<f64>),
    data(list<u8>),
  }

  record prop {
    name: string,
    value: value,
  }

  /// One node of a tree. `kind` names a kind of the host's vocabulary,
  /// `key` is its identity among its siblings, and `children` index into
  /// the node table of the tree.
  record node {
    kind: string,
    key: option<string>,
    props: list<prop>,
    children: list<u32>,
  }

  /// A tree as a flat table. Every node is referenced at most once, only
  /// from a lower index, and the root is index 0.
  record tree {
    nodes: list<node>,
    props: list<prop>,
  }

  /// Image bytes, sent once per session under a key.
  record image-bytes {
    key: string,
    bytes: list<u8>,
  }
}

/// Types the exports below share. Ungated.
interface ui-types {
  use tree.{tree, prop, image-bytes};

  /// Minted by the host per gadget, never reused while the process runs.
  type session-id = u64;

  /// A kind this interface has no case for, with its arguments. A host
  /// that does not know the kind drops the whole command (the list of
  /// effects) the extension is in, unless `args` holds `optional:
  /// flag(true)`: then only the extension goes.
  record extension {
    kind: string,
    args: list<prop>,
  }

  /// `value` is JSON, as in `settings.get`.
  record setting-change {
    key: string,
    value: string,
  }

  /// A view of the calling gadget, by name.
  record view-request {
    view: string,
    argument: option<string>,
    /// The query to open with.
    query: option<string>,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// What a gadget asks the host to do about its own UI.
  variant effect {
    /// Hide the launcher.
    dismiss,
    /// What Escape on an empty query does inside a view.
    close-view,
    open-view(view-request),
    /// Open the Settings window on this gadget's section.
    open-settings,
    show-message(string),
    set-query(string),
    /// Key of an item or the inline.
    select(string),
    /// Ask this gadget's `query` again for the query still on screen.
    rerun-query,
    /// A failure after `enable` that Settings shows on the gadget's card
    /// until the gadget clears it.
    report-problem(string),
    /// Remove the problem this gadget reported, once it is solved.
    clear-problem,
    extension(extension),
  }

  record timer {
    key: string,
    interval-ms: u32,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// What a gadget listens to; the host replaces the whole list with
  /// every `gadget-update`.
  variant subscription {
    every(timer),
    /// The view's selection stops.
    selection,
    /// Key of one of the gadget's own settings.
    setting(string),
    extension(extension),
  }

  /// One view, as `ui.describe` reports it.
  record view-info {
    name: string,
    /// What people call the view; the host shows `name` without it.
    title: option<string>,
    /// Typing this prefix opens the view.
    prefix: option<string>,
    /// The host records frecency for the view's items when their actions
    /// run.
    record-frecency: bool,
    props: list<prop>,
  }

  /// What the host shows of the view's collection.
  record collection-state {
    /// The first item the host wants and how many from there, counted
    /// in items; section headers are not counted.
    start: u32,
    count: u32,
    /// The key of the selected item, if one is selected.
    selected: option<string>,
    props: list<prop>,
  }

  /// What a view is told when it closes.
  record close-info {
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// What a view opens with.
  record open-request {
    /// The view's name, as `ui.describe` reported it.
    view: string,
    /// Free text from the `view-request` that opened the view.
    argument: option<string>,
    /// The launcher's text after the prefix.
    query: string,
    /// The window of the view's collection the host wants first and the
    /// key it remembered for the view, as `host-state` carries them in an
    /// update. `none` asks for the first items with nothing selected.
    collection: option<collection-state>,
    props: list<prop>,
  }

  /// Host-owned state a view needs to build its next tree.
  record host-state {
    /// The host refused the previous result's tree, so the next tree is
    /// sent even when it did not change.
    resend: bool,
    collection: option<collection-state>,
    props: list<prop>,
  }

  /// What happened while a view was open.
  variant event {
    /// The launcher's text after the prefix.
    query-changed(string),
    /// The key of the selected stop (an item or the inline); none when
    /// nothing is selected.
    selection-changed(option<string>),
    /// The command of the action the user ran, as the tree carried it.
    action(string),
    /// The key of the timer that fired.
    tick(string),
    setting-changed(setting-change),
    /// Queued by `ui-host.notify`.
    message(string),
    /// A request a task of this session started is done; read it with
    /// `http.take`, `command.take` or `website-metadata.take-fetch`. A
    /// `torchsnap:host` request id.
    completed(u64),
    extension(extension),
  }

  /// What one call of a view answers.
  record view-update {
    /// The whole view; none leaves what the host shows as it is.
    render: option<tree>,
    /// Image bytes not sent before in this session.
    images: list<image-bytes>,
    /// One list per command the view put together. The host judges a list
    /// as a whole: it drops one that holds an `extension` it does not know
    /// unless the extension's args carry `optional: flag(true)`, and keeps
    /// the other lists.
    effects: list<list<effect>>,
    /// Everything the view listens to from now on.
    subscriptions: list<subscription>,
    /// Sessions of this gadget whose tasks were woken in this call. The
    /// host reads the first 8 and ignores an id that names no open view.
    /// A view that names its own id is called again after 50 ms.
    wake: list<session-id>,
    /// A gadget-scope task was woken in this call, so the host calls
    /// `gadget-events.update` next.
    wake-gadget: bool,
    props: list<prop>,
  }
}

/// Required. The only export a gadget must have.
interface lifecycle {
  /// Activate the gadget. Returning `err(string)` signals the
  /// host that initialization failed: the gadget will be
  /// disabled and no further calls dispatched to it. The
  /// error string is logged to the gadget's devtools stream.
  enable: func() -> result<_, string>;

  disable: func();
}

/// Optional on the host side. Everything gadget-wide that is not a query:
/// actions, settings actions, setting changes, shortcuts, scheduled tasks,
/// finished requests and timers all arrive through `update`.
interface gadget-events {
  use ui-types.{effect, extension, setting-change, subscription, session-id};
  use tree.{tree, prop};

  variant gadget-event {
    /// The `command` of an action on one of this gadget's results.
    action(string),
    /// A settings page `action` item ran; its `id`.
    settings-action(string),
    setting-changed(setting-change),
    /// A shortcut id from `[shortcuts.<id>]`.
    shortcut(string),
    /// A schedule id from `[schedules.<id>]` is due.
    scheduled(string),
    /// A request a gadget-scope task started is done; read it with
    /// `http.take`, `command.take` or `website-metadata.take-fetch`.
    completed(u64),
    /// Key of a gadget-scope timer that fired.
    tick(string),
    extension(extension),
  }

  /// What `update` is called with.
  record update-request {
    /// Every event that waited, oldest first. Empty right after
    /// `query.describe`, for the first subscription list.
    events: list<gadget-event>,
    /// Room for what later versions add.
    props: list<prop>,
  }

  record gadget-update {
    /// One list per command, judged as in `view-update.effects`.
    effects: list<list<effect>>,
    /// The gadget's subscriptions from now on.
    subscriptions: list<subscription>,
    /// Sessions of this gadget whose tasks were woken in this call. Tasks
    /// of the gadget itself are announced by `wake-gadget`.
    wake: list<session-id>,
    /// Gadget-scope tasks are still ready after the SDK's round bound;
    /// the host calls `update` again.
    wake-gadget: bool,
    props: list<prop>,
  }

  /// What `stats` is called with.
  record stats-request {
    /// The `id` of the settings page `stats` item.
    item: string,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// Called with every event that waited. The host calls it once with no
  /// events right after `query.describe`, for the first subscription list.
  update: func(request: update-request) -> result<gadget-update, string>;

  /// The rows of a settings page `stats` item: a tree of one `ts.facts`
  /// node, each fact a row.
  stats: func(request: stats-request) -> result<tree, string>;
}

/// Imported. Ungated. The gadget's always-on entries, which the host
/// matches against every query itself, without calling the gadget.
interface catalog {
  use tree.{tree, prop};

  /// What the host did with a published catalog.
  record publish-outcome {
    /// The host took the catalog. A catalog it refused leaves the previous
    /// entries in place.
    accepted: bool,
    /// How many items past the cap of 512 the host cut. Zero when the
    /// catalog was refused.
    cut: u32,
    /// Why the host refused the catalog; `none` when it took it.
    reason: option<string>,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// Replaces the published entries: a `ts.results` tree of `ts.item`
  /// nodes, the gadget's whole catalog. An empty tree clears it.
  ///
  /// The host ignores an item's `score` and highlight properties and
  /// scores each entry against the query itself. It keeps at most 512
  /// items and cuts the rest. A tree it refuses (another root, a broken
  /// table, over the node, text or property caps) leaves the previous
  /// entries in place and writes a `gadget.catalog` record; it never traps
  /// the call. A tree too large to lift within the hostcall fuel fails the
  /// call like the arguments of any other import. The entries count from
  /// the next keystroke, and the host drops them when the gadget stops.
  publish: func(entries: tree) -> publish-outcome;
}

/// Optional. What the gadget answers to a query typed in the launcher.
interface query {
  use tree.{tree, prop};

  /// What the host asks of a gadget for one query.
  record query-request {
    query: string,
    /// The prefix the query came behind, one of `query-info.prefixes`.
    matched-prefix: option<string>,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// What the gadget says about itself, from constants in its code.
  record query-info {
    /// The prefixes the gadget answers to; `answer` gets a query behind
    /// one of them with `matched-prefix` set.
    prefixes: list<string>,
    props: list<prop>,
  }

  /// What `answer` returns: up to two trees.
  record query-response {
    /// The rows, a `ts.results` tree of `ts.item` nodes. `none` means
    /// the gadget takes no part in the list: the host sends no batch for
    /// it, and on a rerun the rows it sent before stay. `some` with no
    /// items is an answer of no rows, which removes the rows it sent
    /// before.
    results: option<tree>,
    /// An inline view for the space above the results, a `ts.inline`
    /// tree. Needs the `inline-view` permission. `none` removes the
    /// gadget's inline view for the query, on a rerun too: a gadget that
    /// wants to keep it sends it again.
    inline: option<tree>,
    /// Asks the host to call `gadget-events.update` again: tasks `answer`
    /// started were still ready when the call had to stop, or asked for
    /// effects that leave with an update.
    wake-gadget: bool,
    /// Room for what later versions add.
    props: list<prop>,
  }

  /// Called once after `enable`; the host keeps the answer until the
  /// gadget is disabled.
  describe: func() -> query-info;

  /// Gadget-driven query. Called on every keystroke. Returns scored
  /// results directly (call-return, no streaming).
  answer: func(request: query-request) -> query-response;
}

/// Optional on the host side. The gadget's views: each open view is a
/// session the host mints an id for.
interface ui {
  use ui-types.{session-id, open-request, view-info, event, host-state, view-update, close-info};

  /// Every view of the gadget. Called once after `enable` and
  /// `query.describe`, before the gadget takes part in any query.
  describe: func() -> list<view-info>;

  /// Build the model of a new session and its first tree. An error opens
  /// nothing; the host shows the text.
  open: func(session: session-id, request: open-request) -> result<view-update, string>;

  /// Every event that waited for this session, oldest first, and the host
  /// state. `events` is empty when only the state changed.
  update: func(session: session-id, events: list<event>, state: host-state) -> result<view-update, string>;

  /// The session is gone.
  close: func(session: session-id, info: close-info);
}

/// Imported. Ungated.
interface ui-host {
  use ui-types.{session-id};

  /// Queue `message` for one session of this gadget, or for all of them
  /// with none. Returns at once; does nothing without a session.
  notify: func(session: option<session-id>, message: string);
}

/// ─── The gadget world ───────────────────────────────────
world gadget {
  import torchsnap:host/props@0.11.0;
  import torchsnap:host/logging@0.11.0;
  import torchsnap:host/clipboard@0.11.0;
  import torchsnap:host/sql-storage@0.11.0;
  import torchsnap:host/frecency@0.11.0;
  import torchsnap:host/settings@0.11.0;
  import torchsnap:host/opener@0.11.0;
  import torchsnap:host/requests@0.11.0;
  import torchsnap:host/http@0.11.0;
  import torchsnap:host/filesystem@0.11.0;
  import torchsnap:host/assets@0.11.0;
  import torchsnap:host/command@0.11.0;
  import torchsnap:host/platform@0.11.0;
  import torchsnap:host/path-resolver@0.11.0;
  import torchsnap:host/website-metadata@0.11.0;
  import tree;
  import ui-types;
  import catalog;
  import ui-host;

  export lifecycle;
  export gadget-events;
  export query;
  export ui;
}
```

### `torchsnap:host@0.11.0` (`gadgets/gadget-sdk/wit/deps/host/host.wit`)

```wit
/// This Source Code Form is subject to the terms of the Mozilla Public
/// License, v. 2.0. If a copy of the MPL was not distributed with this
/// file, You can obtain one at https://mozilla.org/MPL/2.0/.
///
/// Torchsnap host services: what the host provides to gadgets. `clipboard`,
/// `sql-storage`, `opener`, `filesystem`, `path-resolver`, `http`, `command`
/// and `website-metadata` are gated by the gadget's manifest: a gadget that
/// imports one without its grant is refused at load. `logging`, `platform`,
/// `assets`, `requests`, `settings`, `frecency` and the type-only `props`
/// are open to every gadget.
package torchsnap:host@0.11.0;

/// ─── Host imports (provided by the host to gadgets) ─────
/// The properties a host record may grow. A record that ends in `props`
/// can gain a property in a later minor version without a new field: a
/// host ignores a property it does not know, and a gadget ignores one it
/// does not know. Type-only, like `tree`'s `prop`; the host package has
/// its own copy, as a package may not use another package's types.
interface props {
  /// The value of a property.
  variant value {
    text(string),
    int(s64),
    float(f64),
    flag(bool),
    texts(list<string>),
    data(list<u8>),
  }

  /// One named property of a record.
  record prop {
    name: string,
    value: value,
  }
}

interface logging {
  /// Severity of a record.
  enum level {
    trace,
    debug,
    info,
    warn,
    error,
  }

  /// The value of a field. There is no unsigned variant: the SDK
  /// writes an unsigned integer above the largest `s64` as text.
  variant value {
    text(string),
    int(s64),
    float(f64),
    flag(bool),
    /// A duration in microseconds.
    duration-us(u64),
  }

  /// One typed key-value pair of a record.
  record field {
    key: string,
    value: value,
  }

  /// True while the host takes a record of `level`. A gadget skips
  /// formatting its message and fields while this is false. What the
  /// host takes depends on how it runs, so a gadget asks once per
  /// record and does not remember the answer.
  enabled: func(level: level) -> bool;

  /// Write one record. `duration-us` is the time, in microseconds, of
  /// the whole thing the record reports. Parts of it are `duration-us`
  /// fields. The host adds the gadget id and the operation that is
  /// calling the gadget, so a gadget passes no ids.
  log: func(level: level, message: string, fields: list<field>, duration-us: option<u64>);
}

/// System clipboard write access.
///
/// WASM gadgets have no direct access to host APIs, so the
/// host exposes the clipboard through this interface. It has a single
/// write-text operation so gadgets can copy results to the
/// clipboard from inside `gadget-events.update` or any other
/// guest entry point.
///
/// Read access (paste, query) is intentionally NOT exposed.
/// Reading the clipboard from a sandboxed gadget would let
/// any gadget slurp arbitrary content the user has copied
/// from other applications, which is a privacy footgun.
/// Gadgets that need clipboard read should stay native or
/// wait for an explicit, audited extension of this
/// interface.
interface clipboard {
  /// Error type for clipboard operations.
  variant clipboard-error {
    /// Reserved for the user-activation rule: a write outside the window
    /// after a key press. This host does not give it yet.
    permission-denied(string),
    /// The host clipboard backend reported a failure; the string is its
    /// diagnostic.
    other(string),
  }

  /// Write `text` to the system clipboard.
  write-text: func(text: string) -> result<_, clipboard-error>;
}

/// Per-gadget SQLite storage.
///
/// Each gadget gets an isolated database file at
/// `<app_data_dir>/gadget-home/<gadget-id>/sql/storage.sqlite3`. The host
/// creates the file and applies the migration files declared
/// in `manifest.toml`'s `[storage.sql]` table before the
/// guest's `enable()` runs. Gadgets obtain lightweight
/// connection handles via `connection()` and use them to
/// issue queries.
///
/// Gadgets are responsible for scoring, ordering, and
/// `IN (...)` expansion on their side — the WIT `sql-value`
/// variant intentionally omits the host's internal `List`
/// variant. Use `serde_json` (or any other serialization)
/// to marshal complex types in and out of `text` /
/// `blob` columns.
///
/// Bridge-level failures (missing migration file, malformed
/// SQL, filesystem permission) surface as an `enable()`
/// error on the host side — the guest never sees them.
/// Per-statement errors surface from `execute` / `query`.
interface sql-storage {
  /// A database value matching SQLite's five storage classes.
  /// Gadgets build query parameters and read result rows in
  /// terms of this variant.
  variant sql-value {
    null,
    integer(s64),
    real(f64),
    text(string),
    blob(list<u8>),
  }

  /// Why a statement or a connection failed. A statement that the host
  /// had to give up because it did not stop at its time limit, and a
  /// database that needed more memory than a gadget may use, are no case
  /// of this: they end the call. A statement that stopped at its time
  /// limit, an FTS5 rebuild that used up its time, and one that was
  /// stopped because the gadget is being turned off come back as `other`
  /// with the reason, and the call goes on.
  variant sql-error {
    /// The database has no room left: the disk is full, or the gadget's
    /// size bound is reached.
    full,
    /// A value, a row or a result is longer than SQLite or the host allows,
    /// or the statement compiles to more instructions than a statement may.
    too-large,
    /// Another connection holds the database and the statement waited as
    /// long as it may.
    busy,
    /// A constraint failed. The text names the call and gives SQLite's
    /// words, which name the constraint, cut to 4 KiB.
    constraint(string),
    /// The statement does not parse, names what does not exist, is more
    /// than one statement, has the wrong number of parameters, goes past
    /// one of SQLite's limits on its shape (columns, function arguments,
    /// variables, the depth of an expression or of triggers, the terms of
    /// a compound select), is a SELECT sent to `execute`, or is one the
    /// host does not run for a gadget. The text is cut to 4 KiB like the
    /// other texts.
    invalid-statement(string),
    /// A failure no case above names, with its text cut to 4 KiB. Also a
    /// connection asked for while the gadget's database is not open.
    other(string),
  }

  resource sql-handle {
    /// Execute a statement that modifies data (INSERT,
    /// UPDATE, DELETE). Returns the number of rows
    /// affected.
    execute: func(sql: string, params: list<sql-value>) -> result<u64, sql-error>;
    /// Execute a SELECT and return all matching rows. Each
    /// row is a list of column values matching the SELECT's
    /// column order.
    query: func(sql: string, params: list<sql-value>) -> result<list<list<sql-value>>, sql-error>;
    /// Rebuild the database without the free pages that deleted
    /// rows left, so the file shrinks. The host runs SQLite's
    /// `VACUUM` under the call's time limit, the same as a
    /// statement; call it from `update` or a task, not from
    /// `query.answer`. Fails inside an open transaction. Takes time and
    /// temporary disk space in proportion to the database, and the
    /// copy back into the file is a step no time limit stops.
    vacuum: func() -> result<_, sql-error>;
  }

  /// Obtain a connection handle to the gadget's database.
  /// The host initializes the database (file creation,
  /// migrations) before the guest's `enable()` runs, so
  /// this succeeds for gadgets that declare `[storage.sql]` in their
  /// manifest; for an instance that has no open database it is
  /// `sql-error.other`. The handle is released automatically via WIT
  /// resource drop semantics when the gadget lets it go out of scope.
  /// A gadget that holds more handles than the host's table takes is
  /// stopped, as with any other resource.
  connection: func() -> result<sql-handle, sql-error>;
}

/// Gadget-scoped frecency tracking.
///
/// The host already records selections automatically before
/// it hands an action to the gadget and applies frecency score bonuses
/// to every query gadget's results after `query.answer` returns
/// — neither path requires the gadget to do anything. This
/// interface exists for the narrower case of gadgets that
/// need to *read* frecency state to drive their own UI, e.g.
/// the emoji picker's empty-query browse mode, which surfaces
/// the user's most-used emoji when the query is just the
/// prefix character.
///
/// All calls are namespaced to the gadget's own ID — gadgets
/// cannot read other gadgets' frecency data, same guarantee
/// as the `settings` interface.
interface frecency {
  use props.{prop};

  /// A single item with its computed frecency score. `key` is the key
  /// the gadget's tree gave the item. `score` is opaque: gadgets should
  /// treat it as a relative ordering key, not an absolute magnitude.
  record frecency-item {
    key: string,
    score: u32,
    props: list<prop>,
  }

  /// Whether frecency tracking is currently enabled. When
  /// false, `top-items` always returns empty and any
  /// frecency-driven UI should fall back to a static order.
  is-enabled: func() -> bool;

  /// Top-N items by frecency score, highest first. Items
  /// with zero score are omitted. Returns an empty list
  /// when frecency is disabled or no history exists. `none` reads the
  /// items of the result list, `some(name)` the items of the view of the
  /// gadget with that name, each by the key the tree gave it. The name is
  /// matched byte for byte. A key that starts with `view:<name>:` belongs to
  /// the view `name`, so the prefix `view:` is reserved: the result list
  /// keeps no key that starts with it.
  top-items: func(view: option<string>, limit: u32) -> list<frecency-item>;
}

/// Read settings from this gadget's namespace.
///
/// Gadgets are confined to keys under `gadgets.<gadget-id>.`
/// — the host strips the prefix transparently. There is no
/// way to read other gadgets' settings or host-level keys.
///
/// Returned values are JSON-encoded strings (`true`, `42`,
/// `"hello"`, `{"a":1}`, …) so any TOML-compatible value
/// shape can cross the WIT boundary without inventing a
/// dedicated value variant. The gadget parses the JSON
/// into whatever shape it expects.
///
/// `none` means the key has never been set in the store,
/// neither by the manifest's `[settings]` defaults nor by a
/// runtime write. Gadgets typically fall back to a hard-coded
/// default in that case (the same default that lives in
/// `manifest.toml`).
interface settings {
  /// Returns the JSON-encoded value for `key`, or `none` if unset.
  /// `key` is relative to the gadget's namespace.
  get: func(key: string) -> option<string>;
}

/// Opens URLs and filesystem paths via the OS default handler chain
/// (browser, mail client, registered application, file manager).
///
/// WASM gadgets have no direct access to the host's opener. This
/// interface exposes three operations:
///
/// - `open-url`     — open a URL with the registered scheme handler.
/// - `open-path`    — open a filesystem path with the registered
///                    application (Finder/Explorer/xdg-mime resolution).
/// - `reveal-path`  — reveal a filesystem path in the OS file manager.
///
/// Gadgets declare each capability under `[permissions.opener]` in
/// `manifest.toml`. A gadget that imports `opener` without the section is
/// refused at load; a scheme, a path or a reveal the section does not grant
/// is `permission-denied` on the call.
///
/// ```toml
/// [permissions.opener]
/// schemes      = ["https", "http"]   # for open-url
/// open-path    = true                # for open-path
/// reveal-path  = true                # for reveal-path
/// ```
///
/// The boolean gates intentionally do not constrain *which* paths the
/// gadget may target. A path-root allowlist would not narrow the
/// malicious-author threat (the malicious payload can ship inside the
/// gadget archive itself), and the legitimate use cases require broad
/// access. The trust signal is at the manifest-declaration level: a
/// gadget that can `open-path` is trusted to launch arbitrary registered
/// handlers; a gadget that cannot, cannot.
interface opener {
  /// Error variants shared by every `opener` operation: one variant per
  /// semantic category, and `other` for what no category names.
  variant opener-error {
    /// The gadget's manifest does not grant the required capability:
    /// the URL's scheme is not in `[permissions.opener] schemes` for
    /// `open-url`, `open-path = false` for `open-path`, or
    /// `reveal-path = false` for `reveal-path`. The string describes
    /// the missing capability so gadget authors can fix their
    /// manifest.
    permission-denied(string),
    /// The URL passed to `open-url` failed to parse. Only emitted by
    /// `open-url`. The string is the offending URL.
    invalid-url(string),
    /// `open-path` or `reveal-path` was given a path that is not
    /// absolute. The string is `relative path`.
    invalid-path(string),
    /// The host's opener / reveal backend reported a failure: no
    /// registered handler for the URL scheme or path type, file
    /// inaccessible, a platform-specific failure mode. The string carries
    /// the backend's diagnostic message.
    other(string),
  }

  /// Open `url` in the OS default handler. Returns
  /// `permission-denied` if the scheme is not in the gadget's
  /// declared allowlist, `invalid-url` if `url` is not parseable,
  /// or `other` if the OS-level opener call fails.
  open-url: func(url: string) -> result<_, opener-error>;

  /// Open `path` with the OS-registered application for that path's
  /// type (LaunchServices on macOS, GIO on Linux, ShellExecute on
  /// Windows). Requires `open-path = true` in the gadget's
  /// `[permissions.opener]` block. `path` must be absolute; any other
  /// string, including a URL, fails with `invalid-path`.
  open-path: func(path: string) -> result<_, opener-error>;

  /// Reveal `path` in the OS file manager (Show in Finder, Show in
  /// Files, Show in Explorer). Requires `reveal-path = true` in the
  /// gadget's `[permissions.opener]` block. `path` must be absolute; any
  /// other string, including a URL, fails with `invalid-path`.
  reveal-path: func(path: string) -> result<_, opener-error>;
}

/// Read-only access to host filesystem paths declared in the gadget's
/// manifest.
///
/// Gadgets declare an exact-or-glob allowlist under
/// `[permissions.filesystem]` in `manifest.toml`. The host expands
/// `${home}` / `${xdg-config}` / `${xdg-data}` substitutions (same
/// vocabulary as `[[permissions.command]]` and `path_resolver::resolve`),
/// canonicalizes the resulting patterns to resolve OS-level symlinks
/// (`/var → /private/var` on macOS, etc.), compiles them into a
/// `GlobSet`, and stores it on the per-gadget instance.
///
/// ```toml
/// [permissions.filesystem]
/// read = [
///     "${xdg-config}/myapp/config.toml",
///     "/var/lib/myapp/data/*.json",
/// ]
/// ```
///
/// Glob syntax: `*` matches a single path segment; `**` matches
/// across segments. `?`, character classes, and brace alternation
/// are intentionally not supported — a smaller surface area is
/// easier to audit, and exact paths cover the common case.
///
/// At call time the host:
/// 1. Rejects requested paths containing `..`, `.`, or `//` segments.
/// 2. Canonicalizes the path via `std::fs::canonicalize`, which
///    resolves symlinks all the way to the real target.
/// 3. Matches the canonicalized real path against the manifest's
///    canonicalized `GlobSet`. A match means "allowed"; anything
///    else is `permission-denied`.
///
/// The canonicalization step is what makes "follow symlinks" safe:
/// a symlink located inside an allowed pattern that points outside
/// the allow set is rejected because the resolved real path is no
/// longer covered.
///
/// Each call blocks the guest until the host returns. WASM guests
/// have no async runtime, and the host scheduler keeps other
/// gadgets responsive while one gadget waits on a read.
interface filesystem {
  use props.{prop};

  /// Error variants for `read`, `metadata` and the others of this
  /// interface: one variant per semantic category, and `other` for what no
  /// category names.
  variant fs-error {
    /// The request path validates and exists, but is not covered by
    /// the gadget's manifest allowlist. Message is the request path
    /// (post-canonicalization) for diagnostics.
    permission-denied(string),
    /// The request path was syntactically rejected before I/O —
    /// non-absolute, contained `..`/`.`/`//` segments, was empty,
    /// or contained a NUL byte. Message includes the offending
    /// path for diagnostics.
    invalid-path(string),
    /// The request path is well-formed but no such file exists.
    not-found,
    /// The file is in iCloud and not on this Mac. Only a view's call gets
    /// this: any other call waits for the download. Read it in a task of
    /// the gadget, which a view starts through `to_gadget`.
    not-downloaded,
    /// The file is longer than the host reads. The number is the limit in
    /// bytes.
    too-large(u64),
    /// The path names something that is not a regular file: a directory,
    /// a FIFO or a device.
    not-a-file,
    /// The host's filesystem layer reported an error while reading
    /// (permission failure on the underlying file, I/O error,
    /// canonicalization failure that wasn't `not-found`). Message
    /// captures the OS-level diagnostic.
    io(string),
    /// A failure no case above names.
    other(string),
  }

  /// Metadata about a file. `size-bytes` is the on-disk byte length;
  /// `modified-unix-ms` is the modification time as Unix epoch
  /// milliseconds; `is-symlink` reports whether the requested
  /// path is itself a symlink — observed *before* symlink
  /// resolution, so a gadget can tell when its allowlist let
  /// it through a symlink rather than a real file.
  record file-metadata {
    size-bytes: u64,
    modified-unix-ms: u64,
    is-symlink: bool,
    props: list<prop>,
  }

  /// Read the full contents of `path`. Resolves symlinks; the real
  /// target must also match the manifest allowlist. Gadgets that
  /// need a string interpret the returned bytes themselves
  /// (`String::from_utf8_lossy` etc.).
  read: func(path: string) -> result<list<u8>, fs-error>;

  /// Probe whether `path` is readable by this gadget. Returns
  /// `true` when the path exists and is covered by the manifest
  /// allowlist; `false` for *all* other reasons (path missing,
  /// path denied, syntactically invalid, I/O error). The conflated
  /// `false` is intentional — it lets a gadget walk a list of
  /// candidate paths and pick the first usable one without
  /// branching on error variants.
  exists: func(path: string) -> bool;

  /// Return metadata for `path`. Same allowlist gate as
  /// `read`.
  metadata: func(path: string) -> result<file-metadata, fs-error>;
}

/// Per-gadget asset access.
///
/// Every WASM gadget can read files from inside its own `.torchsnap`
/// archive (or development directory) via this interface. Gadgets do
/// NOT opt in — there is no `[permissions.assets]` section. The
/// guarantee is spatial: paths are validated by the same
/// `validate-gadget-path` guard that governs every other gadget-file
/// read on the host side, so the interface can only reach files
/// already inside the gadget root.
///
/// Bytes cross the WIT boundary in full on every `read` call — the
/// host holds no cached handle. Gadgets that need to retain an asset
/// should keep one copy in their own linear memory after reading.
///
/// Typical use: load a bundled JSON database at `enable()` time.
/// ```ignore
/// let bytes = assets::read("data/bangs.json")?;
/// ```
interface assets {
  /// Error variants for `read` and `exists`: one variant per semantic
  /// category, and `other` for what no category names.
  variant assets-error {
    /// The path is outside the gadget root, or syntactically invalid
    /// (absolute, backslash-separated, contains `..` traversal, NUL
    /// byte, Windows drive letter, or empty). Message includes the
    /// offending path.
    invalid-path(string),
    /// The path validates but no such file exists inside the gadget.
    not-found,
    /// The host's filesystem (or archive) layer reported an error
    /// while reading. Permission problems, corrupt archives, etc.
    io(string),
    /// A failure no case above names, such as a call from a gadget the
    /// host holds no source for.
    other(string),
  }

  /// Read a file inside the gadget. `path` is relative to the gadget
  /// root, same convention as `manifest.toml` path fields.
  read: func(path: string) -> result<list<u8>, assets-error>;

  /// Check whether a file exists inside the gadget without reading
  /// its bytes. Useful for optional assets (e.g. a bundled fallback
  /// that may or may not ship depending on the build).
  exists: func(path: string) -> result<bool, assets-error>;
}

/// Runtime OS and CPU architecture detection.
///
/// WASI does not expose either to guests. Gadgets making
/// platform-conditional decisions (different binaries on different
/// OSes, different default paths, OS-gated features) need this signal.
/// No permission is required: the values are informational and do not
/// widen the sandbox.
interface platform {
  variant os {
    macos,
    linux,
    windows,
    other(string),
  }

  variant arch {
    x86-64,
    aarch64,
    other(string),
  }

  /// The host's operating system.
  current-os: func() -> os;

  /// The host's CPU architecture.
  current-arch: func() -> arch;
}

/// Resolve manifest substitution variables at runtime.
///
/// Gadgets declare `${...}` substitution variables in
/// `[[permissions.command]]` `path-under` roots, `literal` values, and
/// per-rule `cwd`. The host resolves them at bridge construction time.
/// To construct argv strings that satisfy a `path-under` constraint
/// referencing host-resolved paths, the gadget needs the same resolved
/// values — that is what this interface provides.
///
/// Recognized variables match the manifest set:
/// `gadget-data`, `gadget-archive`, `home`, `xdg-config`, `xdg-data`.
///
/// A gadget that imports it declares `path-resolver = true` under
/// `[permissions]`; without it the gadget is refused at load. The values are
/// informational, and the recognized list is closed (the host controls it).
///
/// ```ignore
/// let helper = path_resolver::resolve("${gadget-archive}/bin/helper")?;
/// command::run(helper).arg("--version").output().await?;
/// ```
interface path-resolver {
  variant resolve-error {
    /// A `${name}` token's `name` is not in the recognized list.
    /// The string is the offending name.
    unknown-variable(string),
    /// A `${` was not closed by `}` before the end of the template.
    /// The string is the partial token (everything after the `${`)
    /// for diagnostic display.
    unterminated(string),
    /// A failure no case above names.
    other(string),
  }

  /// Substitute every `${name}` token in `template` with the
  /// corresponding host-resolved path. Plain text passes through
  /// unchanged.
  resolve: func(template: string) -> result<string, resolve-error>;
}

/// Start work without waiting for it. A started request has an id; its
/// `completed` event names the id, and the interface that started it has
/// the `take` that reads the outcome (`http.take`, `command.take`,
/// `website-metadata.take-fetch`). A sleep has no outcome to take.
///
/// Ungated: `start-sleep` needs no grant. The interfaces that start work on
/// a capability (`http`, `command`, `website-metadata`) are gated, and a
/// gadget that imports one without its grant is refused at load.
interface requests {
  /// Minted by the host per gadget when a request starts, never reused
  /// while the process runs. Every function that takes an id looks it up by
  /// (calling gadget, id); a foreign id behaves like an unknown one.
  type request-id = u64;

  /// Why the host did not start a request.
  variant start-error {
    /// The gadget's manifest does not grant what the request needs: an
    /// origin off the allowed list, a private address, a command no rule
    /// accepts, or an argument, working directory, variable or stdin the
    /// rule does not allow. The string says what.
    permission-denied(string),
    /// The input is malformed whatever the manifest says: a URL or method
    /// that does not parse, a domain that is not a bare host.
    invalid-argument(string),
    /// The host cannot take another request now: too many are running or
    /// waiting, the gadget is being turned off, or the view that would own
    /// the request is closed.
    busy(string),
    /// The call is not one a request may start from.
    not-in-call,
    /// Any other reason, such as a process that could not be spawned. The
    /// string says why.
    other(string),
  }

  /// Wait `duration-ms` milliseconds, once, clamped to at least 50. The
  /// `completed` event names the id; there is nothing to take.
  start-sleep: func(duration-ms: u32) -> result<request-id, start-error>;

  /// Stop the work. No `completed` event follows. Unknown ids are ignored.
  cancel: func(request: request-id);
}

/// Shared host service that fetches, caches, and serves per-domain
/// website metadata (title, description, favicon).
///
/// The cache is shared across gadgets — a favicon fetched for one
/// domain by gadget A is immediately available to gadget B. Favicon
/// images are stored as host-owned files; gadgets receive a
/// reference ready to use as an icon in search results.
///
/// Gated by `[permissions]\nwebsite-metadata = true` in the manifest: a
/// gadget that imports `website-metadata` without that flag is refused at
/// load.
interface website-metadata {
  use requests.{request-id, start-error};
  use props.{prop};

  /// Cached metadata payload.
  record cache-entry {
    title: option<string>,
    description: option<string>,
    /// The favicon as an asset reference: a path the host serves or a
    /// `torchsnap-favicon://` URL, to use as an `asset-icon`. `none` when
    /// the site has no favicon.
    favicon: option<string>,
    props: list<prop>,
  }

  /// Result of a lookup. `pending` is only ever returned by `lookup`
  /// on a cold cache. The outcome of `start-fetch` is one of the
  /// other three variants (or an error).
  variant lookup-result {
    hit(cache-entry),
    reachable-no-data,
    unreachable,
    pending,
  }

  variant website-metadata-error {
    /// Domain string is empty, oversized, or contains characters
    /// that aren't valid in a bare domain (scheme, path, port,
    /// whitespace, ...). PSL validation is the gadget's job.
    invalid-domain(string),
    /// A failure no case above names.
    other(string),
  }

  /// Look up metadata for a registrable domain in the cache. `domain` must
  /// be a bare host string — no scheme, path, port, or query. A cold cache
  /// answers `pending` and starts no fetch; `start-fetch` fetches.
  lookup: func(domain: string) -> result<lookup-result, website-metadata-error>;

  /// Fetch the metadata of `domain` without waiting, as `lookup` does not
  /// on a cold cache. `domain` is judged as for `lookup`: one that is not a
  /// bare host is `start-error.invalid-argument`.
  start-fetch: func(domain: string) -> result<request-id, start-error>;

  /// The outcome of a fetch whose `completed` event arrived: a
  /// `lookup-result` (`unreachable` when the site cannot be reached), or
  /// the error. `none` when the host holds none: already taken, or the
  /// call that delivered the event has returned.
  take-fetch: func(request: request-id) -> option<result<lookup-result, website-metadata-error>>;
}

/// Outbound HTTP, started without waiting. Imported only by a gadget whose
/// manifest declares `[permissions.http]` with allowed origins; a gadget
/// that imports `http` without that grant is refused at load. The origin
/// `"*"` opts the gadget into trust-all mode.
///
/// ```toml
/// [permissions.http]
/// origins = ["https://api.duckduckgo.com"]
///
/// # or trust-all:
/// origins = ["*"]
/// ```
///
/// `start` returns an id and the request runs on the host; the `completed`
/// event names the id and `take` reads the outcome (see `requests`).
interface http {
  use requests.{request-id, start-error};
  use props.{prop};

  /// HTTP method. The six common methods are named variants; `other(string)`
  /// covers non-standard methods (WebDAV, etc.) without exposing the common
  /// cases to typos.
  variant http-method {
    get,
    post,
    put,
    patch,
    delete,
    head,
    other(string),
  }

  /// An HTTP request issued by a WASM gadget through the host.
  ///
  /// `timeout-ms: none` delegates to the host default. `max-body-bytes:
  /// none` delegates to the host default (guards against unbounded
  /// downloads). `insecure-tls: true` disables TLS certificate
  /// verification for the request, required for talking to local daemons
  /// that ship a self-signed certificate (Docker over TLS, k3s, ...). The
  /// origin allowlist still gates which endpoint the gadget can reach.
  record http-request {
    url: string,
    method: http-method,
    headers: list<tuple<string, string>>,
    body: option<list<u8>>,
    timeout-ms: option<u32>,
    max-body-bytes: option<u64>,
    insecure-tls: bool,
    props: list<prop>,
  }

  /// The HTTP response returned to a WASM gadget. Status `100` to `599`
  /// is a successful round-trip: `4xx` and `5xx` are application-level
  /// outcomes, not errors. `http-error` covers only cases where no HTTP
  /// response was produced.
  record http-response {
    status: u16,
    headers: list<tuple<string, string>>,
    body: list<u8>,
    props: list<prop>,
  }

  /// Transport-level errors of an HTTP request. Each variant covers a single
  /// category so gadgets can produce precise UX (e.g. distinguishing
  /// "daemon not running" from "auth failure" without string-matching).
  variant http-error {
    /// A redirect hop left the allowed origins (the string is that hop's
    /// origin, `<origin> is a private address` for a private one) or a
    /// DNS answer was a private address (`<host> resolves to the private
    /// address <address>`). An origin off the list at the start is
    /// `start-error.permission-denied`, not this.
    permission-denied(string),
    /// TCP / Unix-socket connect failed before any HTTP exchange:
    /// daemon not listening, port closed. Message is the underlying
    /// OS-level diagnostic.
    connection-refused(string),
    /// The request exceeded the configured or host-default timeout.
    timeout,
    /// DNS resolution failed for the request URL's host.
    dns-failed(string),
    /// TLS handshake / certificate validation failed. Set
    /// `insecure-tls: true` on the request to bypass certificate
    /// validation when talking to a self-signed local endpoint.
    tls-failed(string),
    /// A transport-level failure that doesn't fit the categories
    /// above. Message captures the underlying diagnostic.
    other(string),
  }

  /// Start `request`. `err` means the host did not start it; a URL or
  /// method that does not parse is `invalid-argument`, an origin off the
  /// list `permission-denied`.
  start: func(request: http-request) -> result<request-id, start-error>;

  /// The outcome of a request whose `completed` event arrived. `none` when
  /// the host holds none: already taken, or the call that delivered the
  /// event has returned.
  take: func(request: request-id) -> option<result<http-response, http-error>>;
}

/// Runs a system process and captures its output. Imported only by a gadget
/// whose manifest declares at least one `[[permissions.command]]` rule; a
/// gadget that imports `command` without one is refused at load. Each rule
/// names a `binary` plus per-position argv constraints; a start must match
/// exactly one rule or the host answers `start-error.permission-denied`.
/// The matcher is pure and the manifest validator rejects any pair of rules
/// whose argv shapes could both accept the same call, so a permission
/// decision can never silently depend on rule ordering.
///
/// Constraints are defense-in-depth: they restrict the *shape* of
/// invocations, not the consequences of running a binary. A gadget
/// granted `git` will inherit whatever `git` reads from
/// `~/.gitconfig` and `/etc/gitconfig`. Argv constraints meaningfully
/// defend against unintentional misuse and against compositional
/// attacks where a gadget with `http` would otherwise pull
/// arbitrary paths from a remote response. They do not make a
/// determined malicious gadget author safe; that is a
/// distribution-time problem (see ADR 0019).
///
/// No shell. Argv goes directly to `Command::new(binary).args(args)`;
/// there is no shell tokenization step and no `/bin/sh -c` wrapping.
/// No streaming, no PTY, no persistent process handles.
///
/// ```toml
/// [[permissions.command]]
/// binary = "mdfind"
/// argv   = [
///   { kind = "literal", value = "kMDItemContentType == 'com.apple.application-bundle'" },
/// ]
///
/// [[permissions.command]]
/// binary = "git"
/// argv   = [
///   { kind = "literal", value = "log" },
///   { kind = "rest", constraint = { kind = "any-string" } },
/// ]
/// ```
interface command {
  use requests.{request-id, start-error};
  use props.{prop};

  /// Per-call options. All fields except `args` are optional; omitted
  /// fields fall back to the rule's `[[permissions.command]]` defaults
  /// or the host's hard ceilings.
  record command-options {
    /// Argument vector. Each element is matched per-position against
    /// the rule's argv constraints.
    args: list<string>,
    /// Working directory: an absolute path without `..` at or below the
    /// matching rule's `cwd` root that neither lies in nor contains the
    /// host's data directory, or `permission-denied`. A rule without
    /// `cwd` accepts none. When omitted, the program runs in the
    /// rule's `cwd` root, or without one in an empty directory the host
    /// creates for this one call and removes afterwards.
    cwd: option<string>,
    /// Additional environment variables, layered on a minimal base:
    /// the host's locale settings and `TZ`, a fixed `PATH`, and `HOME`
    /// and `TMPDIR` pointing at empty directories of this one call.
    /// Each key must be declared in the matching rule's
    /// `[permissions.command.env]` and its value must meet the declared
    /// constraint, or the start fails with `start-error.permission-denied`.
    env: list<tuple<string, string>>,
    /// Bytes written to the child's stdin. More than the matching
    /// rule's `max-stdin-bytes` fails the start with
    /// `start-error.permission-denied`, before the child starts.
    stdin: option<list<u8>>,
    /// Wall-clock timeout in milliseconds, 10 000 when unset. Cut to
    /// the matching rule's `timeout-ms-max` and to 30 minutes.
    timeout-ms: option<u32>,
    /// Maximum captured bytes of stdout and of stderr each, 4 MiB when
    /// unset. Cut to the matching rule's `max-output-bytes` and to
    /// 64 MiB.
    max-output-bytes: option<u64>,
    props: list<prop>,
  }

  /// Result of a successful spawn.
  record command-result {
    /// Process exit code. `none` means the process was killed by a
    /// signal (`signal` carries the signal name).
    exit-code: option<s32>,
    /// Signal name (e.g. `"TERM"`) if the process was signaled.
    signal: option<string>,
    /// Captured stdout bytes (up to `max-output-bytes`).
    stdout: list<u8>,
    /// Captured stderr bytes (up to `max-output-bytes`).
    stderr: list<u8>,
    /// A process the command started still held the pipes when the
    /// 500 ms drain grace ended. `stdout` and `stderr` hold what was read
    /// until then.
    output-incomplete: bool,
    props: list<prop>,
  }

  /// What `take` gives when a started command did not finish with a
  /// result. A start that no `[[permissions.command]]` rule accepts is
  /// `start-error.permission-denied`, not one of these.
  variant command-error {
    /// `Command::new(...).spawn()` failed before the child was running
    /// — binary-not-found, permission-denied at the OS layer, etc.
    spawn-failed(string),
    /// The configured timeout fired and the child was killed.
    timeout,
    /// The configured output cap was reached. The child is killed; the
    /// captured `(stdout, stderr)` bytes up to the cap are returned for
    /// debugging.
    output-too-large(tuple<list<u8>, list<u8>>),
    /// A failure no case above names.
    other(string),
  }

  /// Start `binary` with `options`. `err` means the host did not start it:
  /// a binary, argument vector, working directory, environment or stdin
  /// that no rule accepts is `permission-denied`.
  start: func(binary: string, options: command-options) -> result<request-id, start-error>;

  /// The outcome of a command whose `completed` event arrived. `none` when
  /// the host holds none: already taken, or the call that delivered the
  /// event has returned.
  take: func(request: request-id) -> option<result<command-result, command-error>>;
}
```

## 14. Steps

Each step ships on its own and is written to become one todo. "Breaks"
says whether gadgets built before the step stop loading. Until U7 no
gadget from outside the repository needs to keep running (Q31), so a
break costs a rebuild and nothing else: every step that changes a
package's WIT takes that package's next 0.x minor, and the bundled
gadgets, the other gadgets of the `gadgets/` workspace
(`RW/gadgets/Cargo.toml:18-28`) and the test fixtures are rebuilt in
the same step ("lockstep", 10.2). The api part's step numbers are given
for reference.

### 14.0 Earlier and new step numbers

| Earlier | Now |
|---|---|
| U0 Spike | U0 Spike |
| U1 The new interface | U1 The new interface |
| (none) | U2 Guest bounds, before any gadget-drawn UI (Q27) |
| U2 Results with content | U3 Results with an inline view |
| U3 Launcher views with lists | U4 Launcher views with lists |
| U4 Large collections, the grid and the detail pane | U5 Large collections, the grid and the detail pane |
| U5 Async tasks in views | U6 Async tasks in views (requests and the executor move to R3) |
| U6 Panels and forms | a later option without a number (3.4) |
| U7 Views on the settings page | dropped (Q30) |
| U8 Third-party UI readiness | U7 Third-party readiness |
| R1 to R6 | the same numbers; R2 loses the settings views, R3 removes the blocking imports (Q37), R5 lands with U3 |

### 14.1 The order: the gadget API and the gadgets first

**The order** (O3, decided by the maintainer on 2026-11-20 02:23):

U0, U1, U2, R1, R2, R3, U3 with R5, R4, R6, U4, U5, U6, U7.

The gadget API is rebuilt and every gadget in `RW/gadgets/` migrated to
it before the first view exists; the only UI before the views is the
inline view, which U3 needs to give the calculator back its answer
without a prefix. What each R step needs from the UI steps, what the UI
steps gain because it lands first, and what makes it complex:

| Step | Needs from the UI steps | What the UI steps gain | What makes it complex, and which gadgets it touches |
|---|---|---|---|
| R1 gadget state as a value | `Cmd` and `Effect` from U1 | views are built once, on the final shape: `View::Context` is the gadget value from the first view, no view keeps state in `thread_local!`, and the examples of section 12 are what gets built | every WASM gadget moves its `thread_local!` state into one value and its four trait impls into one `Gadget` impl: awake, bangs, calculator, emoji-picker, hello-world, open-url, template, zerotier. Mechanical; the SDK forwards the old traits for the step, so gadgets move one by one. It also brings the base of the `testing` harness, since the migrated gadgets need tests: SDK wrapper modules for all 13 services in place of the raw bindgen re-exports, native fakes for each, and `testing::start`, `search`, `update` and `stats` (9.12); that work is as large as the migration |
| R2 settings without messaging | nothing | U4 to U7 never see `messaging` | the settings page's `stats` and `action` items, today `handle-message` calls: calculator (stats, clear history), bangs (stats, refresh, `RW/gadgets/bangs/manifest.toml:31`, `:39`), template (stats, `RW/gadgets/template/manifest.toml:60`). Small |
| R3 async at gadget scope | nothing; it builds the `requests` interface, the host's request table and the SDK executor that U6 reuses for views | U6 shrinks to session ownership; the blocking imports are gone before any UI call exists, so U4's refusal of them inside UI calls guards nothing in practice; views use `fetch_async` from their first line (Q37) | the largest R step. Host: the gadget's lane (6.11), the request table, stamp inheritance, `refresh-search` with search generations and the dwell on refreshed rows, `report-problem`, the search prefixes from `gadget-events.describe`. Gadgets that block today turn "ask and wait" into "state, a task and `refresh-search`": bangs (`http::fetch` in `enable` and in its settings refresh, `RW/gadgets/bangs/src/lib.rs:497`, `:208`); zerotier (`http::fetch` to the local daemon in `enable`, in `search` behind a 1 s cache and in `execute`, `RW/gadgets/zerotier/src/lib.rs:195`, `:530-545`, `:299-311`); awake (`command::run` of `osascript` in `search` behind a cache and in `execute`, `RW/gadgets/awake/src/lib.rs:412`, `:419-440`, `RW/gadgets/awake/src/backend/amphetamine.rs:202`); open-url (the blocking metadata lookup in `search`, `RW/gadgets/open-url/src/lib.rs:185`). An `execute` that today waits for its work and then dismisses (awake starting a session, zerotier joining a network) answers at once with `dismiss` and lets a task do the work; the launcher closes at Enter and a failure goes to the gadget's console (O4, decided) |
| R5 results in the open tree | the model crate, the `tree` interface and the validator of U3, so it lands with U3 | the inline and the rows travel in one shape from the start; the 0.3 `scored-entry` never grows | the host turns result trees into the launcher's rows; no second source change for gadgets, whose `search` builds `ui::item(..).scored(..)` since U1: the SDK only switches the encoding from the 0.3 `scored-entry` to the tree |
| R4 the published catalog | the `tree` of U3, in which the entries travel | nothing directly | small: the host keeps and matches the published entries; hello-world and template have `entries` |
| R6 remove what R1 to R5 replaced | nothing | the views land in the target world of 13 and the 1.0 promise in U7 carries no legacy interface | a deletion; zerotier's `messaging` handlers for its former views (`RW/gadgets/zerotier/src/lib.rs:653-680`) go or move into a view |

The price of this order: the views come later, and the rewrite's gaps
against the Tauri build stay open longer. Today in the rewrite the
launcher draws a gadget's `CustomUi` and `InlineUi` answers as their
rows only (`CORE/gadget_host.rs:1765-1773`), and it answers a request
to open a view with a "view not available" notice
(`convert_post_action`, `RW/crates/torchsnap-app/src/adapters/launcher.rs:236-237`).
So `=2+2` lists the calculator's history rows but not the result,
`2+2` without a prefix shows nothing, the emoji picker's `:` shows rows
instead of a grid, and the clipboard history does not open at all.
What the user gets back, and when, out of 13 steps:

| | this order | "UI first" |
|---|---|---|
| `2+2` answered without a prefix (U3) | step 7 | step 4 |
| `=2+2` with its result above the history (U4) | step 10 | step 5 |
| the clipboard history and the emoji grid (U5) | step 11 | step 6 |

In return each view is built once, on the final API, and R3, the
riskiest R step, removes the blocking network calls before any view
exists.

**The rejected alternative, "UI first, as before":** U0, U1, U2, U3,
U4, U5, U6, U7, then R1 to R6. The views would come first, built on the
interim shape (11.3) and changed again by R1; the blocking imports
would stay until R3 and be refused inside UI calls meanwhile; U6 would
build the executor and the request table for views and R3 extend them
to gadget scope; and R6 would fall after U7's promise and become a 2.0,
unless U7 waited for it. The step texts below note where they differ
under it.

### 14.2 The steps, in the decided order

**U0. Spike.** Done. Results: `plans/rw-u0spike-findings.md` (the
interface half) and `plans/rw-u0guest-findings.md` (the guest half); the
spike code is not merged.
- Changes: nothing in the product; throwaway tests and builds.
- Contents: the nine items of evolution's spike (10.6), item (3) with
  the `test:lifecycle-only` fixture; the time limit under Winch at
  wasmtime 49.0.5 (the epoch deadline works and is free, fuel was
  measured and rejected, a call error poisons the store; 9.11 point 2);
  the executor of 7.2 compiled for `wasm32-wasip2` and run under Winch;
  the WIT of section 13 through `wit-parser`, the SDK's `generate!` and
  the host's `bindgen!`, in a `deps/` layout; whether a built component
  that calls `requests.start-sleep` imports the type-only `http-types`
  (it does not); the model crate as a path dependency across the two
  workspaces, for the host and for `wasm32-wasip2` (it works); the size
  of a built gadget with and without `.filter_matcher()` (L6, 6.9); a
  perf run with string kinds and the `value` variant, with SDK action
  encoding and hashing, the lane's thread hop, and the model crate's
  matcher over 2 000 and 10 000 items in Winch (6.9, 6.10).
- Depends on: nothing.
- Decided by its results: two packages (10.2), the time limit of U2
  (epochs, 9.11), no `matcher` feature (6.9), the executor's no-events
  case (7.2). Left open: see 16.2 and 17.

**U1. The new interface** (api step 1, interface half; evolution 7.1).
- Changes: `torchsnap:host@0.4.0` and `torchsnap:gadget@0.4.0`; `tree`
  with `prop` and `value` only, and `ui-types` with the cases U1 uses
  (`extension`, `view-request`, and `effect` without `refresh-search`
  and `report-problem`, which come with R3), both ungated; `lifecycle`
  reduced to `enable` and `disable`, the only required export;
  optional-export loading with per-interface `Indices::new`, each
  `load` wrapped with a context naming the interface, so a type mismatch
  names it (10.4); the SDK's `generate!` with `generate_all` and its
  `build.rs` watching the WIT directory (10.2); `website-metadata`
  registered on the linker for every gadget, its grant checked at the
  call (10.2); the SDK
  world with defaults for every area; the fail-closed gate and its test
  over every import of the world, `tree` and `ui-types` included;
  manifest parse order and the `level` field with its refusal (level 1
  is the only level); `post-action`, `custom-ui`, `inline-ui` and
  `view-response` removed; `execute` and `shortcut-pressed` return
  `list<effect>`, in Rust `Cmd<Never>`; `NativeOutcome`, new in core
  (11.8); `GadgetHost::execute` returns the effect list and the app
  converts a list; the shortcut effect table. The model crate
  `gadgets/gadget-ui/` starts here, minimal: `Cmd`, `Effect`, `ui::Key`,
  `Prop` and `Value`, `ViewRequest`, `Scored`, `SearchResponse` with
  `results: Option<..>`, one `Actions`/`Action`/`Slot`, `Icon`, and
  `ui::Item` with private fields and its final builder (11.10), which
  the SDK encodes into the 0.3 `scored-entry` until R5; core takes it as
  a path dependency, which U0 showed to work (11.2). The SDK re-exports it
  and adds `impl_noop_search!` (11.3, interim). An ADR amending
  0026. Every fixture under `RW/crates/torchsnap-core/tests/fixtures/`
  is rebuilt with `just build-test-fixtures` against the new WIT and its
  `.wasm` committed again, except `old-api-gadget`, which stays at 0.3
  on purpose as the refusal test.
- Interim until U3 and U4: the calculator's `=`, the emoji picker's `:`
  and hello-world answer `Results(rows)` behind their prefix; the
  calculator's answer without a prefix stays invisible, as today's
  `InlineUi` is. No WASM gadget has a view to open before U4, which
  brings `View`; the `open-view` the native clipboard returns from its
  catalog entry and its shortcut (today `ShowCustomUI`) is answered with
  today's "view not available" notice (`convert_post_action`,
  `RW/crates/torchsnap-app/src/adapters/launcher.rs:236-237`).
- Breaks: yes; lockstep.
- Depends on: U0, including its result that the model crate works as a
  path dependency across the two workspaces.

**U2. Guest bounds** (Q27; from the earlier U2 and U8).
- Changes: hostcall fuel per store, 48 MiB, for every export (9.11
  point 1); `epoch_interruption` on the engine, one host ticker thread
  at 50 ms, and the epoch deadline set before `instantiate` and before
  every export call, 2 s for `ui` calls, `search` and `disable`, 10 s
  for `enable` and `gadget-events`, its trap on ADR 0012's crash path
  (point 2); a memory limit with `StoreLimits`; the 16 MiB HTTP
  response cap on the blocking `http.fetch` (point 5); the hardened
  `filesystem.read_file` (regular files only, non-blocking open,
  16 MiB cap; the dataless refusal applies inside UI calls from U4);
  the asset path rule of 9.7 that refuses a `..` segment (todo
  `01M7TY9C88NC`); a fixture that loops, one that grows its memory and
  one that returns an aliased-string list, with their tests. Todo
  `01KWFZ4KKAQ7SPWNM2NCKET1GD`.
- Breaks: no; no WIT change.
- Depends on: U1.

**R1. Gadget state as a value, one `update`** (api step 6).
- Changes: SDK only. The `Gadget` trait, `GadgetEvent`, `StartContext`
  (11.3); the SDK implements today's exports (`enable`, `disable`,
  `search`, `execute`, `on-setting-changed`, `shortcut-pressed`,
  `run-task`) by forwarding to it; `Gadget::search` answers with the
  interim `search` shape until U3. Every WASM gadget of the workspace
  moves to it; the old traits stay usable, deprecated, for the step;
  `impl_noop_search!` gives way to the trait's default. A `Cmd` whose
  task its export cannot run yet is dropped with a warn record (api's
  table in its step 6). The base of the SDK `testing` feature: wrapper
  modules for all 13 services, a native fake for each, and
  `testing::start`, `search`, `update` and `stats` with per-thread fake
  state (9.12; the licence of the in-memory SQLite crate is checked
  before it is added).
- Breaks: no.
- Depends on: U1.
- Leaves open: whether native gadgets take the same trait now or later.

**R2. Settings actions and stats without messaging** (api step 7,
evolution step 5).
- Changes: a settings `action` item reaches `Gadget::update` as
  `GadgetEvent::SettingsAction(message)`, a `stats` item asks
  `Gadget::stats(message)`; until R3 the SDK maps today's
  `handle-message` calls onto them, from R3 the host calls
  `gadget-events`. The manifest items stay as they are; their `message`
  value is the id. A `show-message` from a settings action shows under
  its item, which is how a failure reaches the user (today
  `handle-message` returns `Err`). Calculator, bangs and template
  migrate.
- Breaks: no.
- Depends on: R1.
- Leaves open: nothing; settings stay data (Q30).

**R3. Async and subscriptions at gadget scope** (api step 8, evolution
step 4; with the earlier U5's request half).
- Changes: `torchsnap:host`'s next minor with `requests` (`start-http`,
  `start-command`, `start-metadata`, `start-sleep`, `cancel`,
  `take-*`, ids per gadget; `website-metadata` stays registered on the
  linker because `requests` uses its types, 10.2) and without the blocking `http.fetch`,
  `command.run` and the `blocking` metadata mode (Q37);
  `torchsnap:gadget`'s next minor with the `gadget-events` export of 13
  (`describe`, `update` with `wake` and `wake-gadget`, `stats`), which
  the host calls for every case it covers, the `ui-types` it uses
  (`session-id`, `setting-change`, `timer`, `subscription`), and the
  effects `refresh-search` and `report-problem`. Host: the gadget's lane
  with its gadget-scope entry (6.11: coalescing, barriers, the blocking
  pool, `busy_since`, a result action as an awaited job, a stamp per
  queued event), the 3 s disable and quit deadline with the path that
  takes a stuck instance out (6.12), and skipping `search` for a gadget
  whose lane call has run for more than 2 s; the search prefixes from
  `gadget-events.describe`, checked by the prefix rules of 3.1 and listed
  on the gadget's Settings page with any conflict; the request table
  (owner, abort handle, stamp, held outcome); the `current_owner` slot
  in `GadgetState`; the async twin of the HTTP send sharing the origin
  check, with the 16 MiB response cap; the async twin of the command
  run that owns its `SpawnDirs`, spawns with `kill_on_drop(true)` and
  runs `kill_child_with_grace` on cancel (7.1); the caps of 7.1,
  metadata requests and gadget-scope sleeps included, and 16 timers at
  gadget scope (6.7); stamps per call
  (6.6); `refresh-search`
  re-runs one gadget's `search` in the current search generation for
  its stored query, sends its batch through the active search's sink and
  is dropped when the generation moved (`CORE/entry_store.rs:66-72`,
  `CORE/wasm/runtime/instance.rs:424-434`); a refresh carries no stamp
  and runs no effects, runs at most once per gadget per 250 ms and never
  while that gadget's keystroke search runs, and the launcher applies
  the dwell rule to result rows a refresh changed (an Enter within
  400 ms of a change to the selected row's title, subtitle or command is
  dropped, same footer text); `report-problem` shows its text in
  Settings under the switch (Q38); gadget-scope subscriptions (`every`)
  and host event sources as extension subscription kinds. SDK: the
  executor of 7.2 with the gadget as owner and the drive rule with its
  64 rounds, `Gadget::PREFIXES` and `Gadget::subscriptions`,
  `Cmd::task`, `Cmd::run`, `Cmd::cancel` at gadget scope,
  `http::fetch_async`, `command::run_async`,
  `website_metadata::lookup_async`, `time::sleep`, `RequestError`;
  `testing::pending` and `testing::answer_http` at gadget scope. Every
  gadget moves its manifest prefixes into `PREFIXES`. Migrates bangs
  (7.5), zerotier, awake, open-url and template off the blocking
  imports. An action whose work used to block `execute` (awake starting
  a session, zerotier joining a network) returns `dismiss` and runs the
  work with `Cmd::run`: the launcher closes at Enter, and a failure goes
  to the gadget's console only (O4, decided). Keeping the launcher open
  with the busy indicator until such work ends is a later improvement,
  todo
  `01M7V8W3699C9VSPW804J8F70M-keep-the-launcher-open-with-a-busy-indicator-while-an-actions.md`;
  it needs host state for an action whose task still runs and a rule
  for typing meanwhile, which moves the stamp counter and so drops the
  task's later `dismiss`. The refresh dwell for the inline view (3.2)
  comes with U3 in this order; under "UI first", where U3 comes before
  R3, R3 would add it.
- Breaks: both packages' next minor; lockstep.
- Depends on: R1, U0's executor build. The no-events case of the drive
  rule (7.2) is part of the executor it builds: an update with no events
  runs the woken tasks through the same loop.
- Leaves open: which host event sources come first; whether a
  `Cmd::run` task may return effects (an output of
  `Result<Cmd<Never>, String>`).

**U3. Results with an inline view, and R5, results in the open tree**
(api step 1, content half; evolution step 2).
- Changes: the model crate of U1 grows the tree, the other builders, the
  validator with `Caps::HOST`, cleaning, the link host rule of 9.3,
  vocabulary decode, `ui::validate`, `ui::validate_inline`, `ui::dump`
  and `ui::fit`; the display-name check of 9.4 (both todo
  `01M7TY9C88NC`); the vocabulary file with its first entries and the
  conformance test (5.4); `torchsnap:gadget`'s next minor with `node`
  and `tree` in the `tree` interface and `search-response` as a record
  of a results tree and an inline tree (13); core's conversion with the
  wire rules and the icon gate, and the conversion of result trees into
  the launcher's rows; a `CRATE_RULES` row and the source-text paths in
  `tests/architecture.rs`, ADR 0033's crate table; `display` text,
  `Tone::Warning`, `Tone::Success`, `Colors::success`; `TimeLabel` with
  relative times kept current once a minute (Q14); the inline view in
  the launcher (3.2: frame, height from content, first stop, Down and
  Up, slots, footer labels, the highest score wins, a tie to a bundled
  gadget, then by gadget id; the refresh dwell over the inline; a
  refused or undrawable inline named in the footer line; `image`,
  `markdown` and `code` refused inside it until U5); the `inline-view`
  permission and its line in the install review; `ui::inline`,
  `ScoredInline`, `ui::Content`, `ui::content::{value, error}`; the
  harness's `validate`, `dump` and inline questions (9.12). Every
  gadget's `search` moves to the tree shape; gadgets change no source
  for it, since their rows have been `ui::item(..).scored(..)` since U1.
  The calculator's answer without a prefix is back, as an inline (12.1).
  From here until R6 a result row's action reaches the gadget through
  `gadget-events.update` as an `action` event, while `search.execute`
  stays in the WIT unreachable.
- Breaks: `torchsnap:gadget`'s next minor; lockstep.
- Depends on: U2, R1 (only U2 under "UI first").
- Applies: Q4, Q14, Q20, L2.

**R4. The catalog as published data** (api step 9).
- Changes: the imported `catalog.publish(entries)`; the host keeps and
  matches the published list; `search.entries` removed. Hello-world and
  template migrate. Related: todo
  `01KRXS5QBZPR4VFQ2DFYWQC56R-make-catalog-entries-calls-concurrent-or-isolated.md`.
- Breaks: `torchsnap:gadget`'s next minor; lockstep.
- Depends on: U3, R1.
- Leaves open: a catalog that depends on the query (none is known).

**R6. Remove what R1 to R5 replaced** (api step 10, evolution step 7).
- Changes: drop `types`, `setting-events`, `shortcuts`, `messaging`,
  `tasks` and `search.execute`; the world is section 13's without `ui`
  and `ui-host`. The manifest parse drops `[gadget] prefixes`, which
  `Gadget::PREFIXES` replaced in R3.
- Breaks: `torchsnap:gadget`'s next minor; lockstep.
- Depends on: R2, R3, R4, U3.

**U4. Launcher views with lists** (api step 2, first half).
- Changes: `torchsnap:gadget`'s next minor with the `ui` export
  (`describe`, `open`, `update`, `close`), `ui-host.notify`, `image-bytes`
  in `tree`, and the rest of `ui-types` (`open-request`, `view-info`,
  `collection-state`, `host-state`, `event` without `completed`,
  `view-update` with `wake` and `wake-gadget`); routing from
  `ui.describe` with the prefix rules of 3.1 and the view prefixes on
  each gadget's Settings page; the session entries of the gadget's lane
  (6.11), `UiSessions`, per-gadget session ids, `ErasedUi`, `ViewHost`,
  `Gadget::ui()`; the `View` trait, `ViewInfo`, `Event`, `Sub`,
  `notify`, `to_gadget`, the `views:` part of `define_gadget!` (11.7);
  events with the barrier rule and the flush before an action; effects
  with the stamp rule and the matrix of 6.5, `close` through
  `escape_outcome`; subscriptions (`every`, `selection`, `setting`);
  the rows collection with accessories, the section table, the empty
  state as a stop with `EmptyState`, loading; the matcher in the host
  for lists sent whole (`.filter_matcher()`, 6.9); until U5 every list
  is sent whole and one beyond the items cap of 9.2 is cut; the
  `inline` node in views (4.4); display nodes above the list with the
  room scrolling as one (4.5, Q13); `status` and the announcer (Q23);
  the launcher's page arithmetic in points; the renderer in
  `shared/gadget_view/`; versioned action tables, the painted report,
  the dwell rule with its three conditions and `answers_input` (9.6),
  `UserActivation` and its source scans; the destructive confirmation
  (Q25); the footer message line with the gadget's name (Q42); the
  shortcut allowlist (Q18); the Escape function, the view stack with
  the return point (todo `01KMPDCMJ1W94GTCNK8VWN8T4S`, 3.3, Q39): the
  rebuild without a stamp, the remembered key, any open of a prefix view
  as typed; the busy indicator (Q7); the error state of a view the host
  cannot draw (Q32); crash, disable and quit paths for sessions, on the
  lane's deadline path of R3 (6.12); blocking network and command
  imports and dataless files refused inside UI calls; the accessibility
  mapping, `live` on `Accessible`; `testing::open`. Migrates the
  calculator behind `=` (12.1) and hello-world.
- Breaks: `torchsnap:gadget`'s next minor; lockstep.
- Depends on: R6 (U3 under "UI first").
- Applies: Q5, Q6, Q7, Q8, Q13, Q16, Q18, Q19, Q23, Q25, Q26, Q32,
  Q39, Q42.

**U5. Large collections, the grid and the detail pane** (api step 2,
second half).
- Changes: windowing (`host-state.collection`, the slicer in the model
  crate for the SDK and `ViewHost`, placeholders and their designed
  look, the inline budget under the node budget, the items cap, no
  repeated short asks, 6.9), with the placeholder rows' look chosen from
  renders of two or three candidates (O1); the matcher in the SDK for
  windowed lists, with the function-pointer shape of L6 and no `matcher` feature;
  the row size class per list, `single` 56, `double` 76 and `triple` 96
  points (D5, 4.3); the grid (`ItemGrid`, caption line, Left and Right,
  icons scaled by the size class); `split` with `SplitPane`, `detail`
  with its `for` key and placeholder; `code` with `CodeView`; images by
  reference with the path rules, the live-bytes rule and the SDK's
  per-update budget (9.7), the box decode with its `Limits`, one running
  decode per gadget, the cache share and a per-source share of the
  image pool (todo `01M7TY9YCSEV`); `image`, `markdown` and `code`
  allowed in an inline (3.2); markdown parsed once in core, its links
  through the gate and their target in the footer (Q24); Tab traversal,
  `FocusTrap`, the `surface_focus` key routing (Q17); Ctrl+D and Ctrl+U
  for the detail (Q10). Migrates the emoji picker behind `:`, the
  clipboard history (with its image preview) and Cmd+Shift+V; removes
  the clipboard's view messages and its `MessageSink` use.
- Breaks: no; no WIT type changes.
- Depends on: U4; an in-app check that the clipboard detail and the
  emoji grid stay inside a frame.
- Applies: D1, D2, D5, Q9, Q10, Q11, Q17, Q24.

**U6. Async tasks in views** (api step 3).
- Changes: `torchsnap:gadget`'s next minor with the `completed` event
  in `ui-types.event`; sessions as request owners in the host's table
  and in the executor (per-owner queues, `woken`, `view-update.wake`
  and `wake-gadget` filled); session-owned starts allowed; closing a
  session cancels its requests; the native task driver of `ViewHost`
  (11.8); the harness's `session.pending()` and `session.answer_http()`.
- Breaks: `torchsnap:gadget`'s next minor; lockstep.
- Depends on: U4, R3 (only U4 under "UI first", where U6 builds the
  request table and the executor itself and R3 later extends them to
  gadget scope).
- Applies: Q15.

**U7. Third-party readiness.**
- Changes: both packages 1.0.0, the first promise that later releases
  only add (10.2), and 10.4's check "same major, gadget minor at most
  host minor"; the WIT compatibility check (10.5); each closed error
  variant of the services gets an `other(string)` case or is confirmed
  final; the `hostile-ui-gadget` fixture and its tests; the author
  documentation (no credentials in gadget UI; the inline score range of
  3.2 and that a tie goes to a bundled gadget; the vocabulary levels as
  a public compatibility table, Q34).
- Breaks: the last time before the promise; lockstep.
- Depends on: every step above.
- Applies: Q31, Q33, Q34.

### 14.3 The rest of the gadget API: target picture

1. **One message model.** Results and the inline carry the gadget's
   `Msg`; a view may share it or have its own for messages that mean
   nothing outside it. A task whose result only lands in a capability
   needs no message (`Cmd::run`, 7.5).
2. **One effect type everywhere** (U1).
3. **Gadget-wide state is a value** the SDK holds, with one `Gadget`
   trait replacing `Lifecycle`, `Search`, `Tasks` and `Messaging`
   (11.3).
4. **Catalog as published data**: a gadget publishes its catalog when it
   changes; today the host calls `entries()` into every gadget per
   keystroke (`CORE/gadget_host.rs:1478`), uncached
   (`CORE/wasm/bridge.rs:937-959`).
5. **Settings pages stay data** (Q30): layout is manifest data, a
   `stats` item asks `Gadget::stats`, an `action` item sends
   `GadgetEvent::SettingsAction`; new needs get a new item type.
6. **Async and host events at both scopes.**
7. **Every gadget on the same Rust traits.**
8. **Everything that waits is async, nothing else is.**

## 15. What stays open for moving native gadgets later

Not designed now. The UI architecture keeps the move possible:

- Native and WASM views implement one `View` trait with the same `Cmd`,
  `Sub`, `Event`, tasks and tree from one crate; a native view's code
  moves with its gadget except for the wiring and its `Context`. Only
  the task driver differs below the author API (11.8): native tasks are
  `Send` futures on core's runtime, WASM tasks run on the SDK's
  executor, with the same keys, owners and order.
- Nothing in the UI exists for native gadgets only: `ViewHost::notify_all`
  from a thread is `notify` in WASM; a native image is bytes by key, as a
  WASM image; blocking in `update` on the gadget's own storage becomes a
  task or a fast local capability.
- `subscription` and `event` end in `extension`, so a host event source a
  moved gadget needs (a clipboard change, an app-list change) is an
  additive kind.
- `torchsnap:host` is where privileged services would grow (clipboard
  read and watch, pasteboard images, file access), each gated and
  fail-closed; the WIT today says clipboard read is deliberately not
  exposed (`WIT:55-66`). Consent for them is a manifest permission
  shown in the install review, for every gadget, added when the move
  happens (Q35).
- Host-only effects (Quit, Show Settings, Show Devtools) stay core's
  `NativeOutcome`; no gadget gains them.
- Step R4's published catalog is what a WASM app launcher with hundreds
  of entries would need instead of crossing the boundary per keystroke.

## 16. Decided and open

### 16.1 Decided

The maintainer's answers of 2026-11-20 (`decisions.md`, 00:46 to 02:23)
and the lead's technical decisions, one line each, grouped as the
questions were asked. Q1 to Q3 were replaced by the inline view before
they were asked.

**Discussion points**

- D1 windowing: option A, the host says which rows it shows and the SDK
  builds only those (6.9); the placeholder rows of a fast drag get a
  designed look (O1).
- D2 grid: as proposed, one cell box per grid from size class and
  aspect, the host fits the columns, a caption line (4.3).
- D3 async: application-level async; `Cmd::run` where the result lands
  in a capability, `Cmd::task` plus `update` where it changes state; no
  `async fn start`, no async exports; HTTP, commands and sleep
  awaitable, local capabilities synchronous (7). Bangs loads its bundled
  list in `start` and refreshes from the network with `Cmd::run` (7.5).
- D4 two update levels: the gadget value with `Gadget::update`, and a
  model with `update` per open view (11.3, 11.4).
- D5 rows with more than one line (02:23): option (b), one taller row
  height per list, 76 points for a title and two lines, 96 for three;
  different heights within a list only if a gadget needs them later;
  never measured per row (4.3, 6.9, U5).

**Search results and the inline view**

- Inline view instead of a card row: one block above the list, display
  nodes, actions through the slots, first stop, gated by a permission
  (3.2).
- No placeholder and no title in the manifest; a view's name and prefix
  come from code, read once after enable (3.1).
- No `SURFACES` constant (01:47, 01:48): while the launcher is the only
  surface a view says nothing about where it appears; panels decide that
  when they come (3.4, 10.5).
- Search prefixes come from code too (02:23): `Gadget::PREFIXES`,
  reported through `gadget-events.describe` from R3; `[gadget] prefixes`
  leaves the manifest in R6 (3.1, 11.3).
- Each gadget's Settings page lists the prefixes it holds, drawn by the
  host, with a conflict shown there (02:23): search prefixes from R3,
  view prefixes from U4 (3.1).
- SQL stays synchronous; an awaitable twin when a gadget needs one
  (7.6).
- Q4 inline value height: 84 points.

**Launcher views**

- Q5 an action that opens a prefix view writes `=2+2` into the field, as
  if typed (3.3).
- Q6 a gadget may write the query field with `set-query`, under the
  stamp rule.
- Q7 the busy indicator after 150 ms.
- Q8 the view is gone when the launcher is opened again.
- Q9 the room stays 448 points.
- Q10 Ctrl+D and Ctrl+U scroll the detail.
- Q11 both ways of filtering stay (the gadget's own, `.filter_matcher()`);
  the bounds on what crosses are enforced in code (6.9).
- Q12 tabs and filter controls later.
- Q13 no cap on what stands above a list; the host keeps the selected
  row visible (4.5).
- Q14 relative times kept current once a minute.
- Q15 a stamp lasts 10 s across awaits.

**Keyboard, focus and Escape**

- Q16 Escape with focus in gadget content moves focus to the field first.
- Q17 Tab walks the launcher's stops and comes back to the field.
- Q18 shortcuts on gadget actions from an allowlist.
- Q19 no confirmation on Escape for anything a gadget holds.
- Q39 a view stack of about 4 levels; Escape goes back to the previous
  view, which is rebuilt; a full stack replaces the top; dismissing
  clears it (3.3). The rebuild carries no stamp and runs no UI effect
  (review 2).

**Trust and look**

- Q20 tones only, no own colours.
- Q21, Q41 no gadget chip and no marker; revisiting it is a todo
  outside these steps (9.4).
- Q22 launcher only for now; no forms, no masked fields (3.4, 9.4).
- Q23 one announced `status` per view (4.2).
- Q24 a focused link's target in the footer.
- Q25 a host confirmation for actions the gadget flags destructive; the
  clipboard's single remove stays without (9.6).
- Q26 400 ms dwell.
- Q27 guest bounds yes, in step U2, before any gadget-drawn UI (9.11).
- O5 time limit, resolved: the maintainer's rule of 02:23 (if neither
  an epoch deadline nor wasm fuel bounds guest time under Winch, the
  views are built anyway and a time limit is a precondition of U7) is
  moot, since the U0 spike showed the epoch deadline working under
  Winch at no measurable cost; U2 turns it on, fuel was measured and
  rejected (9.11).
- Q42 the gadget's message line in the footer, with its name.

**Surfaces**

- Q28 no panels for now; panels and forms are a later option (3.4).
- Q29, Q40 moot without panels.
- Q30 no gadget views in Settings; settings stay data, extended by a new
  item type when needed.

**Evolution**

- Q31 no gadgets from outside the repository need to keep running;
  until U7 every 0.x minor is rebuilt in lockstep with the bundled
  gadgets (14).
- Q32 a view the host cannot draw is refused: at load with the reason in
  Settings, at run time as the session's error state (5.4); an inline
  the host refuses or cannot draw is not shown, and the footer line
  names the gadget (3.2).
- Q33 within a major only additions, and older gadgets run without a
  translation layer; translation after a break is decided when one is
  due; adding a case to a list breaks, so what grows is open (10.5).
- Q34 the vocabulary levels as a public compatibility table in the
  gadget docs (U7).
- Q35 consent for privileged services is a manifest permission in the
  install review, for everyone, when native gadgets move (15).

**The rest of the API**

- Q36 R1 first among the R steps.
- Q37 the blocking `http.fetch` and `command.run` go as soon as their
  alternative exists: in R3 (7.6).
- Q38 a failure after start shows in Settings under the gadget's switch
  (`report-problem`).
- O3 the order (02:23): API first, U0, U1, U2, R1, R2, R3, U3 with R5,
  R4, R6, U4, U5, U6, U7, with its price stated (14.1); "UI first" is
  the rejected alternative.
- O4 an action's slow work (02:23): the launcher closes at Enter, and a
  failure goes to the gadget's console only (R3). Keeping the launcher
  open with the busy indicator is a later improvement with its own todo
  (`01M7V8W3699C9VSPW804J8F70M`).

**Technical decisions of the revision pass** (`revision-brief.md`, B)
**and of review 2** (`review2-ledger.md`)

- L1 no card item in views: a prominent value above a list is an
  `inline` node or display nodes, not a collection item (4.4).
- L2 the inline with the highest score wins; a tie goes to a bundled
  gadget, then by gadget id; only with the permission (3.2).
- L3 both packages at 0.x until U7 (10.2).
- L4 the steps renumbered, with the table of 14.0.
- L6 the matcher only through `.filter_matcher()`, stored as a function
  pointer; no cargo feature, since a gadget that never calls it is
  byte-identical to one without the matcher (6.9).
- O1 the look of placeholder rows is chosen in U5 from renders of two
  or three candidates (6.9).
- O2 the macro for a gadget without search results between U1 and R1
  keeps the name `impl_noop_search!` (11.3).
- The prefix rules: shape, uniqueness within a gadget, no non-bundled
  prefix under a bundled one, the winner of a shared prefix (3.1).
- At most 16 timers at gadget scope, as for sleeps; a timer over the
  cap is dropped with a warn record (6.7, R3).
- `disable` (`Gadget::stop`) takes the 2 s time limit; on expiry the
  crash path ends the instance (9.11).
- The time bound is the epoch deadline, set before `instantiate` and
  every export call with a 50 ms tick, after the U0 spike; fuel was
  measured and rejected (9.11).

### 16.2 Open

Nothing waits for the maintainer. These technical points are left to
the steps that meet them:

- U1: the real SDK glue must keep the function-pointer shape of
  `.filter_matcher()` (6.9); the probe had no SDK glue around the
  model crate.
- A call into an async export and sockets and streams under WASI p3 were
  not run (10.2); a 1.x minor was tested for one step only (10.5).
- R1: whether native gadgets take the same `Gadget` trait now or later.
- R3: which host event sources come first; whether a `Cmd::run` task
  may return effects.
- R4: a catalog that depends on the query (none is known).
- Before U7: whether each closed error variant of the services gets an
  `other(string)` case or is final (10.5).

## 17. Not verified

### 17.1 Parts written after their review closed

- runtime 5.4 (the windowing options), 6.5 (tasks and requests), 6.9
  (windowed collections on the wire), 6.10 (capabilities and the
  executor), the `host-state`, `requests` and `async-work` WIT, the
  lane's `state_changed` flag, and the 6.4 stamp change (inheritance
  through awaits bounded by the 10 s expiry, in place of the one hop the
  review agreed). All of them are in this document: 6.6, 6.9, 7, 13.
- components 9.3 (windowing driven by the SDK), 14.2 (the clipboard back
  to native) and 16.5.
- Everything the merge added (`merge-notes.md`): the `take-*` imports,
  the typed events with `extension` beside the open tree, `Selected`
  without a collection key, images by key for native gadgets, the
  deferral of `memo`, the step split.
- What the phase 3 review settled (`architecture-ledger.md`) is reviewed
  by three reviewers but neither compiled nor built (the executor of 7.2
  as rewritten, with outcomes taken in `deliver`, per-owner queues,
  `wake` and per-event driving, was compiled and run in U0 afterwards):
  `Cmd::run`, the native task driver (11.8), the
  stamp classes (6.5, 6.6), the dwell's third condition (9.6), the
  deadline path (6.12), the window caps (6.9), the image rules (9.7)
  and the builders (11.10). The image rules were never tried against a
  real clipboard history.
- What the revision pass added was reviewed in review 2 by four
  reviewers (`review2-ledger.md`), but neither compiled nor built: the
  inline view and the `inline` node in views (3.2, 4.4), the view stack
  that rebuilds the previous view (3.3), `ui.describe` (3.1), the final
  author API (11.3), `gadget-events`, `catalog.publish`,
  `requests.start-metadata` and `search-response` as a record (13), the
  order and its assessments (14.1), the destructive confirmation (9.6),
  the `status` node (4.2) and the example of 12.1.
- What the final pass after review 2 wrote has had no review of its
  own: the effect matrix by entry point (6.5), `close` through
  `escape_outcome` (3.3, 9.9), the per-call stamp (6.6), the lane with
  its gadget-scope entry (6.11), the drive rule with 64 rounds and the
  self-wake (7.2), `gadget-events.describe` and `wake-gadget` (13), the
  prefix rules (3.1), the time limit classes and the epoch deadline as
  the U0 spike found it (9.11, 6.12) and the moved step contents of
  14.2.

### 17.2 Spikes and checks named by the parts

- Evolution's nine spike items (10.6) ran in U0 (10.2, 10.4, 10.5).
  Left open from them: wrapping a context around `load` was not run (it
  is wasmtime's standard `Result` context); the record change was run
  only through the whole-world `instantiate`; one minor step (1.0 on
  1.1) stands for "every 1.x"; the host-world-exports-an-interface-the-
  guest-lacks case was not run; that one implementation serves an old
  and a new instance name rests on structurally equal types, no test
  varied them; async p3 imports were tested with `monotonic-clock.wait-
  for` only, sockets and streams not.
- Trust: that VoiceOver reads the field's active option, its
  description and a polite live region written through `write_node`;
  that GPUI passes a synthetic `live` flag to accesskit_macos; the cap
  values and the 48 MiB hostcall budget against real gadgets; that a
  tree near the 2 MiB text cap does not stall GPUI text layout on the
  main thread; the licences of `unicode-segmentation`, a confusables crate
  and comrak as a `testing` dependency; that no display-name check exists
  outside the files searched.
- Verified by the U0 spike (`plans/rw-u0guest-findings.md` 1, run logs
  named there): an epoch deadline and wasm fuel each trap a guest
  `loop {}` under Winch at 49.0.5; the epoch check costs nothing
  measurable, fuel x1.8 to x2.5 and is not charged for bulk memory
  instructions; any error of a component call poisons the store
  (`CannotEnterComponent`); the deadline is absolute and must be set
  before `instantiate` too. Not run: a guest held in a host import.
- Runtime: the executor compiled and ran in U0 (7.2); `LocalPool` on
  `wasm32-wasip2` read from source only; a call into an async export not
  run (Winch compiles the async ABI with the cargo feature and the
  config flag, 7.2); a guest inside a blocking host import under a
  deadline; bulk memory beyond 256 MiB; `IndexMap` in core; `additional_derives` of
  `wit_bindgen::generate!`; the emoji count of about 2 000 (a reviewer's
  1 958, not recounted).
- Components: the proposed sizes (cell widths, the inline's 56 to 140
  points, header row height, 28/36 display text, the 300-item inline
  budget, the D5 row heights of 76 and 96 points); `container_query`
  with an explicit size; bindgen with the nested records; whether
  `uniform_list` or `list` fits the grid's whole-row paging; scrolling
  content above a collection together with a windowed list (4.5).
  Small displays are todo
  `01M5PMZ9N2ZCND21RTHVTARPQF-fit-the-launcher-card-and-result-list-to-small-displays.md`.
- Api: whether `define_gadget!` can check at compile time that a view's
  `Context` is the gadget type; the cost of one JSON string per action
  per item per render; that an entry store holding inline views does not
  make `EntryStore::get`'s clone costly; the app side of R3's search
  re-run.
- That the real SDK glue keeps `nucleo-matcher` out of a gadget that
  never calls `.filter_matcher()`; the U0 probe showed it for a
  stand-in model crate without glue (6.9).
- Real `sql-storage` resources through `bindgen!` with `with:` or
  `trappable` in a `deps/` layout, and a host implementation of the full
  `gadget` world: the U0 spike compiled it, nothing linked it (13). The
  U1 subset of the WIT is not built either. From the phase 3 review: the SDK's native fakes for all 13
  services and the licence of the in-memory SQLite crate they need;
  whether `impl<M> From<M> for Action<M>` coexists with the SDK's other
  `From` impls; the clipboard's 2048-pixel preview under the 8 MiB cap
  for real screenshots; that `uniform_list` or `list` can show
  placeholders for items not held.
- The revision pass's reading of the gadgets for 14.1 covers only the
  call sites it names; the migration effort per gadget is an estimate.
  That bangs's `import_bangs` replaces the bundled rows when the network
  list arrives (7.5) is unverified.
- Today's raster decode has no `Limits` (`UI/image.rs:88-110`), so
  clipboard images and favicons can decode to hundreds of MiB from a few
  KB: todo
  `01M7V2GJ99G0HSEB76XVR03J8F-bound-the-size-of-untrusted-raster-image-decodes.md`.

### 17.3 Not measured

- The port from the lane back to the GPUI foreground (the thread hop is
  measured, 6.10).
- GPUI layout, text shaping and drawing of a tree.
- Store contention between the lane and a `search` of the same gadget.
- Real gadget work (a SQLite query, a fuzzy search over 2 000 emoji in
  Winch code).
- Whole updates at 10 000 items, which are extrapolated from 5 500
  nodes (6.10).
- The model crate's matcher filtering a windowed list in the guest per
  keystroke, beyond the spike's matcher workload (6.9,
  `plans/rw-u0guest-findings.md` 3.3).
- Memory growth over long sessions; the cold path after a component is
  released and reacquired (`CORE/wasm/runtime/cached_component.rs`).
- The cost of rebuilding a view when the stack goes back (3.3).

### 17.4 Values that are first values

150 ms busy threshold; 50 ms floor for sleeps, timers and self-notify;
about 50 ms rest before `Selected`; 10 s awaited HTTP timeout and stamp
expiry; 4 running and 32 waiting HTTP, command or metadata requests per
gadget; 16 sleeps and 16 timers per session and as many at gadget
scope; 64 queued messages; 8 sessions per gadget; 8 kept tree versions;
8 honoured wakes per result; 64 executor rounds per guest call; the time
limits per call, 2 s for `ui` calls, `search` and `disable` and 10 s for
`enable` and `gadget-events`; a 50 ms epoch tick; 3 s for the lane to go
idle on disable and quit; 2 s before `search` skips
a busy gadget; 50 rows in the first window; one page of margin; 400 ms
dwell; the caps of 9.2; 250 ms between refreshes (R3); 16 MiB
`filesystem` read cap; 16 MiB HTTP response cap; 2048-pixel clipboard
preview; the message line's 2 s and 4 s; the inline score range 0 to
1 000; the inline's 56 to 140 points; the row heights 56, 76 and 96
points; prefixes of 1 to 8 characters and at most 16 bytes; 4 view
levels.

Values that move together: the inline budget (300 items, 1 000 nodes),
the items cap per collection node (512, above a `small` grid's window of
about 210 cells) and the node refusal cap (2 000); the SDK's new image
bytes per update (32 MiB), the tree's text cap (2 MiB) and the hostcall
fuel (48 MiB, above their sum plus a margin); the decode limits (4096 x
4096 pixels, 64 MiB) and the per-image byte cap (8 MiB); the 2 s limit
on a `ui` call and the 3 s disable and quit deadline above it.
