# Wire step: what the string-kind table brings, and whether something is better

Worktree `torchsnap-rw-archreview3` at 83c2d2b40. Todo 01M87AY71AY3WJG708SCF1XA0S. Line numbers are repo-relative; sizes come from the fact pack. Every size saving is an estimate.

## 1. Summary

- The string table exists because wasmtime compares variants, records and enums exactly. ADR 115 needs a tree that can gain kinds without breaking built gadgets, and a typed variant cannot. That reason is real and the facts below back it.
- The table is not what costs the lines. The cost is that each kind is described by hand in 8 places (node, builder, vocabulary table, two encoder sites, two validator sites, the JSON file), kept equal by two test files of about 1 050 lines. A typed WIT or a blob moves that cost; it does not remove it.
- Option (a) breaks the additive promise, or becomes a hybrid that carries every property twice. Reject it.
- Option (b) is sound but only worth it as a second step. Most of its gain comes from declaring the vocabulary once as serde structs, and that works on the current table too.
- Recommendation: keep the WIT as it is (option c), and replace the four hand-kept descriptions of a kind with one typed declaration per kind (serde structs over the existing prop list), from which the host's decoder, the encoder and `vocabulary.json` follow. Decide the blob afterwards, while the packages are still 0.x.

## 2. Inventory table

Verdicts apply to the recommended design (c, simplified). Effort: S under a day, M days, L a week or more. Sizes are production lines from the fact pack unless marked as tests or data.

### 2a. The options

