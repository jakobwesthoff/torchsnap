# Wire spike: the UI tree as a serialized blob (option b)

Todo 01M87AY71AY3WJG708SCF1XA0S. Worktree `torchsnap-rw-wirespike`, branch `rw-wirespike` (two commits on 65f2c0d5, not pushed, throwaway). Notes while working: `wirespike-notes.md`.

## 1. Summary

- Measured, not guessed: native encode and host decode of four trees in five formats, the canonical-ABI payload of today's table, the wasm size of each encoder, and a real crossing of the WASM boundary under the host's engine configuration (Winch, epoch interruption).
- A blob is smaller (about 2x for JSON, 4.6x for postcard against the lowered table) and cheaper to produce and cross in the guest. Under Winch the guest side of a 500-row list drops from 176 us (table) to 85 us (JSON). Text cleaning dominates the host side in every design (about 30 of 50 us for 10 rows), so the carrier moves the total by 10 to 50 percent, not by multiples.
- Only self-describing, name-keyed formats (JSON, CBOR, MessagePack in named mode) tolerate a host whose types grew. Postcard fails or silently reads the wrong value. MessagePack's compact array mode breaks on an inserted field.
- Nested blobs open a hazard the flat table does not have: a hostile gadget can nest a few thousand nodes. serde_json and ciborium refuse at 128 and 256 levels. rmp-serde and postcard have no limit and the process aborts (stack overflow) at depth 2 000 and 20 000 on a 2 MB stack.
- Recommendation: (b) with JSON is the better structure once the version-skew layer is gone, and the kind declarations it needs are the same ones option (e) needs, so the first step is common. If the maintainer wants the least risk before 1.0, do (e) first and take the carrier as a separate, later step. Details in section 6.

## 2. Setup

- Machine: Apple M4 Pro (arm64), macOS 27, rustc 1.98.1.
- Native numbers: `cargo test --release` of `torchsnap-gadget-ui`, target `aarch64-apple-darwin`, with the shared release profile of the gadgets workspace unchanged. Median of 15 samples of about 20 ms each. Run: `cargo test --release -p torchsnap-gadget-ui --features fmt-cbor,fmt-msgpack,fmt-postcard --target aarch64-apple-darwin wirespike::bench -- --ignored --nocapture`.
- Boundary numbers: `crates/torchsnap-core/tests/wire_spike_boundary.rs` loads `gadgets/target/wasm32-wasip2/release/wire_spike_wit.wasm` (release profile of the gadgets workspace: opt-level 3, fat LTO) into a wasmtime 51 engine with `Strategy::Winch`, component model, epoch interruption, one instance, repeated calls. Median of 11 samples of 100 ms.
- Code: `gadgets/gadget-ui/src/wirespike/` (serde types `blob.rs`, validator `check_body.rs`, trees `samples.rs`, formats `formats.rs`, `bench.rs`, `evolution.rs`), `gadgets/wire-spike` (size builds), `gadgets/wire-spike-wit` (boundary component), `gadget-sdk/src/tree.rs` (`to_wit` test).
- Trees (all built with the public builders, messages are strings): list of 10 rows and of 500 rows (each row: subtitle, hero icon, two keywords, badge and time accessories, two actions); a detail view (list of 8 rows, split, detail with title, 8 facts, divider, about 1 KB of markdown, code, in a scroll); a grid of 300 emoji cells. 500 rows is just under the 512 item limit.
- Baseline `just fullcycle` was not run: the branch is throwaway and its code is not meant to pass the gates (the spike adds a test-only feature, unwrap-style `expect`s and includes a file twice).

## 3. Measurements

### 3a. Native, per tree

"Gadget encode" is what the gadget runs after building the tree. For the table it is `encode_with`; for a blob it is the conversion from the builder's `Node` plus serialization (in a real (b) the builder would produce the shared types, so the conversion would shrink, see section 5). "Host decode+check" for the table is the whole `validate_view` (full checked tree). For a blob it is deserialization plus the spike's validator, which is a **lower bound** (section 7). Payload for the table is the size the canonical ABI lays out for the WIT `tree` record (computed from the layout rules: 36-byte node, 24-byte prop, 16-byte value, plus string and list contents), not a measured copy.

