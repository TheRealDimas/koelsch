# KOELSCH technical audit

State: local commit `b9ac5aa` (KOELSCH rebranding on top of VODKA). Date: 2026-12-17.
This audit is based on the source tree, the existing comments, tests and counters. It is not a hardware profile.

## Size and structure

- 1,307 tracked files; 456,006 lines of Rust.
- `larp-gpu`: 223,316 lines (host submission and ordering in `host.rs`, 21,900 lines; `draw.rs`, `rt.rs`, `shadow.rs`, `texevents.rs`, `descriptor/`, `pipeline/`, `pager.rs`, `cardmem/`).
- `larp-shader`: 87,166 lines (HLSL translation and DXIL emit/opt).
- `larp-hle`: 57,749 lines (kernel/user hooks, input in `modules/gameinput/`, audio in `modules/audio.rs`).
- `apps/larp`: 24,900 lines; `larp-formats`: 11,276; `larp-game`: 9,903; `larp-loader`: 8,270; `launcher/` Tauri app and frontend.

## Baseline before this work

- Build/test: `cargo test --locked -p larp-gpu --lib` -> 1,484 passed, 0 failed, 53 ignored, 2.10 s.
- Launcher: 220 frontend tests pass. Rust launcher tests: 342 passed, 0 failed, 7 ignored (full run on this tree).
- Scripts and evals: 52 pass. Release packaging test passes.
- Hardware baselines (FPS, 1% lows, frame times, VRAM, world-entry time, audio stability) were not captured: this environment has no game files, no controller and no live GPU render run.
- `docs/development/performance.md` already defines the required run method. The runtime already prints frame-rate lines with counters (`LATE_STATS`, `CARD_CLOCK_US`, submission timers and others in `host.rs`). Use those for A/B runs on real hardware.

### Microbenchmark (isolated, this machine, `rustc -O`)

`join_ranges` (sorted existing list + new ranges), old full sort vs new path:

| Existing ranges | Old | New | Ratio |
| --- | --- | --- | --- |
| 8 | 33.2 ns | 31.2 ns | 1.06x |
| 16 | 53.2 ns | 53.0 ns | 1.00x |
| 32 | 196.1 ns | 114.7 ns | 1.71x |
| 64 | 432.2 ns | 172.4 ns | 2.51x |
| 256 | 1,894.4 ns | 573.5 ns | 3.30x |
| 512 | 4,091.1 ns | 1,048.4 ns | 3.90x |
| 128, no new ranges | 125.4 ns | 77.8 ns | 1.61x |

This measures one function only. It does not show a game frame-rate gain. A hardware run is still needed for that claim.

## Top ten improvements (ranked by impact, feasibility and risk)