| Option | Verdict | Effort | Evidence | Note |
|---|---|---|---|---|
| (a) Typed WIT variants, pure | replace (no) | L | wasmtime `typecheck_variant` "expected variant of {} cases, found {} cases"; WIT.md: adding a variant case "would be a breaking change" | Every new kind stops every older gadget from loading. Breaks ADR 115 "Additive changes within a major". |
| (a') Typed variants for the 22 v1 kinds plus an `extension` node, like effects and events | replace (no) | L | wit:87-125 and 182-200 do this for effects, events and subscriptions | Works for kinds. A property added to a released kind can only go in a `props` tail, so two ways to carry a property exist after the first release. A required field can never become optional (the JSON rules allow that loosening, V2). Still a flat table: WIT has no recursive types. |
| (b) Blob with serde types shared by SDK and host | simplify later | L | precedent: action commands and `setting-change.value` are JSON strings in the WIT (sdk `data.rs:12-20`, wit:70) | Sound. Removes the forest rules and the index table. See section 3 and the risks below. |
| (c) Current: `node {kind, key, props, children}` | keep, simplify the vocabulary side | M | wit:30-45, ADR 115 "What grows is open" | The WIT is already the "typed node record with open props". Only `kind`, prop names and value kinds are strings. |
| (d) Host-side builder resource (kinds as constructor functions, properties as setter methods) | not now | L | Explainer: `own`/`borrow` handles, `[method]` names; ADR 115 allows new functions in imported interfaces | The one option not in the ADRs. Needs no variant at all, so growth is purely additive. See section 5. |
| (e) Keep the WIT table, declare each kind once as a serde struct, derive decoder, encoder and JSON | recommended | M | the 8-place spread above; `vocabulary.rs:5-7` says the JSON "lists the same table" and a test keeps them equal | Wire unchanged, no gadget rebuild, no new ADR for the wire. |

### 2b. The code areas, per design

"Goes" is an estimate of lines removed or replaced. "Stays" is what an untrusted tree needs in every design.

| Code area | Lines | a (typed) | b (blob) | c now | Verdict (e) | Note |
|---|---|---|---|---|---|---|
| Pass 1, counts and sizes, `validate.rs:43-274` | ~230 | stays, minus about 60 (kind bytes, props per node, `Data`, `Nodes` in tree props) | stays as a post-decode check, size cap moves to the blob | as is | keep | Untrusted check: node count, text bytes, list lengths. |
| Pass 2, wire rules, `validate.rs:275-328` | 55 | stays (flat table, no recursion in WIT) | goes (nesting cannot share, point backward or orphan) | as is | keep | Untrusted check for any flat table. Only the shape of the carrier decides. |
| Pass 3, key, path, siblings, clean text, placement modes, `validate.rs:586-704` minus fallback | ~150 | stays | stays | as is | keep | Untrusted check and host semantics. |
| `Props` reader, `collect`, `decode` wrapper, `validate.rs:334-395, 532-585, 746-773` | ~170 | goes | goes | as is | replace | This exists only because WIT no longer types the tree: name lookup, type check, closed value sets, duplicates. Serde structs do it. |
| Unknown kind, `requires-ui`, `fallback`, `required`, class, `validate.rs:384-420, 586-704` | ~110 | goes, apart from extension nodes | stays | as is | keep | Version skew, not typing. Unused so far: level is 1 and `EXTENSIONS` is empty (`vocabulary.rs:545`). |
| `decode_kind` per-kind decoding and cleaning, `validate.rs:775-1195` | ~420 | stays, field reads become plain | stays | as is | simplify | Cleaning and repair of user data stays. The `props.named("axis", ...)` lines become field access. |
| Views placement pass, `validate.rs:1896-2703` | ~800 | stays | stays | as is | keep | Host rules (contexts, counts, windows, empty states). Not wire typing. |
| Key paths, `validate.rs:2704-2834` | ~130 | stays | stays | as is | keep | Host semantics. |
| `vocabulary.rs` | 502 | goes (WIT types plus placement) | goes | as is | replace | Becomes the kind structs, about 300 to 350 lines (estimate), kept in one place. |
| `vocabulary.json` (data) and `vocabulary-levels.md` | 1 952 | stays as compat input | schema from the types | as is | simplify | Generated from the declaration instead of kept equal by a test. |
| `vocabulary_tests.rs` (tests) | 533 | mostly goes | goes | as is | simplify | Exists to keep the table and the JSON equal. |
| `placement_table_tests.rs` (tests) | 520 | stays | stays | as is | keep | Compares validator behaviour with the placement table. Still needed while placement rules are literals in validator arms. |
| `encode.rs` | 680 | typed conversion, saves about 100 | serde derive, saves about 350 | as is | simplify | Per-kind `*_props` functions (`encode.rs:124, 218-247, 397-418`) follow from the struct. The walk, message encoding and warnings stay. |
| `wire.rs` | 138 | goes | goes | as is | keep | `wire_names!` tables stay in every design for enum values. |
| `gadget-sdk/src/tree.rs` | 111 | typed conversion, larger | goes | as is | keep | Mirror of the WIT. |
| `crates/torchsnap-core/tests/api_compatibility/vocabulary.rs` (tests) | 593 | WIT compare covers it, `wit.rs` exists | stays on a schema | as is | keep | Needs a machine-readable contract in any design. |
| `wasm/bindings.rs`, `ui_tree.rs` lift and conversion | 1 434 and 840 | grows | shrinks | as is | keep | Not measured in detail. |

Total of the "goes or simplifies" rows for (e): about 170 (reader) + about 150 (vocabulary.rs after replacement) + about 150 (encoder) + about 400 (vocabulary tests, partly) = 700 to 900 lines, with the JSON generated. The earlier 4 500 estimate counted the JSON, the compare test, the placement test and the per-kind decode, which are needed in every design.

## 3. Proposal

1. Spike (S): one kind (`ts.badge`, `vocabulary.rs:239`) as a serde struct over the prop list. Convert `Vec<Prop>` to a map (about 30 lines), derive `Deserialize` and `Serialize`. Check that a bad value on one property still repairs that property (a closed set with an `Unknown` fallback variant) and does not refuse the tree, since serde fails whole by default. This decides whether (e) works.
2. Move the 22 kinds to such structs (M). The decoder reads fields, the encoder builds props from the same struct, a build step or test writes `vocabulary.json`. Placement stays in the validator arms.
3. Delete `Props`, `collect`, `PropDef` tables and the equality tests (S).
4. Only then judge (b). Keep the carrier a decision of its own: `WireTree` is already internal to the model crate (`wire.rs:5-9`), so the carrier can change behind `to_wit` and `From<Tree>` (`gadget-sdk/src/tree.rs`, `bindings.rs:275`).
5. If (b) is chosen, do it in a 0.x minor, with a new ADR amending 115 and 126. After 1.0 the old interface would stay for good and the blob would be a second export interface.

## 4. Open questions for Jakob

- Keep the version-skew machinery (`requires-ui`, `fallback`, `required`, class) as is? It only matters once a kind is added after release, and it is about 110 lines plus 19 test mentions of fallback. My recommendation: keep it. It is the thing that makes the open vocabulary worth having, and removing it loses the promise of ADR 114 "needs a newer vocabulary" refusal. Reason: it is cheap compared to the cost of a break after 1.0.
- Should the blob (b) be decided before 1.0? My recommendation: decide it after step 2 of the proposal, still before 1.0. Reason: after 1.0 a blob is an additive second interface, not a replacement.
- Is a spike with `serde` over the prop list acceptable as a model-crate dependency? `serde_json` is already in gadget-ui (`gadgets/gadget-ui/Cargo.toml:19`). A schema generator such as `schemars` would be new and needs the licence check of the rules.

## 5. What the component model offers in between

- The WIT's tree is already the "typed node record with open `props`" in the sense of the question (wit:30-45).
- Typed variant plus `extension` case: used for effects and events, listed as (a').
- Resources (d). A `node` handle with constructor-like functions and `[method]` setters needs no variant, so a new kind is a new function and a new property a new method. ADR 115 and 126 already count new functions in imported interfaces as additive. It also dissolves the recursion limit of WIT (WIT.md: types "cannot be recursive"), because a handle can refer to a handle. Costs: one hostcall per node and property instead of one bulk lift (not measured; nothing in the repo benchmarks the lift or the validator), the guest SDK needs a second implementation of the builder for tests and for native gadgets, handle lifetimes and limits, and the validator still has to run over the finished tree. It moves the work around more than it removes it. Not recommended now; only worth a prototype if the table is dropped.
- wasmtime's dynamic `Val` API (`Linker::func_new` hands the closure a `ComponentFunc` type and `&[Val]`) could let a host read a variant by case name. The linker doc says "Items defined in this linker must match the component's imports precisely" (`instantiate_pre`), so I could not confirm that a host can accept an older shape through it. I did not verify more; treat as unproven.
- wit-bindgen's `with` option remaps a WIT type to a user type "with the same internal structure" (guest-rust docs). It does not relax the type check.

Citations:
- wasmtime `component/func/typed.rs`, `typecheck_variant`, `typecheck_record`, `typecheck_enum`: error messages "expected variant of {} cases, found {} cases", "expected record of {} fields, found {} fields". `component/types.rs`: `variants_equal`, `records_equal`, `enums_equal`, `flags_equal` compare count and names (github.com/bytecodealliance/wasmtime, main).
- Component model `WIT.md`: types "cannot be recursive"; adding a variant case "would be a breaking change". `Explainer.md`: handles `own` and `borrow`, `[method]` import names.
- wasmtime `component/linker.rs`: `func_new` signature, `instantiate_pre` doc.

## 6. Risks per option

- (a) Breaks every older gadget on each new kind, or needs several WIT versions loaded side by side (ADR 115 context).
- (a') Two homes for a property after the first release; WIT frozen on the first draft of 22 kinds; WIT size grows from 442 lines by roughly 250 to 300 (estimate).
- (b) Serde fails whole on a bad enum value, so every closed set needs a tolerant wrapper to keep today's repair rule. Unknown kinds need an envelope with raw props (`RawValue`) to keep `fallback`. The blob needs a size cap before parsing and the parser's depth limit (`serde_json` recursion limit 128 by default, the host caps depth at 24, `report.rs:45`). The WIT stops showing the tree, so the contract is a schema file; ADR 126 must compare it (V1 to V4 already do that for `vocabulary.json`). Authors in other languages get an object literal instead of prop lists, but no generated types from WIT. Tests build tables by hand (`validate_tests.rs` is 1 430 lines, `valid_view_tests.rs:828` and `placement_table_tests.rs` use `node("ts.badge", ...)`), so the test migration is large.
- (c)/(e) The prop list stays stringly typed for authors outside Rust. Rust authors never see it; they use `ui::text(...)`.
- (d) Per-call overhead unmeasured; a second builder implementation.

## 7. Not checked

- Run time of lift and validation: no benchmark exists; I did not run anything.
- The exact line count of validator code that only exists for wire typing: the ranges above are read from the file layout, not counted by tool.
- The gadget SDK's testing fake, `bindings.rs` and `ui_tree.rs` internals.
- Whether `schemars` fits the licence rule and the JSON rules V1 to V4.
- Whether a host can use wasmtime's dynamic `Val` API to accept older shapes (unproven).