| tree | path | payload bytes | gadget encode (us) | host decode (us) | host decode+check (us) |
|---|---|---|---|---|---|
| 10 rows | table (today) | 7 824 | 7.2 | n/a | 52.9 (pass 1+2 alone 0.8) |
| 10 rows | JSON | 3 774 | 4.7 (1.9 + 2.8) | 7.2 | 37.7 |
| 10 rows | CBOR | 2 995 | 4.1 | 13.7 | 45.7 |
| 10 rows | MessagePack named | 2 995 | 4.4 | 4.7 | 36.3 |
| 10 rows | MessagePack array | 1 954 | 3.5 | 4.5 | 35.5 |
| 10 rows | postcard | 1 671 | 3.0 | 3.3 | 33.6 |
| 500 rows | table (today) | 38 655 | 31.2 | n/a | 254.3 (pass 1+2 4.2) |
| 500 rows | JSON | 18 646 | 22.6 (9.3 + 13.2) | 34.9 | 194.8 |
| 500 rows | CBOR | 14 876 | 19.7 | 68.4 | 223.9 |
| 500 rows | MessagePack named | 14 870 | 19.8 | 23.3 | 180.6 |
| 500 rows | MessagePack array | 9 789 | 16.8 | 21.8 | 181.0 |
| 500 rows | postcard | 8 450 | 14.8 | 16.9 | 172.1 |
| detail | table (today) | 8 402 | 6.3 | n/a | 61.7 (pass 1+2 1.0) |
| detail | JSON | 4 806 | 5.6 | 8.4 | 50.1 |
| detail | CBOR | 3 927 | 4.6 | 14.8 | 56.1 |
| detail | MessagePack named | 3 927 | 4.5 | 5.4 | 46.3 |
| detail | MessagePack array | 2 830 | 3.8 | 4.8 | 46.3 |
| detail | postcard | 2 427 | 3.3 | 3.5 | 44.4 |
| grid 300 | table (today) | 138 506 | 148.0 | n/a | 877.8 (pass 1+2 17.4) |
| grid 300 | JSON | 63 384 | 89.8 (41.3 + 48.5) | 168.3 | 471.4 |
| grid 300 | CBOR | 47 755 | 86.3 | 264.8 | 571.8 |
| grid 300 | MessagePack named | 47 755 | 81.2 | 102.2 | 409.9 |
| grid 300 | MessagePack array | 29 417 | 67.4 | 110.4 | 415.7 |
| grid 300 | postcard | 21 596 | 55.7 | 78.4 | 386.6 |

Reading: the blob check alone (decode+check minus decode) is about 30 us for 10 rows, 155 us for 500 rows, 300 us for the grid in every format. That is the text cleaning every design pays. The gadget builds the tree before encoding, which the table above leaves out and which is the same in all paths.

The SDK's step after `encode_with`, `to_wit` (table into the generated WIT record), costs 0 to 5 us (a move of owned data). The lowering and lifting are in 3b.

### 3b. Across the WASM boundary (Winch, one instance)

"Call total" is the guest call as the host sees it: build the tree in the guest, encode it, lower it, lift it into the host's generated types (table) or copy `list<u8>` (blob). "Minus build" subtracts a call that only builds the tree in the guest (no tree crosses), so it is encode, lowering and lift. "Host after" for the table is conversion of the generated record to the model's table plus `validate_view`; for a blob it is decode plus the spike's check (lower bound). All in microseconds.

