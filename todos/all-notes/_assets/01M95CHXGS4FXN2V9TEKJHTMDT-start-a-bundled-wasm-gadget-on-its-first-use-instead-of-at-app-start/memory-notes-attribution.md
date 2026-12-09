# Attribution notes (Sonnet agent, 2026-12-05)

Harness: /tmp/ts-attr-lib.sh on the Mac (copy kept in scratchpad attr/lib.sh): test instance on throw-away profile, `footprint -p PID` parsed per category. Bundle: target/bundle/Torchsnap.app at 84e764b6d, binary has symbols (nm: 158k lines).

## Timeline run 1 and 2 (timeline.sh: idle10, idle60, show, query Safari, dismiss+5s, 20 show/dismiss cycles)
Run 1: idle10 total 140 (Malloc Small 73, Large 20, Foundation 31) ; idle60 89 (Small 60, Large 14, Foundation 0, SmallRecl 11); visible_empty 249 (IOSurface 30 but total +160 MB, other categories not in my parse); visible_safari 250; dismiss5s 95; after20cycles 96; +30s 95.
Run 2 idle10: 123 (Small 57, Foundation 31, SmallRecl 43).
Findings so far: Foundation 31 MB exists at 10 s and is gone at 60 s (transient start-up). idle at 60 s is about 89-95 MB, not 112.
From `man footprint`: Footprint = sum of the Dirty column; Reclaimable is a separate column, NOT part of footprint (to verify numerically).
Code: wasmtime 51, features async+component-model+winch only (crates/torchsnap-gadget-runtime/Cargo.toml:35), Config in runtime/engine.rs:84-96 (Winch, wide_arithmetic, epoch_interruption). CachedComponent (runtime/cached_component.rs) compiles on cache miss, serialises to <gadget home>/compile-cache, then deserialize_file (mmap). A fresh bench profile has an EMPTY compile cache: every bench start compiles all 5 gadgets (to verify against warm-cache start).

## KEY FINDINGS after timeline + cold/warm runs (scripts: /tmp/ts-attr-*.sh on Mac, copies in scratchpad attr/)
Timeline on a FRESH profile (as bench-memory does), run 1 / run 2 (MB, `footprint` total):
- idle10: 140 / 123 (Malloc Small 73/57, Malloc Large 20, Foundation 31, Untagged 7.7, SmallReclaimable 0/43)
- idle60: 89 / 70 (Foundation 0, Large 14/12, Small 60/43, Reclaimable 11/56)
- visible empty (3 s after show): 249 / 215; visible+Safari: 250 / 215
- dismiss+5s: 95 / 60; after 20 show/dismiss cycles: 96 / 60-67; +30 s: 95 / 67
=> window open costs about +160 MB, all of it graphics (see below); dismiss returns it fully (IOSurface back to 0). 20 cycles do not grow anything (95 -> 96).
=> the idle number swings 60..95 between identical runs because of how much memory the allocator has handed back as "reclaimable" (see item 3).

COLD vs WARM compile cache (warm.sh; same profile started twice; cwasm files in <profile>/data/app.torchsnap/gadget-home/<id>/compile-cache/):
- cold start (empty cache, which every bench-memory run is): idle10 134, idle60 66 (Small 44 dirty + 66 reclaimable, Large 5.8)
- warm start (cache present, which every real start after the first is): idle10 39 / 37, idle60 39 / 35. Malloc Small 22-24, Malloc Large 5.8, Untagged 2.2, Foundation 0, Reclaimable 0-2.
- cwasm sizes: calculator 8.46 MB, open-url 6.16, emoji-picker 3.83, bangs 1.86, awake 1.51 = 21.8 MB (mmapped, clean "mapped file", not footprint).
=> The benchmark's 113 MB idle is mostly first-run compilation (Winch) of the five WASM gadgets in an empty profile; with a warm cache the process idles at 35-39 MB. The benchmark never warms the cache.
Visible with warm cache (warm2_visible): total 196 = Owned physical footprint (unmapped) (graphics) 114 MB + IOSurface 30 MB + IOAccelerator (graphics) 10 MB + rest 42. (warm1_visible showed only 38 MB: show was 3 s old and window not drawn? to re-check.)