| # | Improvement | Impact | Feasibility | Risk | Evidence |
| --- | --- | --- | --- | --- | --- |
| 1 | Submission ordering CPU path: skip flight checks when no cross-queue flights exist, skip the `waited` lock on the idle path, and merge ranges in order instead of re-sorting | High | High | Medium | `host.rs` `graphics_send`, `flights`, `join_ranges`, `join_copy_ranges`; 1,739 `Mutex`/`.lock()` sites in `larp-gpu`; work done in this change |
| 2 | Remove remaining per-submission allocations and lock time in flight tracking: stack buffers replace the `Vec` in `Host::flights` and the `Vec<&HostList>` in `execute_late_group` / `Flight::touch_ref`; `TouchRanges::join` no longer calls `shrink_to_fit`; `FlightTouch` stores `Touch` inline instead of a `Box` per submission (done) | High | Medium | Medium | `host.rs` `flights`, `collect_flights`, `with_ordered`, `execute_late_group`, `TouchRanges::join`, `FlightTouch`, `submit` |
| 3 | Pipeline compile stalls and prewarm: measure queue wait, blob hit rate and title-thread blocking | High | Medium | Medium | `pipeline/make.rs` notes 84,000 title pipelines, 1,050 first uses in 19 minutes, 809 made on title threads, and 11.7 GB resident when pipelines stay alive |
| 4 | 8 GB VRAM stability: add pressure counters and tests for allocation failure, eviction and pager warm-pool bounds (pressure counters and forced failure tests done, items 9 to 11) | High | Medium | Medium | `pager.rs`, `cardmem/`, `heaps.rs`, `poolheap.rs`; docs require stability on 8 GB cards |
| 5 | Descriptor heap path: profile and reduce lock contention and view rebuilds in host view/sampler heaps | Medium-High | Medium | Medium | `descriptor/host.rs` (6,206 lines), tests about concurrent writer retries |
| 6 | Launcher and update reliability: clear message when no release is published, migrate old VODKA shortcuts, harden profile import and path checks | Medium | High | Low-Medium | Fork has no releases and Issues disabled; shortcuts are not migrated; `launcher/src-tauri/src/updater*`, `platform/*/shortcut.rs` |
| 7 | Audio: add boundary, loop and scheduling tests for XMA and Opus; check crackle causes under load | Medium | Medium | Medium | `larp-formats/src/xma.rs`, `larp-hle/src/modules/audio.rs`, `larp-opus` (Opus 1.5.2 bundled) |
| 8 | Input: measure and reduce latency in keyboard/mouse mapping and controller polling | Medium | Medium | Low-Medium | `larp-hle/src/modules/gameinput/mnk.rs` (5,294 lines), DualSense and controller modules |
| 9 | Shader output quality: inspect DXIL optimizer patterns, FP16 and mesh output paths with replay/visual tests | Medium | Low-Medium | High | `larp-shader/src/emit/lower.rs` (20,475 lines), `emit/bitcode/opt.rs` (19,395 lines); visual regression procedure in `docs/` |
| 10 | Benchmark harness: turn existing frame-rate counters into a repeatable CPU/world-entry/VRAM report; cover the 53 ignored runtime tests as guided hardware checks | Medium (enables the rest) | High | Low | `host.rs` counters, `docs/development/performance.md`, ignored tests |

## Inspection notes for the ranked areas

- Submission path: `Host::flights` now keeps up to 16 live flights on the stack through `collect_flights` and spills to a `Vec` above that. `execute_late_group` and `Flight::touch_ref` use `with_ordered` with the same stack-first pattern for `&HostList` references. `TouchRanges::join` no longer shrinks its vector; the flight keeps the capacity until it lands. `FlightTouch` stores its `Touch` inline in both the ready and pending states, so a submission no longer boxes its `Touch`. The inline `Touch` makes each line entry larger (about its size, bounded by `LATE_MOST` entries), in exchange for one less heap allocation per submission.
- Pipelines: `pipeline/make.rs` starts workers for listed and title-created pipelines, keeps a disk blob cache, and releases pre-made graphics pipelines after making them because keeping all of them cost 11.7 GB resident in one run. The file records 84,000 title pipelines and 809 first-use pipelines made on title threads in one 19-minute run. Queue wait (all and requested), blob hit rate and title-thread blocking are now measured and logged (item 7 under Implemented); policy changes wait for hardware runs that read these counters.
- Memory: `pager.rs` replaces the title pager with a buddy allocator over a reserved arena and per-order warm pools; `cardmem/` tracks card copies; `heaps.rs` and `poolheap.rs` manage placed and sparse heaps. Pressure counters and forced allocation-failure tests are now in place (items 9 to 11 under Implemented): pager refusals, host commit and decommit failures and byte peaks; card memory refusal, over-target and pressure totals; heap growth failures and refused pieces; a refused alias-pool placement count. Hardware 8 GB runs still need to read these counters.
- Descriptors: `descriptor/host.rs` builds and maintains host view and sampler heaps behind the title's heaps; view slots are rebuilt from title writes and descriptor copies. Existing tests cover concurrent writer retries. Profile lock hold time and rebuild counts before changing the layout.
- Launcher: `updater/history.rs` only checks `response.status().is_success()`, so a repository with no releases shows the raw GitHub status error to users. Windows and Linux shortcut code only finds the new KOELSCH names, so old VODKA shortcuts are not migrated or removed.
- Audio: `larp-hle/src/modules/audio.rs` emulates the audio coprocessor queues and decodes XMA on its own thread; `larp-formats/src/xma.rs` parses XMA2 frames; `larp-opus` binds the bundled Opus 1.5.2 C library. Test gaps are frame boundary, ring wrap and queue underrun behavior.
- Input: `larp-hle/src/modules/gameinput/mnk.rs` maps keyboard and mouse from `bindings.ini`; mouse motion becomes the right stick with the cursor held at the window centre. Input latency needs instrumentation before tuning.
- Shaders: the largest modules are `larp-shader/src/emit/lower.rs` and `emit/bitcode/opt.rs`. Any change here needs replay checks (`docs/gpu-replay.md`) and the visual regression procedure before a performance claim.
- RT and upscaling: `bvh.rs` and `rt.rs` replace the console BVH builder with host ray-tracing structures; `dlss.rs`, `fsr.rs`, `xess.rs`, `xefg.rs`, `fsrfg.rs`, `dlssfg.rs`, `framewarp.rs` and `streamline.rs` own upscaling and frame generation. Keep these optional and keep the existing fallback tests green.