| tree | path | bytes | call total | minus build | host after | total |
|---|---|---|---|---|---|---|
| 10 rows | build only | - | 16.2 | 0 | - | - |
| 10 rows | table (today) | n/a | 54.5 | 38.3 | 58.5 | 113.0 |
| 10 rows | JSON | 3 774 | 33.2 | 17.0 | 40.6 | 73.8 |
| 10 rows | CBOR | 2 995 | 30.3 | 14.1 | 46.2 | 76.5 |
| 10 rows | MessagePack named | 2 995 | 29.6 | 13.4 | 37.8 | 67.4 |
| 10 rows | MessagePack array | 1 954 | 28.5 | 12.3 | 38.0 | 66.5 |
| 10 rows | postcard | 1 671 | 25.2 | 9.0 | 35.3 | 60.5 |
| 500 rows | build only | - | 739.5 | 0 | - | - |
| 500 rows | table (today) | n/a | 915.6 | 176.1 | 291.2 | 1 206.8 |
| 500 rows | JSON | 18 646 | 824.6 | 85.2 | 204.3 | 1 028.9 |
| 500 rows | CBOR | 14 876 | 818.8 | 79.3 | 231.5 | 1 050.3 |
| 500 rows | MessagePack named | 14 870 | 801.0 | 61.5 | 188.6 | 989.6 |
| 500 rows | MessagePack array | 9 789 | 784.3 | 44.8 | 182.0 | 966.3 |
| 500 rows | postcard | 8 450 | 756.0 | 16.5 | 175.0 | 931.0 |
| detail | build only | - | 12.9 | 0 | - | - |
| detail | table (today) | n/a | 48.3 | 35.4 | 65.0 | 113.3 |
| detail | JSON | 4 806 | 32.6 | 19.7 | 48.8 | 81.4 |
| detail | CBOR | 3 927 | 27.9 | 15.0 | 54.4 | 82.3 |
| detail | MessagePack named | 3 927 | 27.2 | 14.3 | 46.0 | 73.1 |
| detail | MessagePack array | 2 830 | 25.8 | 12.9 | 45.6 | 71.3 |
| detail | postcard | 2 427 | 22.4 | 9.5 | 43.6 | 66.0 |
| grid 300 | build only | - | 204.7 | 0 | - | - |
| grid 300 | table (today) | n/a | 930.3 | 725.7 | 979.0 | 1 909.3 |
| grid 300 | JSON | 63 384 | 504.5 | 299.8 | 474.3 | 978.7 |
| grid 300 | CBOR | 47 755 | 464.0 | 259.3 | 550.1 | 1 014.1 |
| grid 300 | MessagePack named | 47 755 | 454.0 | 249.3 | 408.6 | 862.6 |
| grid 300 | MessagePack array | 29 417 | 447.6 | 243.0 | 418.9 | 866.5 |
| grid 300 | postcard | 21 596 | 376.3 | 171.7 | 372.0 | 748.3 |

Reading:
- Winch makes the guest slow. Encoding the 500-row table costs 176 us in the guest against 31 us native, so a smaller guest-side encoder matters more in the product than the native table suggests. Cranelift was not measured (the host uses Winch, ADR 0043).
- Building the tree in the guest (740 us for 500 rows) dwarfs every carrier difference for long lists. Neither (b) nor (e) changes it.
- JSON cuts the crossing share (minus build) by 55 percent (10 rows), 52 percent (500), 44 percent (detail), 59 percent (grid) against today's table. Postcard cuts the remainder by another 43 to 81 percent, but see section 4 for why it is out.
- The "total" of blobs omits the part of validation the spike does not implement (the checked tree). Do not read the total as a saving of the printed size. The solid statements are the crossing columns and the payload.

### 3c. Wasm size on the gadget side

`gadgets/wire-spike` builds a gadget-like cdylib (the builder, the sample trees and one encoder), release profile, `wasm32-wasip2`, as a component. Baseline is today's `encode_with`. The delta is what swapping the encoder for conversion plus the format costs. The gadget-ui crate is the same in all rows.

| encoder | .wasm bytes | delta vs table | gzip -9 |
|---|---|---|---|
| table (`encode_with`) | 224 540 | 0 | 82 947 |
| JSON (serde_json) | 264 664 | +40 124 | 99 278 |
| CBOR (ciborium) | 248 339 | +23 799 | 87 870 |
| MessagePack named (rmp-serde) | 271 321 | +46 781 | 93 206 |
| MessagePack array | 273 795 | +49 255 | 92 492 |
| postcard 1.1.3 | 220 967 (rebuilt after the version change) | about -3 600 | not rebuilt |

The JSON and MessagePack deltas include the serde derives for about 45 types and the spike's builder-to-blob conversion, which a real (b) would reduce. `serde_json` is already a dependency of both `gadget-ui` and the SDK, so part of the JSON figure may be paid by every gadget today. Not separated; the spike did not build a variant with serde derive and no format.

## 4. Format comparison

Licences come from `cargo tree -f '{p}|{l}'` on the exact versions that resolved; these are the licence fields of `cargo metadata`. No GPL, LGPL, AGPL or unlicensed package appears.

