# Hardware and ignored runtime checks

`cargo test --locked -p larp-gpu --lib` skips 53 ignored tests on a build without the needed device or private fixture. Run the checks below on the matching hardware or fixture path. Use an isolated process when a test changes global device state or heap pools. Keep captures, logs and fixtures outside Git.

## Commands

Use the same build and adapter as the change under test. For a single check, filter by the test name and run ignored tests. Add `--release` and `--nocapture` for benchmarks.

```powershell
cargo test --locked -p larp-gpu --lib <test_name> -- --ignored --nocapture
cargo test --locked --release -p larp-gpu --lib <test_name> -- --ignored --nocapture
```

A filter matches substrings, so confirm the run reports one test, or add the full module path with `--exact`. No real game hardware run was captured for this audit. These are runbooks, not results.

## D3D12 device checks (basic)

Run on a D3D12 adapter with enhanced barriers where named. Use a fresh process when a test names the global heap pool or allocator.

| Test | Source | Requirement |
| --- | --- | --- |
| `late_readback_is_rejected_and_the_retry_maps_its_own_frame` | `capture/photo.rs` | D3D12 adapter with enhanced barriers |
| `only_live_item_blocks_supply_pitch_and_rows` | `copyback/buffers.rs` | D3D12 adapter with enhanced barriers |
| `readback_write_ranges_on_hardware` | `copyback/readbacks/tests.rs` | Hardware D3D12 adapter with enhanced barriers |
| `raw_at_fast_direct_skips_shadow_and_slot_keep_while_shadow_populates_for_bundle` | `descriptor/host.rs` | Isolated D3D12 device |
| `numbered_in_equals_numbered` | `descriptor/stage.rs` | D3D12 staging heap |
| `kept_drop_uses_the_retained_resource_without_title_data` | `descriptor/stage.rs` | Isolated D3D12 staging heap; `--exact` |
| `gpu_matches_cpu_detile_byte_for_byte` | `detile_gpu.rs` | D3D12 device |
| `every_rebound_stride_table_lives_until_the_list_is_released` | `draw.rs` | D3D12; two shader-visible heaps, no title |
| `promoted_constants_after_unrelated_barrier_reuse_cpu_scratch` | `draw.rs` | Isolated D3D12 device and buffer registry |
| `native_aa_recovers_from_a_missed_dispatch` | `fsr/history_tests.rs` | D3D12 device; signed FidelityFX binaries in `LARP_FSR_PATH` |
| `card_heap_places_largest_buffer_and_reuses_its_space` | `heaps.rs` | D3D12 device; fresh process for the global heap pool |
| `deferred_gpu_write_tracks_only_this_recording` | `host.rs` | Isolated D3D12 device and buffer registry |
| `for_each_wrote_empty_after_clear` | `host.rs` | Isolated D3D12 device |
| `indirect_budget_only_maps_counters_for_diagnostics` | `host.rs` | D3D12 device with `WriteBufferImmediate` |
| `note_rt_write_bumps_only_rt_epoch` | `host.rs` | Isolated D3D12 device |
| `open_side_joins_outstanding_close` | `host.rs` | Isolated D3D12 device |
| `padded_reread_after_declared_gpu_write_allocates_a_new_snapshot` | `host.rs` | Isolated D3D12 device and registered upload object |
| `private_constant_and_padded_srv_copies_preserve_twin_sync` | `host.rs` | Isolated D3D12 device and registered upload object |
| `sparse_unmap_waits_for_pending_copies` | `host/wait_test_support.rs` | D3D12 adapter with graphics and copy queues |
| `sparse_idle_geometry_unmap_orders_later_copy` | `host/wait_test_support.rs` | Isolated process; hardware D3D12 adapter with tiled resources tier 2 |
| `the_card_writes_every_group_into_one_part` | `indirect.rs` | D3D12 device; reads back clamp records |
| `water_resolve_records_preserve_every_group_at_native_4k` | `indirect.rs` | D3D12 device; reads back clamp records |
| `depth_uav_retains_only_the_colour_twin_when_the_title_releases_before_submit` | `list.rs` | Isolated D3D12 device with enhanced barriers |
| `real_list_retains_legacy_resources_until_completed_or_abandoned_reset` | `list.rs` | D3D12 adapter with enhanced barriers |
| `refused_initial_upload_never_defers_a_recyclable_source` | `list.rs` | Isolated D3D12 device and queued object uploads |
| `abandoned_back_releases_allocator_and_returns_constant_slab` | `list/thin.rs` | Isolated D3D12 device and registered upload object |
| `back_overflow_reuses_the_same_native_list_without_an_allocator` | `list/thin.rs` | Isolated D3D12 device and idle pool |
| `reuse_slot_zero_fill_clears_prior_bytes_on_d3d12` | `ownedslab.rs` | D3D12 hardware device; run alone |
| `conversions_on_one_list_share_the_ring_heap_until_the_list_is_released` | `rr/convert.rs` | D3D12; real guide textures and ring heap, no title |
| `hold_plain_then_note_equals_owned_use` | `shadow.rs` | D3D12 host lists and buffers |
| `gpu_tiled_hdr_rcas_matches_default_byte_for_byte` | `sharpen.rs` | D3D12 device |