## Implemented in this change

Changes in the implemented items:

1. `Host::graphics_send`: return after setting `sends_made` when no compute flight is in the air. Skips the `waited` lock, the `LINE` lock and the flight list allocation in the common case.
2. `Host::flights`: check the completed fence value before taking the `waited` lock, so idle calls do not lock it.
3. `Host::flights`: collect live flights through the new `collect_flights` helper, which keeps up to 16 entries on the stack and spills to a `Vec` above that, instead of always building a `Vec` while the `LINE` lock is held. `execute_late_group` and `Flight::touch_ref` use the new `with_ordered` helper to keep up to 16 `&HostList` references on the stack, with a `Vec` fallback for longer lists. `TouchRanges::join` no longer calls `shrink_to_fit`; the flight keeps the vector's capacity until it lands. `FlightTouch` stores `Touch` inline in its ready and pending states instead of boxing a new `Touch` per submission. No behavior change.
4. New tests: `collect_flights_keeps_order_across_stack_and_heap_paths` compares the stack and spill paths with the old filter-and-collect result for 0, 1, 16, 17 and 40 matching flights among non-matching entries; `with_ordered_matches_direct_lookup_for_stack_and_heap_orders` compares both paths with direct indexing; `touch_ranges_join_keeps_vector_capacity_after_bridging` checks that `join` keeps the capacity; `flight_touch_ready_returns_without_invoking_builder` and `flight_touch_keeps_touch_inline_without_boxing` check the ready touch reference and inline storage.
5. `join_ranges` and `join_copy_ranges`: keep the fast sort path for lists of 16 entries or fewer; for longer sorted lists insert new ranges in order and join in one pass. No behavior change.
6. New tests: `join_ranges_matches_sorting_and_keeps_sorted_input` and `join_copy_ranges_matches_sorting` compare the new paths against the old sort-then-join result on many generated cases; `join_ranges_long_sorted_lists_take_the_merge_path` and `join_copy_ranges_long_sorted_lists_take_the_merge_path` cover the sorted insertion path with more than 16 existing ranges.