## Coordinator message 2026-12-05 ~13:40: measure warm, focus on launcher visible
Everything below is labelled cold (empty profile) or warm (second start of a profile that ran 60 s). Lead's own numbers agree with mine (warm idle 37-39, visible Safari 197-198, 5 s after dismiss 42).
Code facts (pinned GPUI 2ef6b6b, ~/.cargo/git/checkouts/zed-a70e2ad075855582/2ef6b6b/crates/gpui_apple/src):
- The launcher window is built per show and removed on dismiss (windows/launcher/window.rs:56-115 options, `show: false`, Presentation::Panel; before_remove closes the view). Each new window builds a MetalRenderer: metal library, 9 render pipeline states (metal_renderer.rs:250-400), a CAMetalLayer with maximumDrawableCount 3 (metal_renderer.rs:195), BGRA8Unorm, Transparent window_background => non-opaque layer.
- Window size 808 pt wide (CARD_WIDTH 680 + 2*64) and about 760 pt high (windows/launcher/mod.rs:104-125), Mac display scale 2 => drawable ~1616x1500 px x 4 B = 9.7 MB per drawable, x3 drawables = ~29 MB. That matches IOSurface 30 MB at visible.
- Atlas: 1024x1024 default textures, shared storage, images >512 px get a dedicated texture (metal_atlas.rs:15-29, 300-345). Instance buffer pool starts at 2 MB per buffer, doubles when a frame needs more (metal_renderer.rs:56-135, 1500-1545), logs "increased instance buffer size".
- Depth32Float texture is Memoryless on Apple GPUs (metal_renderer.rs:841-852): no backing store.
- man footprint: "Owned physical footprint (unmapped) (graphics)" is graphics memory billed to the process that is not mapped into its address space (driver/GPU-owned).

## Launcher visible, WARM (visible.sh, visible2.sh; data in attribution-data/visible-warm/*, scripts in attribution-data/)
Same bundle, warm profile (first start 60 s, killed, second start measured). Idle 20 s warm: 38 MB. Launcher shown (`show`): 188-195 MB at +1 s, unchanged to +10 s.
footprint categories at visible (show-base-v.txt, phys_footprint 194 MB):
- Owned physical footprint (unmapped) (graphics): 114 MB, 39 regions, mostly 256-page (4 MB) chunks. Not mapped into the process, GPU driver owned.
- IOSurface: 30 MB = 3 x `CAMetalLayer Display Drawable` 1616x1592 BGRA (10.3 MB each; 808x796 pt window at scale 2). maximumDrawableCount 3 (metal_renderer.rs:195).
- IOAccelerator (graphics): 10 MB, 30 regions (Metal shared-storage resources: glyph/sprite atlases, instance buffers; 66+258+128+64+48+... pages of 16 KB).
- Malloc Small 22, Malloc Large 3.6 (drops from 5.8 at idle), Untagged 2.2, rest ~3.
Variants (warm): mascot_mode off: 188 (-6: IOAccelerator 10 -> 6.6 MB, the mascot atlas), unmapped 114 unchanged. Query ":" (emoji grid) 211 (+17 vs Safari: IOAccelerator 17 MB, Malloc Small +4). Safari query vs empty: same 194-195.
Settings window alone (warm): 122 total, IOSurface 52 MB (3 drawables of 1634x2726 = 17.8 MB each), unmapped graphics only 6.9 MB dirty + 60 MB RECLAIMABLE. Welcome window alone: 121 (IOSurface 52, unmapped 6.8 dirty + 60 rcl). Update window: 112 (IOSurface 39). Console window: no change (does not open without dev console).
Settings first, launcher second (visible2.sh C): settings alone 189 (unmapped graphics 116 dirty), +launcher 228 (unmapped 118, IOSurface 17 -> 45, IOAccelerator 8.7 -> 14), launcher dismissed 73 (unmapped 3.8 dirty + 48 rcl), settings closed + 20 s 47.
=> The 114-118 MB "unmapped graphics" is a per-process pool of the GPU driver (allocated by the first window that renders, ~28 x 4 MB), not per window: a second window adds ~2 MB to it. It does not depend on mascot or query. It is counted in the footprint only while it is "dirty"; once the GPU is idle it turns reclaimable (settings/welcome after 4 s: 7 dirty + 60 rcl) and drops out of phys_footprint.
=> Per-window cost that does scale with window size: the drawables, 3 x w x h x 4 B (launcher 30.9 MB, settings 53.5 MB) plus about 10 MB of Metal shared resources.
=> The launcher window is destroyed on dismiss: IOSurface goes to 0 and unmapped graphics to ~4 MB dirty + reclaimable; footprint returns to 40-42 MB within 1 s.
Caveat: other agents' test instances run on the Mac and steal focus; the launcher panel then hides itself (visible2 A: gone before +30 s), and in one run (show-base2) the show produced no window (41 MB at +10 s). Visible numbers are taken only from runs whose status.visible was true.
Wasm gadget static data: initial linear memory (wasm-tools print of the bundled modules) awake 18 pages (1.1 MB), bangs 18 (1.1 MB), open-url 20 (1.25 MB), calculator 24 (1.5 MB), emoji-picker 33 (2.1 MB). Module size awake 0.41 MB, bangs 0.49, calculator 2.3, emoji 1.77, open-url 1.64; compiled cwasm 1.5 / 1.9 / 8.5 / 3.8 / 6.2 MB.