## Upload, allocation and queue checks

These tests need a specific feature, fixture, environment variable or process isolation.

| Test | Source | Requirement |
| --- | --- | --- |
| `heap_pass_retries_a_real_failed_upload_without_a_record_change` | `descriptor/host.rs` | Isolated D3D12 device and queued object uploads |
| `wait32_mask_on_guest_queues` | `list/wait_tests.rs` | `LARP_DEFER_LISTS=0`; D3D12 enhanced barriers with two host queues |
| `hardware_read_drop_and_recovery_queue_only_allocated_textures` | `mips/allocation_tests.rs` | D3D12 hardware adapter; run alone; no concurrent mip operations |
| `hardware_read_partial_array_keeps_old_then_recovers` | `mips/allocation_tests.rs` | D3D12 hardware adapter; run alone; no concurrent mip operations |
| `scatter_mixed_writes_reach_raw_and_element_alias_in_both_send_modes` | `host.rs` | Run alone; hardware adapter with `LARP_D3D12_DEBUG=1`; heap scatter enabled |
| `refused_close_arena_queues_exact_dedicated_snapshots_in_order` | `shadow/first_upload_tests.rs` | Isolated process; D3D12 device with enhanced barriers |
| `refused_first_upload_preserves_pending_bytes_and_honors_a_winner` | `shadow/first_upload_tests.rs` | Isolated process; D3D12 device with enhanced barriers |

## Vendor adapter checks

| Test | Source | Requirement |
| --- | --- | --- |
| `gpu_rotation_and_identity_match_reference` | `framewarp/field/tests.rs` | NVIDIA D3D12 adapter |
| `amd_hardware_clamp_readback` | `indirect.rs` | Physical AMD D3D12 adapter |

## Fixture and packaged release checks

These tests use private files or a packaged release tree. Set paths only for the test process.

| Test | Source | Requirement |
| --- | --- | --- |
| `failed_publication_survives_preparation_and_live_shader_use` | `pipeline/cache_hardware.rs` | D3D12 adapter; private compute shader in `LARP_TEST_COMPUTE_CONTAINER` |
| `warp_preparation_keeps_drawn_history_without_opening_hardware` | `pipeline/created.rs` | Run alone with `LARP_WARP=1` and private `LARP_TEST_COMPUTE_CONTAINER` |
| `packaged_facial_rig_uses_only_user_data_and_the_table_srv` | `shader_replace.rs` | Unpacked release or `LARP_SHADER_REPLACE` |
| `packaged_shadow_variant_for_blackwell_616_92` | `shader_replace.rs` | Unpacked Windows release from `scripts/build-release.ps1` |

## Offline benchmarks and manual measurements

Use `--release --ignored --nocapture` and record CPU, build identity and repeat count. These measure one isolated path; they do not establish a game frame-rate gain.

| Test | Source | Requirement |
| --- | --- | --- |
| `bench_frameset_changed_scan_vs_filter` | `descriptor/stage.rs` | Benchmark |
| `benchmark_finals_per_class_vs_monolithic_span` | `finals.rs` | Benchmark |
| `benchmark_heapfeed_outside_and_coalesce` | `heapfeed.rs` | Manual release benchmark |
| `benchmark_owned_and_exec_read_vs_rwlock` | `regions.rs` | Benchmark |
| `benchmark_sorted_table_cursor` | `rt.rs` | Release microbenchmark |
| `benchmark_card_dirty_clean_and_sparse_sweep` | `shadow.rs` | Benchmark |
| `benchmark_slotfree_cursor_vs_full_scan` | `slotfree.rs` | Benchmark |
| `time_a_frame_reset_of_views` | `titleviews.rs` | Manual timing |
| `benchmark_asked_any_and_writes_into_zero_alloc` | `watch.rs` | Benchmark |

## Related ignored tests outside `larp-gpu`

Other crates also keep hardware, fixture and benchmark tests ignored. Run them with the same flags when the change reaches them: `larp-shader` (`f16_every_f32` with `--release`, `validate_audit_shaders` with `LARP_AUDIT_DIR`, `benchmark_bitcode_opt_and_write`), `larp-hle` (DSP benchmark; PlayStation pad checks with a pad), `larp-opus` (`decode_benchmark`), and `larp-gpu` ignored tests above. These are separate from the 53 `larp-gpu` count.