7. Pipeline compile measurements (`crates/larp-gpu/src/pipeline/make.rs`, `crates/larp-gpu/src/pipeline/blobs.rs`, item 3): queue wait is recorded from the queue timestamp set in `Queue::push` to the worker pop (`Queue::begin`) or title-thread claim (`claim`, `claim_without_workers`), for all pipelines and separately for draw/dispatch-requested ones; title-thread blocking is recorded in `wait_for`, `wait` and `wait_lasting`, with the share spent making pipelines in `make_here`; blob hit rate is the share of pipeline creations that used a cached blob (`loaded_with_blob / (loaded_with_blob + made_without)`). Queue timestamps use `u64::MAX` as unset because `now_us()` starts at 0; zero-length samples are not recorded. The measurements print as an info line (`pipelines: compile stall measurements since the start`) at the startup drain, every drained queue, shutdown and the diagnostics report, and `blob_hit_rate_percent` is added to the cache reuse and blob count lines. No behavior change.
8. New tests: `measured_summary_reports_count_total_longest_and_mean` checks the count/total/longest/mean summary; `zero_length_samples_are_not_recorded` checks that empty waits are skipped; `queue_wait_records_queued_and_requested_time_once` checks the queue-wait accounting from stored timestamps, including a timestamp of 0; `queue_push_stamps_new_jobs_and_request_promotion` checks queue and request timestamps on push; `worker_pop_records_the_queue_wait` drives a local queue through push and worker pop and checks the recorded wait; `blob_hit_rate_reports_the_share_created_from_a_cached_blob` checks the hit-rate calculation and text for zero, all-hit, all-miss and mixed cases.

9. Pager pressure counters and forced failures (`crates/larp-gpu/src/pager.rs`, item 4): `pressure_counters()` returns budget and space refusals, host commit and decommit failures, and peak committed, handed-out and warm-pool bytes since the start (none reset), all also logged on the streamed memory frame line. A test-only `FAIL_COMMIT_AFTER` hook (like the existing `FAIL_DECOMMIT`) forces host commit refusals after a chosen count, and the test arena resets it. New tests: `forced_commit_failure_refuses_the_map_and_keeps_the_account_clean` checks the failure count, space refusal, unchanged committed bytes, empty blocks and small pages, zero counted and budget, and a clean retry; `forced_commit_failure_on_the_second_chunk_rolls_back_the_first` fails the second chunk, checks the first chunk is rolled back with its page kept committed in the warm pool, and retries cleanly; `budget_refusal_on_a_small_pool_counts_and_keeps_no_hand_out` checks a budget refusal on a two-page pool counts and leaves nothing handed out. The existing failed-decommit test now also checks the decommit failure counter.
10. Card memory pressure totals (`crates/larp-gpu/src/cardmem.rs`, item 4): `pressure_totals()` returns budget and space refusals, over-target and at-budget samples, and pressure raises and lowerings since the start (none reset), stored in a named `TotalCounters` struct and logged on the card memory summary line. New tests: `pressure_totals_count_eight_gb_refusals_and_over_target_samples` checks the per-frame deltas on an 8 GB card budget (`EIGHT_GB_BUDGET`), the atomic accumulation, zero-card samples and a lowering; `an_eight_gb_card_refuses_growth_at_its_target` forces `may_grow_after` and `fits_growth` refusals at and past the target on an 8 GB `Figures`, while a zero-byte growth still fits at the target.
11. Heap and alias-pool pressure (`crates/larp-gpu/src/heaps.rs`, `poolheap.rs`, `made.rs`, item 4): placed buffer heaps count grow attempts, grow failures and refused pieces since the start (`heaps::pressure_counters`, logged on the host objects line), incrementing in `grow`, `take` (through the new `take_counted` wrapper), and the upload-cancelled path. New tests `heap_growth_records_attempts_and_failures` checks the counters and `take_counted_reports_refusals_and_returns_none_when_every_source_refuses` checks a refused available source and refused heap creation return `None` and count the refusal, a spare is used without growing, and grow fallback works. New test `refused_placement_is_counted_for_the_pressure_report` checks the alias-pool refused counter used by its report.

Checks after the change: `cargo test --locked -p larp-gpu --lib` -> 1,506 passed, 0 failed, 53 ignored.