## Per gadget (gadgets.sh; raw lines in attribution-data/gadgets-run1.out, full footprints in attribution-data/gadgets/)
Method: `enabled.<id>: false` for every gadget except the listed ones (ids: calculator, emoji-picker, bangs, open-url, awake = WASM; app-launcher, clipboard-manager, system-preferences, system-commands, builtin-commands = native). Fresh profile, start, 40 s -> `cold40` (compile cache and icon cache empty), stop, restart the same profile, 20 s -> `warm20`. MB, footprint total / Malloc Small / Malloc Large / Untagged.
| combo | cold 40 s | warm 20 s |
| all on | 82 (S47 L20 U7.7, reclaimable 44) / 86 | 38 (S23 L5.8 U2.2) / 37 |
| all off | 23 | 22 (S12 L3.6 U0.3) |
| only calculator | 55 (S29 L20) | 29 (S17 L5.8) |
| only emoji-picker | 47 (S30 L8.3 U2.0) | 28 (S16 L3.6 U2.0) |
| only bangs | 46 (S28 U5.8) | 24 (S14) |
| only open-url | 57 (S40 L9.5) | 26 (S16) |
| only awake | 34 (S24) | 24 (S14) |
| only app-launcher | 36 (S26) | 24 (S14) |
| only clipboard-manager | 22 | 23 |
| only system-preferences | 32 (S22) | 22 |
| only system-commands | 23 | 23 |
| only builtin-commands | 23 | 23 |
Reading (warm, over the 22 MB host baseline): calculator +7, emoji-picker +6 (Untagged +1.7), open-url +4, bangs +2, awake +2, app-launcher +2, clipboard-manager +1, system-commands +1, system-preferences 0, builtin-commands +1. Sum of single deltas is 26, the all-on delta is 15-16, so each "only" run carries the same fixed WASM-runtime cost (engine, linker, epoch ticker: awake and bangs at +2 show its floor) once; WASM total about +15 MB warm over a no-gadget start, native gadgets about +1-2.
Cold-only extras (cold40 minus warm20): calculator +26 (Malloc Large 20 = Winch compile buffer of the biggest component, 8.5 MB cwasm), open-url +31 (S40, L9.5), emoji-picker +19, bangs +22, awake +10, app-launcher +12 (icon pass), system-preferences +10 (indexing pass); clipboard, system-commands, builtin-commands none.

## The 114 MB GPU pool swings between dirty and reclaimable (visible3.sh, visible4.sh; attribution-data/visible34.out)
Settings window left open and idle, footprint every 2 s (warm): "Owned physical footprint (unmapped) (graphics)" reads 6.8 dirty + 92 reclaimable (total 126), then reclaimable shrinks 92 -> 60 -> 40 while dirty stays 6.8 (total 123), then at one sample it is 119 dirty + 0 reclaimable (total 238!), then 6.8 + 92 again and so on, with no user action. So the driver pool (about 112-119 MB, same size for the 1616x1592 launcher and the 1634x2726 settings window) is allocated, marked volatile (reclaimable, outside phys_footprint) and re-used (dirty, inside phys_footprint) by the GPU driver on its own schedule; the launcher keeps it dirty for its whole life (114 dirty at +1 s, +12 s, CPU 0.1 %, one display-link sample in a 2 s `sample`).
=> any single footprint read while a window is open is 118-125 MB (volatile phase) or 195-240 MB (dirty phase). The benchmark's "launcher visible 285 MB" is the dirty phase plus a bigger scene (cold start plus its own 130 MB baseline), the 285 vs ~195 gap is baseline cold-start residue (112 vs 40 MB) not window cost.
Launcher 60 s series: visible:true +4 s 198, +8 s 198, then the panel hid itself at ~+10 s (visible:false while the footprint still read 198 for one sample, then 42 from +16 s on, stable at 42-43 to +60 s). No growth with time. The self-hide is the panel losing key status to another app on the Mac, not the app's own timer (to verify in code if it matters).
CPU of the visible launcher at rest: 0.0-0.9 %. `sample` shows the 14 `torchsnap-core` pool threads parked, main thread in the run loop, one display-link callback in 1273 samples.