| format | crate and version | licence | transitive crates added (licence) |
|---|---|---|---|
| JSON | serde_json 1.0.154 | MIT OR Apache-2.0 | already in the tree (itoa, memchr, zmij) |
| CBOR | ciborium 0.2.2 | Apache-2.0 only | ciborium-io, ciborium-ll (Apache-2.0), half 2.7.1 (MIT OR Apache-2.0) |
| MessagePack | rmp-serde 1.3.1 | MIT | rmp 0.8.15 (MIT), byteorder 1.5.0 (Unlicense OR MIT) |
| postcard | postcard 1.1.3 (1.2.0 for the native numbers; the root workspace pins wasmtime's 1.1.3) | MIT OR Apache-2.0 | cobs 0.3.0, heapless 0.7.17, hash32 0.2.1 (MIT OR Apache-2.0), zerocopy 0.8.64 (BSD-2-Clause OR Apache-2.0 OR MIT, resolved in 1.2.0), tinyvec (Zlib OR Apache-2.0 OR MIT) |

bincode was not measured: postcard is the same family (positional, no self-description), so its evolution behaviour would be the same. The gadget-side cost depends on the same serde code.

### 4a. Can an older gadget still be read by a newer host?

Test: `wirespike/evolution.rs::evolution_matrix`. A "v1" gadget writes a node. The host reads it with types that gained something ("v2"). Cells say what happened.

| host change | JSON | CBOR | MsgPack named | MsgPack array | postcard |
|---|---|---|---|---|---|
| field appended to a struct (`#[serde(default)]`) | ok | ok | ok | ok | fails |
| field inserted before the last field | ok | ok | ok | fails | fails |
| enum case appended | ok | ok | ok | ok | ok |
| enum case inserted in the middle | ok | ok | ok | ok | **wrong value** (Accent read as Info) |
| node kind appended | ok | ok | ok | ok | ok |
| node kind inserted in the middle | ok | ok | ok | ok | fails |

The three name-keyed formats read all six cases because fields and enum variants travel by name. The MessagePack array mode writes structs as arrays, so an inserted field shifts the rest. Postcard writes variant indexes and fields in order, so anything but appending breaks, and an inserted enum case turns one tone into another without an error. Positional formats would need a rule "append only, never insert, never reorder" forever, with no tool to enforce it on the gadget side of a build that predates the change. That rules out postcard and the MessagePack array mode for a format whose point is additive growth.

The other direction (a newer gadget on an older host), which the maintainer does not need:
- Unknown extra field: ignored by JSON, CBOR, MessagePack named and postcard (by accident for postcard, since the trailing bytes are not read); MessagePack array fails.
- Unknown enum case in a closed set with a `#[serde(other)] Unknown` case: decodes as `Unknown` in all five.
- Unknown node kind in an externally tagged `Kind` enum: the whole tree fails in all five. Keeping a tolerant `fallback` would need an adjacently tagged envelope or raw values, which is why dropping the version-skew layer simplifies (b).

### 4b. A bad value in one property

- A string the closed set does not know (`tone: "neon"`): with an `Unknown` case (`#[serde(other)]`) it decodes in every format and a one-line repair maps it to the default and records a diagnostic. This is today's rule per property. For postcard it works only by accident (the string length reads as a case index), and the stream is misaligned for whatever follows.
- A value of the wrong type (`max_lines: "three"` where a number is expected): refuses the whole blob in every format by default. A wrapper type (`Lenient<T>`, an untagged enum with `IgnoredAny` as the second case) repairs that one property in JSON, CBOR and both MessagePack modes. Postcard cannot skip a value of unknown shape, so it cannot.
- Values that are the right type but out of range or unclean (NaN fraction, over-long text, empty key, duplicate item keys, markup characters) stay with post-decode checks, as today. The spike validator does these on the decoded tree.
- Out-of-range numbers (a `u32` field sent 5e9) fail decoding unless wrapped like the wrong type.
- A Rust gadget built on the shared types cannot produce a wrong-typed property at all. The wrapper only helps against gadgets in other languages or hostile bytes, where refusing the tree is also defensible. Which the maintainer prefers is a product decision, not a technical one.

### 4c. Untrusted nesting

Test: `evolution.rs::depth_probe` (chain of `scroll` nodes, decoded on a 2 MB thread stack in a child process).

| format | depth 200 | depth 2 000 | depth 20 000 |
|---|---|---|---|
| JSON | refused (serde_json recursion limit 128) | refused | refused |
| CBOR | refused (ciborium limit 256) | refused | refused |
| MessagePack named | decoded | process aborts | process aborts |
| MessagePack array | decoded | process aborts | process aborts |
| postcard | decoded | decoded | process aborts |

The flat table has no such hazard: pass 2 of the validator rejects a reference that does not point forward, and the walker's depth cap is 24. A nested blob needs a guard in every design: either a format with a built-in limit (JSON, CBOR), a depth-counting `Deserialize` for the `Box<Node>` fields, or a flat table inside the blob. A size cap before decoding does not help, since 20 000 levels cost 40 KB in postcard.

## 5. Shape of (b)

### 5a. Types

One declaration per kind. The spike has 18 of the 20 kinds (not image, not inline) in `wirespike/blob.rs`. Excerpt of the shape (simplified from the spike):

```rust
// Closed sets: a value the host does not know decodes as `Unknown`,
// which the validator repairs to the default.
closed_set!(Tone, Normal { Normal, Muted, Accent, Success, Warning, Danger });

#[derive(Serialize, Deserialize)]
pub struct Badge {
    pub label: String,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Serialize, Deserialize)]
pub struct Stack {
    #[serde(default)] pub axis: Axis,
    #[serde(default)] pub gap: Gap,
    #[serde(default)] pub align: Align,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,        // nesting replaces the index table
}

#[derive(Serialize, Deserialize)]
pub struct Collection {
    pub label: String,
    pub layout: Layout,             // Rows { size } | Grid { size, aspect }
    pub total: u32,
    #[serde(default)] pub offset: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,           // items inside, not a node table with indexes
    // sections, empty, initial, selected-index, matcher, loading, ...
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind { Stack(Stack), Badge(Badge), Collection(Collection), /* ... */ }

#[derive(Serialize, Deserialize)]
pub struct Node { #[serde(default)] pub key: Option<String>, pub kind: Kind }
```

Additive evolution is `#[serde(default)]` on a new field and a new case at the end of `Kind` or a closed set. A required property that later becomes optional is a loosening that already works. A property that is removed stays accepted and ignored.

### 5b. What replaces the eight places

Today a kind such as `ts.badge` is described in node.rs (`BadgeNode`), build.rs (builder), vocabulary.rs (`KindDef`), encode.rs twice (`push` and `push_accessory`), validate.rs twice (`decode_kind` and the accessory decoder), and `vocabulary.json`, kept equal by `vocabulary_tests.rs` and `placement_table_tests.rs`. With (b):

| place today | with (b) |
|---|---|
| node.rs struct | the declaration above is the struct |
| build.rs builder | stays as author API and fills the struct. The message type is the open point (below) |
| vocabulary.rs `KindDef` and `PropDef` | goes. Names, types, defaults and closed sets are the struct. `since` becomes a doc attribute or a test over the schema |
| encode.rs, two sites | serde derive. One mapping of the action message to its command string per node (see below) |
| validate.rs, two decode sites, `Props`, `collect`, pass 2 | decoding is serde. Pass 2 (forest rules) goes with the table. A `check` function per kind stays |
| vocabulary.json | a JSON Schema generated from the types (a generator needs its own licence check; not tried) or checked-in types as the contract |

What stays, in the spike's `check_body.rs` (302 lines for the subset): node count, depth, container children, items, sections, facts, list lengths, key length and cleaning, item key uniqueness, text cleaning with the real `clean_line` and `clean_block_text`, text byte budget, closed-set repair, fraction clamping, placement of a collection (root, stack, first pane of a split). Not in the spike: the checked tree (`ValidKind`, `ValidView`), key paths, windows, empty-state and action rules, markdown link counting, image sources, inline views, diagnostics with paths. These are the roughly 1 600 lines of the first report that stay in every design.

Sketch of one per-kind check:

```rust
impl Check for Badge {
    fn check(&mut self, cx: &mut Cx) -> Result<(), Refusal> {
        cx.line(&mut self.label);          // clean, cut at the grapheme limit, count the bytes
        cx.repair(&mut self.tone);         // Unknown becomes Normal, one diagnostic
        Ok(())
    }
}
```

### 5c. Costs the spike showed

- The builder is generic over the message type (`Node<M>`, `Action<M>`). The spike converts it to a string-command tree by hand: about 300 lines for 18 kinds (`blob.rs`, section "From the builder's tree"). Unless the shared types are generic over the command (`Node<C>` with `Serialize` where `C: Serialize`, and a `map_commands` that is one generic function), (b) trades the encoder for an equally long converter. This is the largest structural question left.
- Two declarations in the spike (`map` and `pos`) exist only because skipping empty fields breaks positional formats. With JSON only, one declaration.
- The WIT stops showing the tree. The contract becomes the shared types, so ADR 126's compatibility check needs a machine-readable form of them (schema, or the types themselves in a crate both sides build). The `vocabulary` compatibility test (593 lines) is replaced, not removed.
- Authors in other languages get a JSON document to hand-write against a schema instead of prop lists.
- Fingerprinting unchanged trees (`WireTree::fingerprint`, 40 lines) becomes a hash of the bytes. `item_nodes` becomes a walk of the nested value.
- Size of the carrier in WIT: `list<u8>` (no UTF-8 validation by the canonical ABI) or `string` (validated, costs a pass). Not measured.

## 6. Recommendation

Format: **JSON (serde_json)** if (b) is chosen.
- Meets every tolerance requirement of section 4a and 4b; has a recursion limit that holds; is already a dependency of `gadget-ui` and the SDK; the existing precedent in the WIT (action commands and `setting-change.value` are JSON strings); readable in logs; schema tools exist; other-language authors can write it.
- Costs against MessagePack named: 26 percent more bytes, decode 1.5 to 1.7 times slower (7.2 against 4.7 us for 10 rows, 168 against 102 us for the grid). Both are below the text cleaning that runs after. MessagePack named has the largest wasm delta (+47 KB against +40 KB) and aborts on deep nesting without a guard.
- CBOR: smallest self-describing wasm delta (+24 KB) but the slowest decode (1.6 to 1.9 times JSON: 265 against 168 us on the grid, 13.7 against 7.2 us for 10 rows) and an Apache-2.0-only licence. No gain over JSON that matters.
- postcard and MessagePack array: no. Evolution fails or goes silently wrong (4a), no per-property repair (4b), no recursion limit (4c).

(b) against (e), judged by structure first:
- Structure: both give one declaration per kind and delete the hand-kept `PropDef` tables and the equality tests. (b) additionally deletes the flat-table machinery: `WireTree`, the index and forest rules (pass 2), `Value`/`Prop`, the `tree` interface of the WIT, the lift in `bindings.rs` and `ui_tree.rs` (not measured in detail), and it gets nesting. With the maintainer's decision to drop `requires-ui`, `fallback`, `required` and class, (b)'s hardest part (a tolerant envelope for unknown kinds) disappears. (b) costs a depth guard, a schema as the contract, and the message-type mapping. (e) keeps all of the WIT and the table.
- Speed: (b) with JSON halves the crossing share in the guest (section 3b) and the payload, and shrinks the host's work by the table lift. Total savings per view call are tens of microseconds for ordinary lists and about 0.4 ms for a 300-cell grid in the guest crossing; they are real but small against the guest building the tree and against text cleaning. Speed alone does not justify (b).
- Size: payload about half; wasm +40 KB for the JSON encoder against today's, partly paid already.
- Timing: after 1.0 the old interface stays for good and a blob becomes a second interface (first report). That argues for deciding now, in a 0.x.

My call: take (b) with JSON, **conditional on** the message-type mapping being one generic function and on the depth guard (JSON's own limit of 128 is enough, the host cap is 24). If either turns out to need hand-written code per kind, fall back to (e). Start with the step both need: declare each kind as a serde struct with `#[serde(default)]` and closed sets with an `Unknown` case, independent of the carrier. That is exactly (e)'s step 1, so no work is lost if the carrier decision goes the other way.

## 7. Not measured, and open questions

Not measured:
- The checked tree. The spike validator stops at cleaning, counts and placement of the collection. `validate_view` also builds `ValidView`, assigns key paths and applies windows. The gap is unknown; it is part of the 53 us (10 rows) and exists in every design. So the "host after" columns for blobs are lower bounds, and the totals of 3b are optimistic for blobs by an unknown amount of that order.
- Cranelift (the host uses Winch). Guest numbers differ.
- Image and inline kinds, window requests, the view loop, `list<u8>` against `string`, host memory, compression.
- Other crates (bincode, rkyv, simd-json, serde_json with `RawValue`). Not needed for the decision.
- Schema generation (`schemars` or similar) and its licence.
- Whether a derive `Check` trait can replace per-kind validation code, or whether it stays hand-written (the spike's is hand-written).
- A baseline `just fullcycle` (throwaway branch).

Open questions for the maintainer:
1. Should a wrong-typed property from a non-Rust gadget repair that property (needs `Lenient<T>` fields) or refuse the tree? A typed SDK cannot produce one. Recommendation: refuse, keep `Unknown` repair only for closed sets and the semantic checks after decoding. Reason: it removes a wrapper from every field.
2. Shared builder and wire types, generic over the command (`Node<C>`), or a converter? Recommendation: generic over the command, since the converter is the largest piece of code the spike needed (about 300 lines).
3. Contract file for ADR 126: generated schema or the shared types crate as the contract? Not decided; needs the generator's licence check if a schema.