## Groups (gadgets2.sh; attribution-data/gadgets-run2.out). MB total, cold 40 s / warm 20 s
- none on: 23 / 22
- natives only (app-launcher, clipboard-manager, system-preferences, system-commands, builtin-commands): 51 / 25
- WASM only (calculator, emoji-picker, bangs, open-url, awake): 79, 77 / 37, 37
- all on, repeats: 82, 86, 71, 88 / 38, 37, 39, 37
=> warm: host with every gadget off 22 MB; the five native gadgets +3; the five WASM gadgets +15; both +15-17 (overlap about 1-2). Spread of repeats +-1 MB warm, +-8 MB cold at 40 s (reclaimable moves).
=> cold at 40 s: natives +28 (icon and preferences passes), WASM +55-57 (compilation), all +49-65.

## Allocation sites (alloc.sh, cold3.sh, cold4.sh, frag.sh, relief2.sh; data in attribution-data/alloc/)
Method: MallocStackLogging=1 on a test instance, `malloc_history -callTree` and `heap -sortBySize`; `parse_tree.py`/`tree_top.py`/`anc.py` fold the call tree. Binary has symbols, so Rust frames resolve. Numbers are live malloc bytes at the time of the dump (WARM start, 25 s after start, footprint 40 MB under MSL).
Live heap: `heap` says 49.9k nodes / 17.6 MB (all gadgets on), 41.8k nodes / 15.4 MB (all off). Footprint's malloc categories are about 30 MB (Small 22 + Large 5.8 + Tiny 0.3 + Metadata 1.3), so about 12 MB of dirty malloc pages hold no live block (freed and not given back, or blocks `heap` does not enumerate). `malloc_zone_pressure_relief(NULL,0)` called from an injected dylib (DYLD_INSERT_LIBRARIES, bundle is unsigned) at 20 s returns 0 bytes both cold and warm and does not move the footprint (relief2.sh).
Top holders, warm idle (live, MSL call tree; MB):
 1. 6.0  std::backtrace symbol resolution in the file-log writer thread: `torchsnap_app::file_log::writer_loop` (crates/torchsnap-app/src/file_log.rs) -> `torchsnap_console::stack::Stack::text` (crates/torchsnap-console/src/stack.rs) -> `Backtrace Display::fmt` -> gimli `macho::Object::parse` -> one `Vec` realloc to 6160 KB (`heap` lists a single 6160 KB block, vmmap shows Malloc Large 3.7 MB resident for it). Triggered by the first WARN/ERROR record: records capture `Backtrace::force_capture()` (stack.rs:162, capture_for in console/collector.rs:494 and app/src/log.rs:535) and the writer resolves it to text. In a test instance the WARN is "Hotkeys::replace is not supported on this platform" (shortcuts.register, twice per start, logs/torchsnap.log); any warn or error does it in a real run. The table is cached in a std LazyLock for the process lifetime. Same 6.02 MB in every config (all-off included), so it is part of the 22 MB floor.
 2. 3.4  gadget start: `GadgetSlot::submit` -> `lifecycle::start_gadget` (torchsnap-gadget-host) on blocking-pool threads; WasmGadgetBridge::enable 3.09 MB: wasmtime `Component::deserialize_file` 0.81 MB (ComponentArtifacts serde 0.74), `InstanceAllocator::on_demand` `MemoryCreator::new_memory` 29 mmaps 1.86 MB (linear memories, `Untagged` 1.9 MB higher than with WASM off), libunwind DwarfFDECache 0.14 MB; native clipboard SqlStorage::open 0.17 MB.
 3. 4.06 gpui_macos `did_finish_launching` (AppKit finishing launch): NSWindow `_commonInitFrame` 1.56 MB (the app's hidden windows), the rest AppKit/CoreGraphics.
 4. 2.7  gpui `Application::with_platform`: two `gpui::arena::Arena::new` of 1.02 MB each (element arenas, `Malloc Large (empty)` 4 MB region) and `read_displays` 0.67 MB.
 5. 1.5  SQLite per gadget: `torchsnap_storage::guest_sql::GuestDatabase::open_with` 0.70 + 0.54 + 0.33 (x_malloc of the guest sql allocator, 976 blocks 1.25 MB).
 6. 0.84 ColorSync `MakeTRC` colour-profile tables (6 callocs of 140 KB).
 7. 0.76 `AppStart::StartSteps::windows`, 0.50 `StartSteps::core`.
 8. 0.76 mascot: `mascot_lifecycle::init` 0.50 (BTreeMap<String, MascotInfo>, 102 allocs 183 KB at one site) and `MascotStore::open` 0.26.
 9. 0.5  AppKit `NSCGSDisplayConfigurationGetCurrent` (displays), 0.43 TSM keyboard layout, 0.3 Metal MTLLoader/BinaryArchive.
10. 0.31 serde_json parse into BTreeMap<String,...> (settings or manifests).
11. 0.19 objc `weak_resize`, 0.18 objc method cache, 0.05 tokio broadcast channel (settings), 0.05 mio events, 0.04 rustls hashbrown.
Not malloc: Untagged 2.2 MB (1.9 of it the WASM linear memories), page table 0.8, __DATA_DIRTY 1.3, __DATA 0.9, Stack 0.5-0.6 (29 stacks), mapped file dirty 0.5 (68 MB clean mapped: binary 75 MB, 21.8 MB cwasm), Malloc Metadata 1.3.
Warm idle floor (every gadget off) is 22 MB: of that 6 MB backtrace table, 2 MB arenas, 1.5 MB SQLite, AppKit/GPUI init, system frameworks.

Cold start (empty profile), what makes it 113 MB at 10 s and 60-70 MB later:
- Foundation 24-31 MB, grows in 2-3 s, gone by 15-22 s: `mach_vm_allocate` via `NSAllocateMemoryPages` of `NSData` copies made by `NSBitmapImageRep representationUsingType:properties:` (PNG encoding of file icons), called from `torchsnap_platform::macos::icons::MacIcons::file_icon_png` <- `torchsnap_app::adapters::discovery::file_icon` <- `IconCache::ensure_icon` <- `torchsnap_builtin_gadgets::app_launcher::extract_icons` <- `AppLauncherGadget::start` (cold3 call tree: 23.7 MB of 24.5 MB under that frame; 158 vm allocations of 112-192 KB each). app-launcher alone cold at 5 s: Foundation 24, system-preferences alone: Foundation 7 (same icon pass for the Settings panes; 51 allocations). Warm: icon cache hit, no Foundation. This is the "icon pass".
- Malloc Large 20 MB and Malloc Small +25-30 MB: Winch compilation of the five components (calculator alone: Large 20, Small 32 at 6 s while the live heap at that time is only 16 MB, so the transient is already freed but the pages stay dirty or turn reclaimable, which is why the number later drops by itself: Small dirty 57 -> 43 and reclaimable 43 -> 56 within 60 s). Compiled output is written as `.cwasm` (calculator 8.5 MB, open-url 6.2, emoji 3.8, bangs 1.9, awake 1.5) and mapped back.
- Untagged 7.7 MB vs 2.2 warm: compile working set (open-url/bangs +5.5 on Untagged cold).

## Reclaimable (item 3)
- `man footprint`: Footprint equals the Dirty column; Reclaimable (MADV_FREE'd or purgeable-volatile pages) is a separate column and is not part of it. Checked with numbers: cold run, 60 s: Malloc Small dirty 44 MB + reclaimable 66 MB, footprint total 66 MB = sum of dirty columns only (44 + 5.8 + 7.7 + 1.7 + 1.4 + 0.9 + ...). Same at cold idle60 of the timeline run 2: total 70 with 56 MB reclaimable.
- It is the allocator moving pages on its own: in one process the same Malloc Small went dirty 57 / reclaimable 43 at 10 s to dirty 43 / reclaimable 56 at 60 s with nobody asking, and 20 s after a compile wave 51 MB are already reclaimable. libmalloc hands freed pages to the kernel with MADV_FREE_REUSABLE after a delay; they count again as dirty only if the process touches them.
- The cold start puts 40-70 MB there because of the compile wave (Winch buffers freed after each `Component::new`), not because of a leak. That is why identical cold runs read 60-95 MB at 60 s (timeline: 89 vs 70): how much has been handed back by the sampling instant.
- Not tested: `memory_pressure -l warn` (system-wide, would disturb the other runs on the Mac) and lldb `malloc_zone_pressure_relief` (lldb refuses to attach: "non-interactive debug session"). Instead a DYLD_INSERT_LIBRARIES probe called `malloc_zone_pressure_relief(NULL, 0)` at 20 s: it returned 0 bytes and the footprint did not move, cold and warm. So the memory that is still dirty at that point is not releasable by the zone's relief call.
- Wasmtime compile buffers are the cause of the cold 20 MB Malloc Large and of the reclaimable pile (cold only). With a warm compile cache Malloc Large is 5.8 MB and reclaimable 0-2 MB.

## Wasmtime (item 5)
Engine config (crates/torchsnap-gadget-runtime/src/runtime/engine.rs:84-96 at 84e764b6): `Config::new()`, `wasm_component_model(true)`, `strategy(Winch)`, `wasm_wide_arithmetic(true)`, `epoch_interruption(true)`. Everything else is the wasmtime 51 default (wasmtime-51.0.0, features `async`, `component-model`, `winch`, no default features so no pooling allocator, no parallel compilation, no cache). Cost per setting:
- Winch (single pass): about 2-3x the wasm size in code (cwasm 21.8 MB for 6.6 MB of wasm; ADR 0017 says about 40 % of Cranelift's output) and a fast, memory-hungry compile; code is mapped from the `.cwasm` (clean file pages, 21.8 MB, not in the footprint when untouched).
- `epoch_interruption`: an epoch check in loops and function entries (code size and speed), plus one ticker thread (`torchsnap-epoch`, engine.rs:107-117, epoch.rs:322). Negligible memory.
- Default on-demand instance allocator, 64-bit: each linear memory reserves 4 GiB virtual plus a 32 MiB guard (PROT_NONE, no RSS); initial memory comes from a CoW image (`memory_init_cow` true), so the per-instance cost is the initial pages written: awake 18 pages (1.1 MB), bangs 18, open-url 20, calculator 24, emoji-picker 33 (2.1 MB). 29 mmaps / 1.86 MB seen in the call tree (`Untagged` +1.9 MB with WASM on), consistent.
- `max_wasm_stack` default 512 KiB (runs on the host thread), async fiber stack default 2 MiB per async call (mmap, `async_stack_zeroing` false): virtual, only touched pages count.
- `GuestLimits` (limits.rs:55-60): memory_bytes 256 MiB per store, hostcall_fuel 48 MiB, tick 50 ms: caps, not allocations.
- Store and instance bookkeeping: `Instance::new` 76 KB over 20 allocs (all five), `Component::from_parts` 0.74 MB (deserialised ComponentArtifacts, per component 0.15-0.25 MB), libunwind FDE cache 0.14 MB.
So warm, per gadget the WASM side is small (heap 0.6 MB live per gadget in the call tree, 1.1-2.1 MB linear memory), yet the measured warm delta is +15 MB for five gadgets (22 -> 37) while their live heap rises by only 2.2 MB (15.4 -> 17.6). The remaining ~10 MB sit in Malloc Small pages without a live block (see Allocation sites) and in 1.9 MB Untagged.
Cold only: compile of all five takes the Winch buffers: Malloc Large 20 MB (calculator, 8.5 MB output), Small +25-30 MB, Untagged +5.5 MB (compile working set) and writes the `.cwasm`.

## Warm timeline (timeline_warm.sh, attribution-data/timeline-warm.out), MB, two runs
idle10 39 / 35; idle60 39 / 34 (settled at start, no creep); dismiss+5 s 40 / 40; after 20 show/dismiss cycles +5 s 42 / 43, +25 s 41 / 42. So 20 cycles cost +1 to +3 MB (Malloc Small 21 -> 22-23), flat afterwards. In these two runs `status.visible` was false after `show` (another agent's instance on the Mac took the key window), so their "visible" lines (40) are not valid; the warm visible numbers are from visible.sh / visible2.sh / visible3.sh / visible4.sh / warm.sh with `visible:true`: 188-198 (Safari 194-198, empty 193-195, mascot off 188, emoji grid 211).
Cleanup: all /tmp/ts-attr* files on the Mac removed at the end; my test processes were started and stopped by the scripts (never touched PID of /Applications/Torchsnap.app).
